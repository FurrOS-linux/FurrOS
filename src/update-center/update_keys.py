#!/usr/bin/env python3
"""Check Arch package trust on a private copy of pacman's public keyring."""

from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile


KEY_OWNER = 0
KEYS = Path("/usr/share/pacman/keyrings")
RETIRED = Path("/usr/share/furros/revoked-signers")
CONFIG = ("/etc/pacman.conf", "/etc/pacman.d/furros-mirrorlist", "/etc/pacman.d/mirrorlist")
FINGERPRINT = re.compile(r"[0-9A-F]{40}")


def check_policy(trusted, revoked, expected):
    signer, _, owner = trusted.strip().upper().partition(":")
    if not FINGERPRINT.fullmatch(signer) or owner != "4:":
        raise ValueError("Invalid FurrOS trust record.")
    retired = set(revoked.upper().splitlines())
    if not retired or not all(FINGERPRINT.fullmatch(key) for key in retired):
        raise ValueError("Invalid FurrOS retirement list.")
    if retired != set(expected.upper().splitlines()) or signer in retired:
        raise ValueError("FurrOS keyring and installed retirement policy disagree.")
    return signer, retired


def public_keys(records):
    # GnuPG DETAILS: field 12 of pub describes usable signing capabilities.
    keys = {}
    primary = None
    for line in records.splitlines():
        fields = line.split(":")
        if fields[0] == "pub":
            if len(fields) < 12:
                raise ValueError("Incomplete public key record.")
            primary = fields[1], fields[11]
        elif fields[0] == "sub":
            primary = None
        elif fields[0] == "fpr" and primary is not None:
            if len(fields) < 10 or not fields[9]:
                raise ValueError("Missing primary fingerprint.")
            keys[fields[9].upper()] = primary
            primary = None
    return keys


def snapshot(home):
    # Never copy secret keys, run key maintenance or write a lock in GPGDir.
    directory = home.lstat()
    if not stat.S_ISDIR(directory.st_mode) or directory.st_uid != KEY_OWNER or directory.st_mode & 0o022:
        raise ValueError(f"Check the owner and permissions of {home}.")
    files = [home / "trustdb.gpg"]
    rings = [home / name for name in ("pubring.gpg", "pubring.kbx") if (home / name).exists()]
    if len(rings) != 1:
        raise ValueError("Cannot identify a single pacman public keyring.")
    files.extend(rings)
    with tempfile.TemporaryDirectory(prefix="furros-key-check-") as work:
        before = [path.lstat() for path in files]
        for path, info in zip(files, before):
            if not stat.S_ISREG(info.st_mode) or info.st_size == 0:
                raise ValueError(f"Expected a non-empty regular file at {path}.")
            if info.st_uid != KEY_OWNER or info.st_mode & 0o022:
                raise ValueError(f"Check the owner and permissions of {path}.")
            shutil.copyfile(path, Path(work) / path.name)

        def version(info):
            return info.st_dev, info.st_ino, info.st_mtime_ns, info.st_ctime_ns, info.st_size

        if (version(home.lstat()) != version(directory) or
                any(version(path.lstat()) != version(info) for path, info in zip(files, before))):
            raise ValueError("Keyring changed during the check. Retry after the update.")
        result = subprocess.run(
            ["/usr/bin/gpg", "--no-options", "--batch", "--homedir", work, "--no-autostart",
             "--no-auto-check-trustdb", "--with-colons", "--list-keys"],
            env={"LC_ALL": "C", "PATH": "/usr/bin"}, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, timeout=30, check=True,
        )
        return public_keys(result.stdout.decode("utf-8", "replace"))


def verify(keys, signer, retired):
    validity, flags = keys.get(signer, ("missing", ""))
    if validity not in ("f", "u") or "D" in flags or "S" not in flags:
        raise ValueError(f"Package signer {signer} is missing, untrusted or unusable.")
    print(f"FurrOS package signer {signer} is trusted and usable.")
    for key in sorted(retired):
        if key not in keys:
            print(f"Retired signer {key} is absent. This is expected.")
        elif keys[key][0] == "r" or "D" in keys[key][1]:
            print(f"Retired signer {key} is revoked or disabled.")
        else:
            raise ValueError(f"Retired signer {key} is still enabled.")


def pending_configs(paths=CONFIG):
    for name in paths:
        path = Path(str(name) + ".pacnew")
        try:
            path.lstat()
        except FileNotFoundError:
            continue
        yield path


def main():
    try:
        for path in pending_configs():
            print(f"Review pending configuration: {path}")
        signer, retired = check_policy(
            (KEYS / "furros-trusted").read_text("ascii"),
            (KEYS / "furros-revoked").read_text("ascii"), RETIRED.read_text("ascii"))
        home = Path(subprocess.check_output(
            ["/usr/bin/pacman-conf", "GPGDir"], text=True, timeout=10).strip())
        if not home.is_absolute():
            raise ValueError("Invalid pacman GPGDir.")
        verify(snapshot(home), signer, retired)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"FurrOS keyring check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
