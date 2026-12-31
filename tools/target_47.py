"""One source of truth for the Arch 4.7 build and its isolated RC channel."""
import hashlib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
STABLE = "1.0-beta.4.7"
RC2 = STABLE + "-rc2"
SUPPORTED = {STABLE, RC2}


def label(version):
    if version not in SUPPORTED:
        raise ValueError(f"Unknown Arch 4.7 target: {version}")
    return version.removeprefix("1.0-beta.")


VERSION = (HERE.parent / "VERSION").read_text(encoding="ascii").strip()
LABEL = label(VERSION)
PRERELEASE = VERSION != STABLE


def archived_inputs():
    """Only reuse the published 4.7 pins to check history or source third-party packages."""
    raw = (HERE / f"arch-inputs-{STABLE}.json").read_bytes().replace(b"\r\n", b"\n")
    if hashlib.sha256(raw).hexdigest() != "cbab2b86b788d263a7436bdf2a3c9a77d4bae853c9ae2eb0bed0353b48f9c418":
        raise ValueError("The archived 4.7 package inventory changed")
    return json.loads(raw)
