#!/usr/bin/env python3
"""Check a signed Arch 4.7 asset set and optionally prepare its offline draft seal."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile

from arch_build_inputs import unpack
import arch_release as arch
import candidate_47 as candidate
import downloader_bundle as bundle
import publish_preview as preview
import release_downloads as downloads
import stage_preview
from verify_preview_stage import check_program, inventory

MANIFEST = candidate.MANIFEST


def read_object(path):
    def unique(pairs):
        obj = dict(pairs)
        if len(pairs) != len(obj):
            raise ValueError(f"Duplicate field in {path.name}")
        return obj

    if path.is_symlink() or not path.is_file() or path.stat().st_size > 4 * 1024**2:
        raise ValueError(f"Invalid metadata: {path.name}")
    result = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if not isinstance(result, dict):
        raise ValueError(f"Expected an object in {path.name}")
    return result


def verify_archive(path, row):
    if path.stat().st_size != row["size"]:
        raise ValueError(f"Wrong size: {path.name}")
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        unpack(path, root, row["files"])
        arch.feeds.verify_arch(root, target=arch.TARGET)


def assets_expected(inputs, images, programs):
    # Already installed clients also discover prereleases via loose package indexes.
    # RC snapshots remain available to the builder inside the two verified archives.
    required = {} if candidate.PRERELEASE else dict(inputs["offline"]["files"])
    for edition in arch.EDITIONS:
        required[arch.archive_name(edition)] = inputs[edition]["sha256"]
    for name in candidate.IMAGES:
        for i, sha in enumerate(images[name]["parts"], 1):
            required[f"{name}.part{i}"] = sha
        required[name + ".sha256"] = required[name + ".sig"] = None
    for name in programs:
        required[name] = required[name + ".sha256"] = required[name + ".sig"] = None
    return required


def verify_media(root, images, keyring):
    for image in candidate.IMAGES:
        data = images[image]
        pieces = downloads.parts(root, image, preview=False)
        for index, part in enumerate(pieces):
            size = min(bundle.PART, data["length"] - index * bundle.PART)
            if part.stat().st_size != size:
                raise ValueError(f"Incorrect part size: {part.name}")
        if (root / (image + ".sha256")).stat().st_size > 512 or (root / (image + ".sig")).stat().st_size > 1024**2:
            raise ValueError(f"Oversize image metadata: {image}")
        downloads.verify(root, image, keyring, preview=False)
        checksum = (root / (image + ".sha256")).read_text(encoding="ascii").split()[0]
        if (data["sha256"] != checksum
                or data["samples"] != stage_preview.range_samples(pieces, data["length"], bundle.PART)):
            raise ValueError(f"Image and downloader data disagree: {image}")


def verify(root, inputs_path, exe_sha256, *, sealed=False):
    if (root.is_symlink() or not root.is_dir()
            or not bundle.DIGEST.fullmatch(exe_sha256)):
        raise ValueError("Expected an asset directory and the SHA-256 of the Authenticode-verified EXE")
    inputs = arch.validate(read_object(inputs_path))
    images = bundle.manifest(candidate.VERSION)
    bundle.entry(images, True, "", candidate.VERSION)
    plan = candidate.plan()
    programs = {plan["downloader_name"]: 128 * 1024**2}
    if plan["migration"]:
        programs[plan["migration"]] = 16 * 1024**2
    expected = assets_expected(inputs, images, programs)
    expected[plan["downloader_name"]] = exe_sha256
    initial = inventory(root)
    seals = {MANIFEST, MANIFEST + ".sig"} if sealed else set()
    if set(initial) != set(expected) | seals:
        raise ValueError("Incomplete or unexpected release files, including stale seals")
    if sealed and (initial[MANIFEST][0] > 4 * 1024**2 or initial[MANIFEST + ".sig"][0] > 8192):
        raise ValueError("Oversize seal or signature")
    digests = {}
    for name, required in sorted(expected.items()):
        digest = arch.feeds.digest(root / name)
        if required is not None and digest != required:
            raise ValueError(f"Asset checksum differs from the release input: {name}")
        digests[name] = "sha256:" + digest
    for name, limit in programs.items():
        check_program(root, name, limit)
    for edition in arch.EDITIONS:
        verify_archive(root / arch.archive_name(edition), inputs[edition])
    with tempfile.TemporaryDirectory() as folder:
        keyring = Path(folder) / "iso.gpg"
        keyring.write_bytes(candidate.check_keys()["iso"])
        verify_media(root, images, keyring.resolve())
    if inventory(root) != initial:
        raise ValueError("Asset set changed during verification")
    return digests, initial


def seal(root, draft, commit, files, initial, *, sealed=False):
    """Match a GitHub release export to the verified files before signing the seal."""
    release_id = draft.get("id")
    if (not re.fullmatch(r"[a-f0-9]{40}", commit) or draft.get("target_commitish") != commit
            or type(release_id) is not int or release_id < 1
            or draft.get("url") != f"https://api.github.com/repos/{preview.REPO}/releases/{release_id}"
            or draft.get("tag_name") != arch.TAG or draft.get("draft") is not True
            or draft.get("prerelease") is not candidate.PRERELEASE or not isinstance(draft.get("assets"), list)
            or not all(isinstance(draft.get(k), str) and draft[k].strip() for k in ("name", "body"))):
        raise ValueError("Expected a complete draft for the selected channel and tested commit")
    fields = dict(repository=preview.REPO, commit=commit, tag=arch.TAG, release_id=release_id,
                  title=draft["name"], notes=draft["body"], files=files)
    payload = (json.dumps(fields, sort_keys=True, ensure_ascii=False, indent=2) + "\n").encode()
    expected = dict(files)
    if sealed:
        if (root / MANIFEST).read_bytes() != payload:
            raise ValueError("Draft or files differ from the signed manifest")
        preview.verify(payload, (root / (MANIFEST + ".sig")).read_bytes())
        for name in (MANIFEST, MANIFEST + ".sig"):
            expected[name] = "sha256:" + arch.feeds.digest(root / name)
    for item in draft["assets"]:
        if not isinstance(item, dict) or not isinstance(item.get("name"), str):
            raise ValueError("Invalid asset metadata")
        name = item["name"]
        if (name not in expected or item.get("state") != "uploaded" or type(item.get("size")) is not int
                or item["size"] != initial[name][0] or item.get("digest") != expected.pop(name)):
            raise ValueError("Incomplete, changed, duplicate or unexpected asset in draft")
    if expected or inventory(root) != initial:
        raise ValueError("Missing or changed assets")
    return payload


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("assets", type=Path)
    parser.add_argument("--arch-inputs", required=True, type=Path, help="Approved arch-inputs release inventory")
    parser.add_argument("--exe-sha256", required=True, help="Hash recorded after verifying Authenticode on Windows")
    parser.add_argument("--draft", type=Path, help="GitHub release API export including all uploaded assets")
    parser.add_argument("--commit", help="Full tested commit SHA for the draft, not a branch name")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--write-seal", type=Path, help="New unsigned FurrOS-release.json outside the checkout")
    mode.add_argument("--check-seal", action="store_true", help="Also verify the signed manifest in assets")
    args = parser.parse_args()
    if bool(args.draft) != bool(args.commit) or ((args.write_seal or args.check_seal) and not args.draft):
        parser.error("Use --draft and --commit together for draft and seal checks")
    try:
        out = args.write_seal
        if out and (out.name != MANIFEST or out.is_symlink() or out.exists()
                    or out.resolve().is_relative_to(args.assets.resolve())
                    or out.resolve().is_relative_to(downloads.ROOT.resolve())):
            raise ValueError("Choose a new FurrOS-release.json outside assets and the checkout")
        files, initial = verify(args.assets, args.arch_inputs, args.exe_sha256, sealed=args.check_seal)
        if args.draft:
            payload = seal(args.assets, read_object(args.draft), args.commit, files, initial, sealed=args.check_seal)
            if out:
                with out.open("xb") as handle:
                    handle.write(payload)
                print("Unsigned manifest written for independent review and detached signing.")
            print("Draft inventory matches the local files.")
    except (OSError, ValueError, TypeError, KeyError, tarfile.TarError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Arch 4.7 verification failed: {error}\n")
    print(f"{arch.TAG}: {len(initial)} verified files. No changes were made to GitHub.")


if __name__ == "__main__":
    main()
