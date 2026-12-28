#!/usr/bin/env python3
"""Verify an approved 4.7 request and collect its detached signatures."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile


FILES = {
    "furros.db": "repo",
    "furros.files": "repo",
    "FurrOS-Migrate-to-4.7.sh": "iso",
}
KEYS = {
    "repo": ("furros-package-signing-public.asc", "5F0751FABFB70AB57362FFB4B72F620D0762C85A"),
    "iso": ("furros-iso-signing-public.asc", "37B416746728B351E93F41265FFA17E1067D5A38"),
}
MANIFEST = "4.7-index-and-migration-signing-request.json"


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def load_request(directory, expected):
    manifest = directory / MANIFEST
    if (manifest.is_symlink() or not manifest.is_file() or manifest.stat().st_size > 64 * 1024
            or not re.fullmatch(r"[a-f0-9]{64}", expected) or sha256(manifest) != expected):
        raise ValueError("Approval manifest SHA-256 mismatch")
    request = json.loads(manifest.read_bytes())
    items = request["artifacts"]
    if len(items) != len(FILES) or {item["name"] for item in items} != set(FILES):
        raise ValueError("Expected both 4.7 indexes and the 4.7 migration script")
    for item in items:
        path = directory / item["name"]
        if (path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= 16 * 1024 * 1024
                or item.get("role", FILES[path.name]) != FILES[path.name] or sha256(path) != item["sha256"]):
            raise ValueError(f"Unapproved content: {path.name}")
    return items


def sign(directory, items, commit, identity, known_hosts, output):
    if not re.fullmatch(r"[a-f0-9]{40}", commit):
        raise ValueError("Invalid source commit")
    output.mkdir()
    with tempfile.TemporaryDirectory() as home:
        gpg = ["gpg", "--no-options", "--batch", "--homedir", home]
        for public_key, _ in KEYS.values():
            subprocess.run(gpg + ["--import", str(Path(__file__).with_name(public_key))], check=True)
        for item in items:
            path = directory / item["name"]
            role = FILES[path.name]
            approved = {"name": path.name, "role": role, "sha256": item["sha256"]}
            data = path.read_bytes()
            if hashlib.sha256(data).hexdigest() != item["sha256"]:
                raise ValueError(f"Approved input changed before signing: {path.name}")
            request = {"commit": commit, "size": len(data), "artifacts": [approved]}
            signature = subprocess.check_output(
                ["ssh", "-T", "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes",
                 "-o", "StrictHostKeyChecking=yes", "-o", f"UserKnownHostsFile={known_hosts}",
                 "-i", identity, "furros-package-sign@fpimc.ru"],
                input=json.dumps(request).encode() + b"\n" + data,
            )
            target = output / path.name
            target.write_bytes(data)
            sig = output / (path.name + ".sig")
            sig.write_bytes(signature)
            status = subprocess.check_output(gpg + ["--status-fd", "1", "--verify", str(sig), str(target)], text=True)
            fingerprints = [line.split()[2] for line in status.splitlines()
                            if line.startswith("[GNUPG:] VALIDSIG ")]
            if fingerprints != [KEYS[role][1]] or sha256(target) != item["sha256"]:
                raise ValueError(f"Signature or SHA-256 mismatch: {path.name}")
            (output / (path.name + ".sha256")).write_text(
                f"{item['sha256']}  {path.name}\n", encoding="ascii"
            )
    shutil.copyfile(directory / MANIFEST, output / MANIFEST)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("manifest_sha256")
    parser.add_argument("--sign", nargs=4, metavar=("COMMIT", "SSH_KEY", "KNOWN_HOSTS", "OUTPUT"))
    args = parser.parse_args()
    items = load_request(args.directory, args.manifest_sha256)
    if args.sign:
        commit, key, known_hosts, output = args.sign
        sign(args.directory, items, commit, key, known_hosts, Path(output))
    else:
        print("Approved SHA-256 request\n\n```text")
        for item in items:
            print(item["sha256"], item["name"])
        print("```")


if __name__ == "__main__":
    main()
