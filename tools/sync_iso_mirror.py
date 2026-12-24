"""Synchronize a mirror's downloads directory from signed FurrOS releases."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.error import URLError
from urllib.request import Request, urlopen

from publish_preview import MANIFEST, PUBLIC_KEY, REPO, verify
from release_downloads import gpg_path, parts

API = f"https://api.github.com/repos/{REPO}/releases?per_page=30"
DOWNLOAD = f"https://github.com/{REPO}/releases/download"
PIN = re.compile(r"sha256:[0-9a-f]{64}")
TAG = re.compile(r"v[0-9]+(?:\.[0-9]+)*(?:-beta(?:\.[0-9]+)*)(?:-(?:rc|r)[0-9]+)?|v[0-9]+(?:\.[0-9]+)*")


def fetch(url, limit):
    with urlopen(Request(url, headers={"User-Agent": "FurrOS-ISO-mirror"}), timeout=60) as response:
        body = response.read(limit + 1)
    if len(body) > limit:
        raise ValueError(f"Oversized response: {url}")
    return body


def candidates():
    url = API
    while url:
        with urlopen(Request(url, headers={"User-Agent": "FurrOS-ISO-mirror"}), timeout=30) as response:
            page = json.loads(response.read(16 * 1024**2))
            following = re.search(r'<([^>]+)>; rel="next"', response.headers.get("Link", ""))
        for release in page:
            tag = release["tag_name"]
            assets = {asset["name"] for asset in release["assets"] if asset["state"] == "uploaded"}
            if not release["draft"] and TAG.fullmatch(tag) and {MANIFEST, MANIFEST + ".sig"} <= assets:
                yield release
        url = following[1] if following else None
        if url and not url.startswith(API.partition("?")[0] + "?"):
            raise ValueError("Unexpected pagination endpoint")


def transfer(url, target, asset, pin):
    if not PIN.fullmatch(pin) or asset.get("digest") != pin or not 0 < asset["size"] < 2**31:
        raise ValueError(f"Unverified release asset {target.name}")
    digest = hashlib.sha256()
    remaining = asset["size"]
    with urlopen(Request(url, headers={"User-Agent": "FurrOS-ISO-mirror"}), timeout=90) as response:
        with target.open("xb") as out:
            while remaining and (block := response.read(min(remaining, 1024**2))):
                out.write(block)
                digest.update(block)
                remaining -= len(block)
            if remaining or response.read(1) or "sha256:" + digest.hexdigest() != pin:
                raise ValueError(f"Corrupt release asset {target.name}")


def sync(root, release):
    tag = release["tag_name"]
    base = f"{DOWNLOAD}/{tag}"
    payload = fetch(f"{base}/{MANIFEST}", 1024**2)
    signature = fetch(f"{base}/{MANIFEST}.sig", 8192)
    verify(payload, signature)
    seal = json.loads(payload)
    if seal["repository"] != REPO or seal["tag"] != tag or seal["release_id"] != release["id"]:
        raise ValueError("Release seal does not match the GitHub release")
    # Keep old URLs valid if assets under the same tag are ever replaced.
    revision = hashlib.sha256(payload).hexdigest()
    version = re.sub(r"-(?:rc|r)[0-9]+$", "", tag[1:])
    assets = {asset["name"]: asset for asset in release["assets"] if asset["state"] == "uploaded"}
    destination = root / "iso" / tag / revision
    destination.parent.mkdir(parents=True, exist_ok=True)
    if not destination.exists():
        with tempfile.TemporaryDirectory(dir=root / "iso") as workspace:
            stage = Path(workspace) / "media"
            stage.mkdir(mode=0o755)
            images = [f"{prefix}-{version}-x86_64.iso" for prefix in ("furros", "furros-offline", "furros-ubuntu")]
            entries = []
            keyring = Path(workspace) / "iso.gpg"
            keyring.write_bytes(PUBLIC_KEY)
            for image in images:
                ubuntu = image.startswith("furros-ubuntu-")
                checksum = image + (".ubuntu.sha256" if ubuntu else ".sha256")
                prefix = image + (".ubuntu.part" if ubuntu else ".preview.part")
                names = [name for name in seal["files"] if name.startswith(prefix)
                         and re.fullmatch(r"[1-9][0-9]{0,2}(?:-of-[1-9][0-9]{0,2})?", name[len(prefix):])]
                for name in [*names, checksum, image + ".sig"]:
                    transfer(f"{base}/{name}", stage / name, assets[name], seal["files"][name])
                ordered = parts(stage, image, preview=True)
                with (stage / image).open("xb") as out:
                    for part in ordered:
                        with part.open("rb") as source:
                            shutil.copyfileobj(source, out, length=1024**2)
                full = stage / image
                expected, filename = (stage / checksum).read_text(encoding="ascii").split()
                with full.open("rb") as source:
                    actual = hashlib.file_digest(source, "sha256").hexdigest()
                if filename.removeprefix("*") != image or actual != expected:
                    raise ValueError(f"Incorrect reconstructed ISO checksum: {image}")
                subprocess.run(["gpgv", "--keyring", gpg_path(keyring), gpg_path(stage / (image + ".sig")),
                                gpg_path(full)], check=True)
                entries.append(dict(iso=image, parts=[part.name for part in ordered],
                                    checksum=checksum, signature=image + ".sig", sha256=actual))
            (stage / "index.json").write_text(json.dumps(dict(tag=tag, revision=revision, images=entries)) + "\n",
                                             encoding="utf-8")
            stage.rename(destination)
    with tempfile.NamedTemporaryFile(dir=root, delete=False) as pointer:
        pointer.write((destination / "index.json").read_bytes())
        temporary = Path(pointer.name)
    try:
        temporary.chmod(0o644)
        os.replace(temporary, root / "iso-current.json")
    finally:
        temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("downloads", type=Path, help="Local web directory for /downloads/")
    root = parser.parse_args().downloads.resolve(strict=True)
    for candidate in candidates():
        try:
            sync(root, candidate)
        except (URLError, ValueError, KeyError, subprocess.CalledProcessError) as error:
            print(f"{candidate['tag_name']}: {error}", flush=True)
            if (root / "iso-current.json").exists():
                raise SystemExit(1)
        else:
            return
    raise SystemExit("No usable signed FurrOS ISO release")


if __name__ == "__main__":
    main()
