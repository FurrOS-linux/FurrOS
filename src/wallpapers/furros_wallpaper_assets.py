"""Fetch one wallpaper video from the mirrors pinned by the FurrOS image."""

import argparse
import hashlib
import json
import re
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.parse import urlsplit


VIDEO_NAME = re.compile(r"anim-[a-z0-9-]+\.mp4\Z")
SHA256 = re.compile(r"[0-9a-f]{64}\Z")
TOTAL_TIMEOUT = 240
MIRROR_TIMEOUT = 120


def _mirror_base(value):
    if not isinstance(value, str) or any(c.isspace() or ord(c) < 32 or ord(c) == 127 or c == "\\" for c in value):
        return False
    try:
        url = urlsplit(value)
        return (
            url.scheme == "https"
            and bool(url.hostname)
            and (url.port is None or url.port > 0)
            and url.username is None
            and url.password is None
            and "#" not in value
            and "?" not in value
        )
    except ValueError:
        return False


def _video_entry(filename, metadata):
    return (
        isinstance(filename, str)
        and VIDEO_NAME.fullmatch(filename) is not None
        and isinstance(metadata, dict)
        and isinstance(metadata.get("sha256"), str)
        and SHA256.fullmatch(metadata["sha256"]) is not None
        and type(metadata.get("size")) is int
        and metadata["size"] > 0
    )


def load_video_manifest(path: Path) -> dict:
    """Return a validated manifest or an empty one when it cannot be used."""
    empty = {"mirrors": [], "videos": {}}
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return empty
    if not isinstance(manifest, dict):
        return empty
    mirrors, videos = manifest.get("mirrors"), manifest.get("videos")
    if not isinstance(mirrors, list) or not all(_mirror_base(url) for url in mirrors):
        return empty
    if not isinstance(videos, dict) or not all(_video_entry(name, entry) for name, entry in videos.items()):
        return empty
    return {"mirrors": mirrors, "videos": videos}


def _matches(path, metadata):
    try:
        if path.is_symlink() or not path.is_file() or path.stat().st_size != metadata["size"]:
            return False
        with path.open("rb") as stream:
            return hashlib.file_digest(stream, "sha256").hexdigest() == metadata["sha256"]
    except OSError:
        return False


def fetch_video(manifest: dict, filename: str, destination: Path) -> bool:
    """Try the ordered HTTPS mirrors and atomically install a verified video."""
    if not isinstance(manifest, dict):
        return False
    videos = manifest.get("videos", {})
    mirrors = manifest.get("mirrors", [])
    if not isinstance(filename, str) or not isinstance(videos, dict) or not isinstance(mirrors, list):
        return False
    metadata = videos.get(filename)
    if not _video_entry(filename, metadata):
        return False
    if _matches(destination, metadata):
        return True

    bases = [url for url in mirrors if _mirror_base(url)]
    if not bases:
        return False
    try:
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(prefix=".furros-video-", suffix=".part",
                                         dir=destination.parent, delete=False) as stream:
            temporary = Path(stream.name)
    except OSError:
        return False

    deadline = time.monotonic() + TOTAL_TIMEOUT
    try:
        for index, base in enumerate(bases):
            remaining = deadline - time.monotonic()
            timeout = min(MIRROR_TIMEOUT, remaining / (len(bases) - index))
            if timeout < 0.01:
                break
            url = base.rstrip("/") + "/" + filename
            try:
                subprocess.run(
                    ["curl", "--disable", "--fail", "--silent", "--globoff", "--location",
                     "--max-redirs", "5", "--disallow-username-in-url", "--proto", "=https",
                     "--proto-redir", "=https", "--connect-timeout", "8",
                     "--max-time", f"{timeout:.2f}", "--max-filesize", str(metadata["size"]),
                     "--output", str(temporary), "--", url],
                    check=True, timeout=timeout + 2, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                )
            except (OSError, subprocess.SubprocessError):
                continue
            if _matches(temporary, metadata):
                temporary.chmod(0o644)
                temporary.replace(destination)
                return True
        return False
    except OSError:
        return False
    finally:
        temporary.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("filename")
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    raise SystemExit(0 if fetch_video(load_video_manifest(args.manifest), args.filename, args.destination) else 1)
