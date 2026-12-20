#!/usr/bin/env python3
"""Check the published bytes and conditional GET behaviour of FurrOS package mirrors."""
import argparse
from email.utils import formatdate
import hashlib
from http.client import HTTPConnection, HTTPException, HTTPSConnection
import json

import update_feeds as feeds

channel = feeds.channel
INDEXES = ("furros.db", "furros.db.sig", "furros.files", "furros.files.sig")
ROLLOUTS = (*channel.EARLY_ARCH, *channel.ARCH_SOURCES[:-1], "rolling")
BLOCK = 256 * 1024


def check_file(connection, path, digest, *, conditional=False):
    headers = {"Accept-Encoding": "identity", "User-Agent": "FurrOS-Mirror-Check/4.6"}
    if conditional:
        # A fresh installation from an OLD ISO can have a local .db timestamp
        # newer than the release being served. A 304 would mix the old .db
        # with the new detached signature, even on a correctly signed server.
        headers["If-Modified-Since"] = formatdate(usegmt=True)
    connection.request("GET", path, headers=headers)
    with connection.getresponse() as response:
        if response.status == 304 and conditional:
            raise ValueError(f"{path}: 304 would leave a stale pacman index. "
                             "Disable If-Modified-Since for mutable pacman indexes.")
        if response.status != 200:
            raise ValueError(f"{path}: HTTP {response.status}")
        if response.getheader("Content-Encoding", "identity").lower() != "identity":
            raise ValueError(f"{path}: unexpected content encoding")
        limit = (1 << 30) if path.endswith((".deb", ".pkg.tar.zst")) else (32 << 20)
        received = 0
        checksum = hashlib.sha256()
        while data := response.read(BLOCK):
            received += len(data)
            if received > limit:
                raise ValueError(f"{path}: file is too large")
            checksum.update(data)
        if received == 0 or checksum.hexdigest() != digest:
            raise ValueError(f"{path}: SHA-256 does not match the reviewed release")
        if conditional and response.getheader("Last-Modified"):
            raise ValueError(f"{path}: Last-Modified can cause libcurl to discard a fresh index "
                             "even on HTTP 200. Remove it for mutable pacman indexes.")


def checks(pins, *, rollout=None, metadata_only=False):
    if rollout is not None and rollout not in ROLLOUTS:
        raise ValueError("Unsupported previous channel")
    for base, folder, metadata in (("arch", "x86_64", feeds.PACMAN), ("ubuntu", "apt/amd64", feeds.APT)):
        if rollout and base != "arch":
            continue
        version = rollout or channel.TARGET
        prefixes = ["/repo/" if version == "rolling" else f"/repo/{version}/"]
        # A stock furros-mirrorlist can replace the old versioned endpoint
        # with /repo/x86_64 during the first successful pacman transaction.
        # Always exercise the route taken by the next furros-update as well.
        if rollout and rollout != "rolling":
            prefixes.append("/repo/")
        for prefix in prefixes:
            for name, digest in sorted(pins[base].items()):
                if metadata_only and name not in metadata:
                    continue
                path = prefix + folder + "/" + name
                yield path, digest, False
                if name in INDEXES:
                    yield path, digest, True


def verify(connection, manifest, *, rollout=None, metadata_only=False):
    feeds.pins(manifest, channel.preview_tag())
    total = 0
    try:
        for path, digest, conditional in checks(manifest, rollout=rollout, metadata_only=metadata_only):
            check_file(connection, path, digest, conditional=conditional)
            total += 1
        return total
    finally:
        connection.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--host", choices=channel.HOSTS, help="By default test all three mirrors")
    target.add_argument("--local-port", type=int, help="Only probe an isolated loopback HTTP staging server")
    parser.add_argument("--metadata-only", action="store_true", help="Skip packages, check indexes and keys")
    parser.add_argument("--rollout", choices=ROLLOUTS, help="Test a previous Arch path and the rolling path used on subsequent updates")
    args = parser.parse_args()
    hosts = [args.host] if args.host else channel.HOSTS
    if args.local_port is not None:
        if not 1 <= args.local_port <= 65535:
            parser.error("Invalid staging port")
        hosts = ["127.0.0.1"]
    manifest = json.loads(feeds.MANIFEST.read_bytes())
    errors = []
    for host in hosts:
        connection = (HTTPConnection(host, args.local_port, timeout=30) if args.local_port
                      else HTTPSConnection(host, timeout=30))
        try:
            count = verify(connection, manifest, rollout=args.rollout, metadata_only=args.metadata_only)
        except (ValueError, HTTPException, OSError) as exc:
            errors.append(f"{host}: {exc}")
        else:
            print(f"{host}: {count} checks passed for {args.rollout or channel.TARGET}")
    if errors:
        raise SystemExit("\n".join(errors))


if __name__ == "__main__":
    main()
