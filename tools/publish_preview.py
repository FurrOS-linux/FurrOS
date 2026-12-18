"""Promote a sealed 4.5 preview draft only after the matching main checks pass."""
import argparse
import base64
import hashlib
import os
import json
from pathlib import Path
import re
import subprocess
import tempfile

import release_downloads

REPO = "FurrOS-linux/FurrOS"
MANIFEST = "FurrOS-preview.json"
SIGNER = "37B416746728B351E93F41265FFA17E1067D5A38"
PUBLIC_KEY = base64.b64decode("mDMEaxlqYBYJKwYBBAHaRw8BAQdAN8e9JZTg7fZr6b6LzQkf2pRG+kMiAx74ix/YTdJSwU+0EkZ1cnJPUyBJU08gU2lnbmluZ4iWBBMWCgA+FiEEN7QWdGcos1HpP0EmX/oX4QZ9WjgFAmsZamACGwMFCQHhM4AFCwkIBwIGFQoJCAsCBBYCAwECHgECF4AACgkQX/oX4QZ9Wji0FgD/QS33uQBBxEWtKcjUSUWs+xWZzSUhwkH41ZttVVZ517sBAJ+pQxFtsbb2lBow0fVuTCRQ6QH0QYojGDdr/D2W8ysI")
CHECKS = ("iso.yml", "ubuntu.yml", "downloader.yml")
VERSION = "1.0-beta.4.5"
DOWNLOADER = "FurrOS-Downloader-4.3.2.1-4.5.exe"
TAG = r"v1\.0-beta\.4\.5-rc[1-9][0-9]{0,3}"


def api(path, *args):
    return subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}", *args])


def get(path):
    return json.loads(api(path))


def seal(draft, assets, commit):
    tag = draft["tag_name"]
    if (draft["draft"] is not True or draft["prerelease"] is not True
            or not re.fullmatch(TAG, tag) or not re.fullmatch("[0-9a-f]{40}", commit)
            or not draft["body"] or not draft["name"]):
        raise ValueError("Expected a complete 4.5 RC prerelease draft")
    files = {}
    for item in assets:
        name = item["name"]
        if (not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,160}", name)
                or item["state"] != "uploaded" or item["size"] <= 0
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", item["digest"] or "")
                or name in files):
            raise ValueError("Unexpected or incomplete asset")
        files[name] = item["digest"]
    for name in (MANIFEST, MANIFEST + ".sig"):
        files.pop(name, None)
    expected = set()
    for prefix in ("furros", "furros-offline", "furros-ubuntu"):
        image = f"{prefix}-{VERSION}-x86_64.iso"
        ubuntu = prefix == "furros-ubuntu"
        suffix = ".ubuntu" if ubuntu else ".preview"
        parts = [n for n in files if n.startswith(image + suffix + ".part")]
        if not parts:
            raise ValueError(f"No parts for {image}")
        expected.update(image + suffix + f".part{i}" + (f"-of-{len(parts)}" if ubuntu else "")
                        for i in range(1, len(parts) + 1))
        expected.update((image + ".sig", image + (".ubuntu.sha256" if ubuntu else ".sha256")))
    if DOWNLOADER in files:
        expected.update(DOWNLOADER + ext for ext in ("", ".sig", ".sha256"))
    if set(files) != expected:
        raise ValueError("Expected all numbered ISO parts, checksums and release signatures only")
    fields = dict(repository=REPO, commit=commit, tag=tag, release_id=draft["id"],
                  title=draft["name"], notes=draft["body"], files=files)
    return (json.dumps(fields, sort_keys=True, ensure_ascii=False, indent=2) + "\n").encode()


def verify(payload, signature):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        key = root / "release.gpg"
        key.write_bytes(PUBLIC_KEY)
        sig = root / "manifest.sig"
        sig.write_bytes(signature)
        result = subprocess.check_output(
            ["gpgv", "--status-fd", "1", "--keyring", str(key), str(sig), "-"], input=payload)
        if not any(row.startswith(f"[GNUPG:] VALIDSIG {SIGNER} ".encode())
                   for row in result.splitlines()):
            raise ValueError("A production release signature is required")


def check_runs(commit, *, allow_pending=False):
    if get("commits/main")["sha"] != commit:
        raise ValueError("main has moved")
    for workflow in CHECKS:
        runs = get(f"actions/workflows/{workflow}/runs?branch=main&head_sha={commit}&per_page=30")
        matching = [r for r in runs["workflow_runs"] if r["event"] in ("push", "workflow_dispatch")
                    and r["head_sha"] == commit and r["head_repository"]["full_name"] == REPO]
        if allow_pending and (not matching or matching[0]["status"] != "completed"):
            return False
        if not matching or matching[0]["conclusion"] != "success":
            raise ValueError(f"Missing successful {workflow} for this commit")
    return True


