#!/usr/bin/env python3
"""Sign an approved release request without executing any build artifacts."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile


ARTIFACTS = {
    "repo": re.compile(r"(?:[\w.+-]+\.pkg\.tar\.zst|furros\.(?:db|files)(?:\.tar\.zst)?)", re.ASCII),
    "iso": re.compile(r"FurrOS[-\w.]+(?:\.iso(?:\.part\d+)?|\.sh|\.json|\.sha256)", re.ASCII),
}


def plan(request):
    if not re.fullmatch(r"[a-f0-9]{40}", request["commit"]):
        raise ValueError("Invalid source commit")
    seen = set()
    for item in request["artifacts"]:
        name, role, digest = item["name"], item["role"], item["sha256"]
        if (role not in ARTIFACTS or not ARTIFACTS[role].fullmatch(name)
                or name in seen or not re.fullmatch(r"[a-f0-9]{64}", digest)):
            raise ValueError("Invalid or duplicate approved artifact")
        seen.add(name)
        yield name, role, digest
    if not seen:
        raise ValueError("No approved artifacts")


def stage(source, destination, expected):
    with os.fdopen(os.open(source, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as src:
        if not stat.S_ISREG(os.fstat(src.fileno()).st_mode):
            raise ValueError(f"Expected regular file: {source.name}")
        with destination.open("xb") as dst:
            shutil.copyfileobj(src, dst)
    with destination.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"SHA-256 mismatch: {source.name}")


def sign(request_file, incoming, output, key_root, keys):
    request = json.loads(request_file.read_text(encoding="utf-8"))
    artifacts = list(plan(request))
    for role in {role for _, role, _ in artifacts}:
        if not re.fullmatch(r"[A-F0-9]{40}", keys[role]):
            raise ValueError(f"Expected a full fingerprint for {role}")
    output.mkdir(mode=0o700, parents=True, exist_ok=True)
    final = output / request["commit"]
    if final.exists():
        raise FileExistsError(final)
    with tempfile.TemporaryDirectory(prefix=".signing-", dir=output) as temp:
        work = Path(temp)
        for name, _, digest in artifacts:
            stage(incoming / name, work / name, digest)
        for name, role, _ in artifacts:
            gpg = ["gpg", "--no-options", "--batch", "--no-tty", "--homedir", str(key_root / role)]
            signature = work / (name + ".sig")
            subprocess.run(gpg + ["--local-user", keys[role], "--output", str(signature),
                                  "--detach-sign", "--", str(work / name)], check=True)
            subprocess.run(gpg + ["--assert-signer", keys[role], "--verify",
                                  str(signature), str(work / name)], check=True)
            (work / name).unlink()
        (work / "approved.json").write_text(json.dumps(request, indent=2) + "\n", encoding="utf-8")
        work.rename(final)
    return final


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("approval", "incoming", "output", "key_root", "fingerprints"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    print(sign(args.approval, args.incoming, args.output, args.key_root,
               json.loads(args.fingerprints.read_text(encoding="utf-8"))))


if __name__ == "__main__":
    main()
