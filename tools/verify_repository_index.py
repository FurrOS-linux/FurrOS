#!/usr/bin/env python3
"""Verify that neither signed repository index refers to a different package set."""

import base64
import hashlib
import subprocess
import sys
from pathlib import Path


def describe_index(path):
    output = subprocess.check_output(
        ["bsdtar", "-xOf", path, "--include", "*/desc"], encoding="utf-8"
    )
    packages = {}
    seen_names = set()
    fields = None
    for section in output.strip().split("\n\n"):
        field, _, value = section.partition("\n")
        if field == "%FILENAME%":
            if value in packages:
                raise ValueError(f"{path}: repeated package file {value}")
            fields = {}
            packages[value] = fields
        if field in {"%NAME%", "%SHA256SUM%", "%PGPSIG%"}:
            if fields is None:
                raise ValueError(f"{path}: package metadata is missing its filename")
            if field in fields:
                raise ValueError(f"{path}: repeated package field {field}")
            fields[field] = value
        if field == "%NAME%":
            if value in seen_names:
                raise ValueError(f"{path}: repeated package name {value}")
            seen_names.add(value)
    return packages, seen_names


def main(paths):
    required = {
        "furros-academy", "furros-branding", "furros-drivers", "furros-keyring",
        "furros-mirrorlist", "furros-staya", "furros-wallpapers",
    }
    split = {"furros-core", "furros-update", "furros-control-center", "furros-report", "furros-desktop"}
    expected = {}
    for name in paths:
        with Path(name).open("rb") as package:
            checksum = hashlib.file_digest(package, "sha256").hexdigest()
        signature = Path(name + ".sig").read_bytes()
        expected[name] = (checksum, signature)

    databases = [describe_index(name) for name in ("furros.db", "furros.files")]
    for packages, names in databases:
        if names & split and not split <= names:
            raise ValueError("incomplete FurrOS 4.7 package set")
        if not required <= names or packages.keys() != expected.keys():
            raise ValueError("the index package set does not match the signed release packages")
        for name, (checksum, signature) in expected.items():
            fields = packages[name]
            if (
                not fields.get("%NAME%")
                or fields.get("%SHA256SUM%") != checksum
                or base64.b64decode(fields.get("%PGPSIG%", ""), validate=True) != signature
            ):
                raise ValueError(f"the index hash or embedded signature does not match {name}")
    if databases[0] != databases[1]:
        raise ValueError("package metadata in the two indexes differs")


if __name__ == "__main__":
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Invalid FurrOS repository: {error}")