def load(release_id, commit):
    draft = get(f"releases/{release_id}")
    if draft["id"] != release_id or not re.fullmatch(TAG, draft["tag_name"]):
        raise ValueError("Invalid prerelease tag")
    target = get(f"git/ref/tags/{draft['tag_name']}")["object"]
    if target["type"] == "tag":
        target = get(f"git/tags/{target['sha']}")["object"]
    if target["type"] != "commit" or target["sha"] != commit:
        raise ValueError("Tag does not match the tested commit")
    assets = json.loads(api(f"releases/{release_id}/assets?per_page=100", "--paginate", "--slurp"))
    items = [item for page in assets for item in page]
    # Downloads change counters even while we verify an immutable asset.
    return seal(draft, items, commit), {
        a["name"]: {k: a[k] for k in ("id", "size", "digest")} for a in items}


def verify_images(assets, tag):
    pins = json.loads(Path(__file__).with_name(f"images-{VERSION}.json").read_bytes())
    if pins.get("tag") != tag:
        raise ValueError("The downloader is built for a different preview")
    if DOWNLOADER in assets:
        def fetch(suffix, limit):
            item = assets[DOWNLOADER + suffix]
            if item["size"] > limit:
                raise ValueError("Oversized downloader asset")
            data = api(f"releases/assets/{item['id']}", "-H", "Accept: application/octet-stream")
            if "sha256:" + hashlib.sha256(data).hexdigest() != item["digest"]:
                raise ValueError("Corrupt downloader asset")
            return data
        exe = fetch("", 128 * 1024**2)
        if fetch(".sha256", 1024).decode("ascii").split() != [hashlib.sha256(exe).hexdigest(), DOWNLOADER]:
            raise ValueError("Downloader checksum mismatch")
        verify(exe, fetch(".sig", 8192))
    # Keep one image at a time. Never run or mount any downloaded payload.
    for prefix in ("furros", "furros-offline", "furros-ubuntu"):
        image = f"{prefix}-{VERSION}-x86_64.iso"
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            key = root / "release.gpg"
            key.write_bytes(PUBLIC_KEY)
            for name, item in assets.items():
                if not name.startswith(image + "."):
                    continue
                path = root / name
                with path.open("xb") as out:
                    subprocess.run(["gh", "api", f"repos/{REPO}/releases/assets/{item['id']}",
                                    "-H", "Accept: application/octet-stream"], stdout=out, check=True)
                with path.open("rb") as stream:
                    if "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest() != item["digest"]:
                        raise ValueError("Uploaded bytes differ from the signed manifest")
            paths = release_downloads.verify(root, image, key, preview=True)
            if (sum(p.stat().st_size for p in paths[:-2]) != pins[image]["length"]
                    or paths[-2].read_text(encoding="ascii").split()[0] != pins[image]["sha256"]):
                raise ValueError("The ISO does not match the downloader")


def publish(release_id, commit):
    if not check_runs(commit, allow_pending=os.getenv("GITHUB_EVENT_NAME") == "workflow_run"):
        print("Waiting for the other workflows for this commit.")
        return
    payload, assets = load(release_id, commit)
    def read(name):
        item = assets[name]
        if item["size"] > 262144:
            raise ValueError("Unexpected manifest size")
        return api(f"releases/assets/{item['id']}", "-H", "Accept: application/octet-stream")
    if read(MANIFEST) != payload:
        raise ValueError("The draft has changed since signing")
    verify(payload, read(MANIFEST + ".sig"))
    verify_images(assets, json.loads(payload)["tag"])
    check_runs(commit)
    if load(release_id, commit) != (payload, assets):
        raise ValueError("The draft changed during verification")
    result = json.loads(api(f"releases/{release_id}", "--method", "PATCH",
                            "-F", "draft=false", "-F", "prerelease=true", "-f", "make_latest=false"))
    if result["draft"] or not result["prerelease"]:
        raise RuntimeError("Unexpected publication result")
    print(result["html_url"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release_id", type=int)
    parser.add_argument("commit")
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    if args.release_id <= 0 or not re.fullmatch("[0-9a-f]{40}", args.commit):
        parser.error("Pass a positive draft ID and full commit SHA")
    if args.publish:
        publish(args.release_id, args.commit)
    else:
        with Path(MANIFEST).open("xb") as file:
            file.write(load(args.release_id, args.commit)[0])
