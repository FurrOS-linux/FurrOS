"""Check Xorg's video ABI before a managed Arch transaction changes the display stack."""
from pathlib import Path
import os
import re
import subprocess
import sys

SERVER = "xorg-server"
DRIVER = "nvidia-580xx-utils"
HOOK = "03-furros-xorg.hook"
INCOMPATIBLE = "is incompatible with"
UNVERIFIED = "has not been verified with"


def query(*args):
    return subprocess.run(
        ["/usr/bin/pacman", *args], env=dict(os.environ, LC_ALL="C"),
        stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True, timeout=30,
    ).stdout


def package(name, installing):
    # PreTransaction runs under pacman's lock, after sync. Only read the databases.
    if installing:
        rows = query("-Sp", "--print-format", "%n %v %P", "--noconfirm", name)
        for row in rows.splitlines():
            if row.startswith(name + " "):
                return row.split()[1], row
    else:
        info = query("-Qi", name)
        match = re.search(r"^Version\s*:\s*(\S+)", info, re.M)
        if match:
            return match[1], info
    raise ValueError(f"Cannot determine the selected version of {name}.")


def abi(info):
    tag = "X-ABI-VIDEODRV_VERSION="
    values = [word[len(tag):].rstrip(",") for word in info.split() if word.startswith(tag)]
    if len(values) == 1 and re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", values[0]):
        fields = [int(x) for x in values[0].split(".")]
        if fields[0] and max(fields) < 2**32:
            return fields[0]
    raise ValueError("Missing Xorg video driver ABI.")


def policy(version, major):
    match = re.fullmatch(r"(?:([0-9]+):)?580\.([0-9]+)(?:\.([0-9]+))?-([0-9]+)(?:\.([0-9]+))?", version)
    if not match or any(int(part or 0) >= 2**32 for part in match.groups()):
        raise ValueError("Cannot determine NVIDIA 580xx package version.")
    if major < 28:
        return None
    if (int(match[2]), int(match[3] or 0)) <= (196, 11):
        return INCOMPATIBLE
    return UNVERIFIED


def affected(version, major):
    return policy(version, major) is not None


def check(changes):
    changes = set(changes) & {DRIVER, SERVER}
    if not changes:
        return
    installed = set(query("-Qq").splitlines())
    if not {DRIVER, SERVER} <= installed | changes:
        return
    driver = package(DRIVER, DRIVER in changes)[0]
    server, metadata = package(SERVER, SERVER in changes)
    major = abi(metadata)
    reason = policy(driver, major)
    if not reason:
        return
    message = (f"Xorg {server} (video ABI {major}) {reason} NVIDIA {driver}. "
               "The X11 login screen may fail. Check furros-drivers --display-report.")
    # An existing mismatch on a Wayland system must not lock out unrelated upgrades.
    if {DRIVER, SERVER} <= installed:
        current = policy(package(DRIVER, False)[0], abi(package(SERVER, False)[1]))
        if current == INCOMPATIBLE or current == reason:
            print(message, file=sys.stderr)
            return
    raise ValueError(message + " Upgrade stopped before replacing packages. Use a compatible driver and Xorg together.")


def hook_dirs():
    # An explicit --hookdir replaces pacman's implicit default. Non-default HookDir
    # entries in pacman.conf are still processed by pacman in their configured order.
    here = Path(__file__).resolve().parent
    if not (here / HOOK).is_file():
        raise ValueError("Missing FurrOS Xorg transaction hook.")
    paths = subprocess.run(["/usr/bin/pacman-conf", "HookDir"], text=True,
                           capture_output=True, check=True, timeout=10).stdout.splitlines()
    if [p.rstrip("/") for p in paths] == ["/etc/pacman.d/hooks"]:
        print("--hookdir=/etc/pacman.d/hooks")
    print(f"--hookdir={here}")


def main(args):
    if args == ["--hook-dirs"]:
        hook_dirs()
    elif args == ["--check-x11"]:
        # A session can be broken even when --needed would skip every package.
        if {DRIVER, SERVER} <= set(query("-Qq").splitlines()):
            driver = package(DRIVER, False)[0]
            server, info = package(SERVER, False)
            reason = policy(driver, abi(info))
            if reason:
                hint = "Check furros-drivers --display-report before starting X11."
                if server == "26.1.0-4" and driver == "580.196.11-1":
                    hint += " To check recovery options run furros-drivers --repair-x11 --check."
                raise ValueError(f"Xorg {server} {reason} NVIDIA {driver}. {hint}")
    elif args == ["--transaction"]:
        check(sys.stdin.read().splitlines())
    elif args == ["--aur"]:
        # An AUR helper builds outside this transaction. It cannot provide an
        # authenticated version to the hook before its separate system upgrade.
        if SERVER in query("-Qq").splitlines() and any(
                abi(package(SERVER, sync)[1]) >= 28 for sync in (False, True)):
            raise ValueError("Check NVIDIA 580xx compatibility with Xorg ABI 28 before installing from the AUR.")
    else:
        raise ValueError("Expected --transaction, --check-x11, --aur or --hook-dirs.")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"FurrOS Xorg: {error}")
