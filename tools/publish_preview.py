"""Promote a sealed 4.6 preview draft only after the matching main checks pass."""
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
import update_feeds

REPO = "FurrOS-linux/FurrOS"
MANIFEST = "FurrOS-preview.json"
SIGNER = "37B416746728B351E93F41265FFA17E1067D5A38"
PUBLIC_KEY = base64.b64decode("mDMEaxlqYBYJKwYBBAHaRw8BAQdAN8e9JZTg7fZr6b6LzQkf2pRG+kMiAx74ix/YTdJSwU+0EkZ1cnJPUyBJU08gU2lnbmluZ4iWBBMWCgA+FiEEN7QWdGcos1HpP0EmX/oX4QZ9WjgFAmsZamACGwMFCQHhM4AFCwkIBwIGFQoJCAsCBBYCAwECHgECF4AACgkQX/oX4QZ9Wji0FgD/QS33uQBBxEWtKcjUSUWs+xWZzSUhwkH41ZttVVZ517sBAJ+pQxFtsbb2lBow0fVuTCRQ6QH0QYojGDdr/D2W8ysI")
CHECKS = ("iso.yml", "ubuntu.yml", "downloader.yml")
VERSION = "1.0-beta.4.6"
DOWNLOADER = "FurrOS-Downloader-4.3.2.1-4.6.exe"
MIGRATION = "FurrOS-Migrate-to-4.6.sh"
PROGRAM_LIMITS = {DOWNLOADER: 128 * 1024**2, MIGRATION: 16 * 1024**2}
TAG = r"v1\.0-beta\.4\.6-rc[1-9][0-9]{0,3}"


def api(path, *args):
    return subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}", *args])


def get(path):
    return json.loads(api(path))


def seal(draft, assets, commit):
    tag = draft["tag_name"]
    if (draft["draft"] is not True or draft["prerelease"] is not True
            or not re.fullmatch(TAG, tag) or not re.fullmatch("[0-9a-f]{40}", commit)
            or not draft["body"] or not draft["name"]):
        raise ValueError("Expected a complete 4.6 RC prerelease draft")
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
    validate_inventory(tag, files)
    fields = dict(repository=REPO, commit=commit, tag=tag, release_id=draft["id"],
                  title=draft["name"], notes=draft["body"], files=files)
    return (json.dumps(fields, sort_keys=True, ensure_ascii=False, indent=2) + "\n").encode()


def validate_inventory(tag, files):
    """Require the same payload locally and on the draft, excluding the draft seal."""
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
    for program in (DOWNLOADER, MIGRATION):
        expected.update(program + ext for ext in ("", ".sig", ".sha256"))
    updates = update_feeds.expected_assets(tag)
    if any(files.get(name) != digest for name, digest in updates.items()):
        raise ValueError("Missing or modified signed native update assets")
    expected.update(updates)
    if set(files) != expected:
        raise ValueError("Expected ISO parts, downloader, migration tool, update feeds, checksums and signatures")


def verify(payload, signature):
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        key = root / "release.gpg"
        key.write_bytes(PUBLIC_KEY)
        sig = root / "manifest.sig"
        sig.write_bytes(signature)
        result = subprocess.check_output(
            ["gpgv", "--status-fd", "1", "--keyring", release_downloads.gpg_path(key),
             release_downloads.gpg_path(sig), "-"], input=payload)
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


def verify_program(assets, program, limit):
    def fetch(suffix, maximum):
        item = assets[program + suffix]
        if not 0 < item["size"] <= maximum:
            raise ValueError(f"Invalid asset size for {program + suffix}")
        data = api(f"releases/assets/{item['id']}", "-H", "Accept: application/octet-stream")
        if len(data) != item["size"] or "sha256:" + hashlib.sha256(data).hexdigest() != item["digest"]:
            raise ValueError(f"Corrupt asset for {program + suffix}")
        return data

    verify_program_files(program, fetch, limit)


def verify_program_files(program, fetch, limit):
    payload = fetch("", limit)
    if fetch(".sha256", 1024).decode("ascii").split() != [hashlib.sha256(payload).hexdigest(), program]:
        raise ValueError(f"Checksum mismatch for {program}")
    verify(payload, fetch(".sig", 8192))


def migration_command(tag, digest):
    if not re.fullmatch(TAG, tag) or not re.fullmatch("[a-f0-9]{64}", digest):
        raise ValueError("Invalid candidate or migration checksum")
    download = f"https://github.com/{REPO}/releases/download/{tag}/{MIGRATION}"
    return ('(d=$(mktemp -d) && cd "$d" && '
            f"curl -q -fsSL --proto '=https' --proto-redir '=https' '{download}' -o upgrade.sh && "
            f"echo '{digest}  upgrade.sh' | sha256sum -c - && sudo bash ./upgrade.sh)")


def verify_images(assets, tag):
    pins = json.loads(Path(__file__).with_name(f"images-{VERSION}.json").read_bytes())
    if pins.get("tag") != tag:
        raise ValueError("The downloader is built for a different preview")
    for program, limit in PROGRAM_LIMITS.items():
        verify_program(assets, program, limit)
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
                    or [assets[p.name]["digest"] for p in paths[:-2]]
                    != ["sha256:" + digest for digest in pins[image]["parts"]]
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
    data = json.loads(payload)
    if migration_command(data["tag"], assets[MIGRATION]["digest"][7:]) not in data["notes"]:
        raise ValueError("Release notes do not contain the verified migration command")
    verify_images(assets, data["tag"])
    check_runs(commit)
    if load(release_id, commit) != (payload, assets):
        raise ValueError("The draft changed during verification")
    # Keep the reviewed RC tag explicit. Omitting it while editing a draft
    # can cause GitHub to assign an untagged placeholder.
    result = json.loads(api(f"releases/{release_id}", "--method", "PATCH",
                            "-f", f"tag_name={data['tag']}", "-F", "draft=false",
                            "-F", "prerelease=true", "-f", "make_latest=false"))
    if (result["id"] != release_id or result["tag_name"] != data["tag"]
            or result["draft"] is not False or result["prerelease"] is not True):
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
        payload, assets = load(args.release_id, args.commit)
        data = json.loads(payload)
        command = migration_command(data["tag"], assets[MIGRATION]["digest"][7:])
        if command not in data["notes"]:
            parser.error("Add this command to the release notes before signing:\n" + command)
        with Path(MANIFEST).open("xb") as file:
            file.write(payload)
