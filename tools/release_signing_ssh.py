#!/usr/bin/env python3
"""Restricted SSH entry point for signing approved FurrOS artifacts."""

import json
from pathlib import Path
import re
import sys
import tempfile

from release_signer import plan, sign


BASE = Path("/var/lib/furros-package-signing")
MAX_PACKAGE_BYTES = 512 * 1024 * 1024


def main(stream):
    header = stream.readline(4097)
    if len(header) > 4096 or not header.endswith(b"\n"):
        raise ValueError("Invalid request header")
    request = json.loads(header)
    [(name, role, _)] = list(plan(request))
    size = request["size"]
    package = role == "repo" and re.fullmatch(
        r"(?:furros-[a-z]+|furrboot)-[\w.+-]+\.pkg\.tar\.zst", name, re.ASCII
    )
    index = role == "repo" and name in ("furros.db", "furros.files")
    migration = role == "iso" and re.fullmatch(
        r"FurrOS-Migrate-to-4\.(?:6(?:-hotfix[1-9][0-9]*)?|7)\.sh", name
    )
    limit = MAX_PACKAGE_BYTES if package else 16 * 1024 * 1024
    if not (package or index or migration) or type(size) is not int or not 0 < size <= limit:
        raise ValueError("Artifact is outside this signer's scope")
    with tempfile.TemporaryDirectory(prefix="request-", dir=BASE) as folder:
        work = Path(folder)
        with (work / name).open("xb") as package:
            remaining = size
            while remaining:
                block = stream.read(min(remaining, 1024 * 1024))
                if not block:
                    raise ValueError("Truncated package")
                package.write(block)
                remaining -= len(block)
        if stream.read(1):
            raise ValueError("Unexpected trailing content")
        request_file = work / "approved.json"
        request_file.write_text(json.dumps(request), encoding="utf-8")
        keys = json.loads((BASE / "fingerprints.json").read_text(encoding="utf-8"))
        signed = sign(request_file, work, work / "signed", BASE / "keys", keys)
        sys.stdout.buffer.write((signed / (name + ".sig")).read_bytes())


if __name__ == "__main__":
    main(sys.stdin.buffer)
