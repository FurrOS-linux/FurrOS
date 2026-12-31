"""Resolve pinned ISO assets from the published GitHub release."""
import json
import re
import urllib.error
from concurrent.futures import ThreadPoolExecutor

import furros_dl_core as core

R4_VERSION = "1.0-beta.4.3.2.1"
PREVIEW_VERSION = "1.0-beta.4.6"
DUAL_BASE_VERSIONS = {"1.0-beta.4.5", PREVIEW_VERSION}
PREVIEW_TAG = "v" + PREVIEW_VERSION + "-rc4"
R4_SHA256 = "e317c3ecc1117bbcdd4782b70897b13bded7d6b46936ce5e3659ed2c877751bc"


R4_LITE_SHA256 = "7ed94e02d4dedc3606e3ae39fe07ef763f790ec19bd9d2f835081ff107455fac"


# Digests in upload order. Keep the stable edition usable if the Releases API
# is rate-limited. Never infer a different build from a similar filename.
PART_BYTES = 700 * 1024**2
PREVIEW_PARTS = {}
ARCH_PREVIEW_VERSION = "1.0-beta.4.7"
ARCH_PREVIEW_PARTS = {}
R4_PARTS = {
    f"furros-{R4_VERSION}-x86_64.iso": (2445475840, (
        "ca58788a74b8f6f5c309b8f13a28272cf06a530b6bfbf18ec22025635277978c",
        "b94b0be229d20b8f1b9e80f1f17825db15a2bcade68acd2417f325861eeed872",
        "62450107a7a8c4068b99d4de98f966255adad97114be55d80cf052cc1eb621d6",
        "3327c8a3371e6540d3ab70d2f60dad3e2a55812dafa2f11779d435f83b1ce1b6",
    )),
    f"furros-offline-{R4_VERSION}-x86_64.iso": (4865916928, (
        "1f00ddd6b27dc138af16fa8b0d8e7a3022696c64e346d555d9c6b7e33faaffce",
        "b94b0be229d20b8f1b9e80f1f17825db15a2bcade68acd2417f325861eeed872",
        "81b8e1bf479d156888f5c7c567744fecbf32c9deb40e8328e8eb5242dcc707c2",
        "f225a30b313c60201a07a013246528f3a957a1a64cb8c4bd15064cfe3b5d7490",
        "a6096f81cfc6dfb754b23a29fc00f793753d03b4a0e7d68985a5c08fbe94f9af",
        "4f8bbd258fabf943c945333660e688aeeda2390f85a36107e3ec103d62ad79c7",
        "e4f6ee1d8dcb8aaf94c9681328614d460f6b9e5e6ff456d6ec85c9652b794dad",
    )),
}


def preview_tag(version):
    if version == PREVIEW_VERSION:
        return PREVIEW_TAG
    return "v" + version + ("-r4" if version == R4_VERSION else "")


def is_promoted(version):
    return preview_tag(version) == core.PROMOTED_TAG


def bundled_channels():
    # Keep the selected release fixed when a local manifest is missing or incomplete.
    return {"stable" if is_promoted(ARCH_PREVIEW_VERSION) else "preview": ARCH_PREVIEW_VERSION}


def _has_arch_pair():
    expected = {f"{prefix}-{ARCH_PREVIEW_VERSION}-x86_64.iso" for prefix in ("furros", "furros-offline")}
    return (set(ARCH_PREVIEW_PARTS) == expected
            and all(core.SHA256.fullmatch(core.BUNDLED_HASHES.get(name, "")) for name in expected))


PINNED_VERSION = None
BRANCH = "main"
VERSION_URL = f"https://raw.githubusercontent.com/{core.REPO}/{BRANCH}/VERSION"
VERSION_PATTERN = re.compile(r"1\.0-beta(?:5|\.4\.(?:3\.2\.[1-9][0-9]{0,5}|[567]|7-rc2))")


def _allowed_version(version):
    return bool(VERSION_PATTERN.fullmatch(version)) and (
        version == ARCH_PREVIEW_VERSION or not version.startswith(("1.0-beta.4.7", "1.0-beta5")))


def unavailable():
    return core.DLError("Выбранный выпуск FurrOS пока недоступен. Повторите позже.",
                        "The selected FurrOS release is unavailable. Please try again later.")


def _parts(version):
    if version == R4_VERSION:
        return R4_PARTS
    if version == PREVIEW_VERSION:
        return PREVIEW_PARTS
    if version == ARCH_PREVIEW_VERSION:
        return ARCH_PREVIEW_PARTS
    return {}


def _check_pieces(version, image):
    """Keep the bundled part hashes even when the API omits its digest field."""
    catalog = _parts(version)
    if not catalog:
        return
    size, hashes = catalog.get(image.iso_name, (0, ()))
    if size != image.size or len(image.pieces) != len(hashes):
        raise unavailable()
    for i, (name, digest) in enumerate(zip(image.pieces, hashes)):
        file = image.assets[name]
        expected = "sha256:" + digest
        if (not core.SHA256.fullmatch(digest)
                or file["size"] != min(PART_BYTES, size - i * PART_BYTES)
                or file.get("digest") not in (None, expected)):
            raise unavailable()
        file["digest"] = expected


def select_release(version, release):
    if (not _allowed_version(version) or not isinstance(release, dict)
            or release.get("tag_name") != preview_tag(version) or release.get("draft") is not False
            or not core.matches_channel(release["tag_name"], release.get("prerelease"))
            or not isinstance(release.get("assets"), list)):
        raise unavailable()
    if version == ARCH_PREVIEW_VERSION and not _has_arch_pair():
        raise unavailable()
    assets = {}
    for entry in release["assets"]:
        if not isinstance(entry, dict) or not isinstance(entry.get("name"), str):
            raise unavailable()
        # A separate suffix keeps these images out of older public downloaders.
        if version == R4_VERSION:
            # Earlier R4 builds and R4b share the release tag. Never mix their chunks.
            match = re.fullmatch(
                rf"(furros(?:-offline)?)-{re.escape(version)}-r4b-x86_64[.]iso([.]sha256|[.]r4b[.]part[1-9][0-9]*)",
                entry["name"],
            )
            if not match:
                continue
            name = f"{match[1]}-{version}-x86_64.iso" + match[2].replace(".r4b.part", ".part")
        elif version == ARCH_PREVIEW_VERSION:
            name = entry["name"]
            if not re.fullmatch(rf"furros(?:-offline)?-{re.escape(version)}-x86_64[.]iso[.](?:sha256|part[1-9][0-9]*)", name):
                continue
        else:
            name = entry["name"].replace(".iso.preview", ".iso", 1)
            if name == entry["name"] and not name.endswith(".iso.sha256"):
                continue
        if entry.get("state") != "uploaded" or name in assets:
            raise unavailable()
        assets[name] = dict(entry, name=name)
    pins = {}
    if version == R4_VERSION:
        pins = {f"furros-offline-{version}-x86_64.iso": R4_SHA256,
                f"furros-{version}-x86_64.iso": R4_LITE_SHA256}
    build = core.Build(dict(release, assets=list(assets.values())), None,
                       offline=version == R4_VERSION, project_mirrors=False, iso_hashes=pins)
    for offline, prefix in [(True, "furros-offline"), (False, "furros")]:
        iso = f"{prefix}-{version}-x86_64.iso"
        variant = build.select_variant(offline)
        if pins:
            expected_size, parts = (4865916928, 7) if offline else (2445475840, 4)
            if variant.size != expected_size or len(variant.pieces) != parts:
                raise unavailable()
        if variant.iso_name != iso or iso+".sha256" not in assets:
            raise unavailable()
        if iso in assets and any(k.startswith(iso+".part") for k in assets):
            raise unavailable()
        for file in [*variant.pieces, iso+".sha256"]:
            if not isinstance(assets[file].get("browser_download_url"), str):
                raise unavailable()
        if version == ARCH_PREVIEW_VERSION:
            root = f"https://github.com/{core.REPO}/releases/download/{preview_tag(version)}/"
            if any(assets[k]["browser_download_url"] != root + k for k in [*variant.pieces, iso + ".sha256"]):
                raise unavailable()
        _check_pieces(version, variant)
    if version in DUAL_BASE_VERSIONS:
        # RC tags have their own mirror directory but retain canonical ISO names.
        build.ubuntu = core.ubuntu_image(release, image_version=version)
        if build.ubuntu is None:
            raise unavailable()
        _check_pieces(version, build.ubuntu)
    if version in DUAL_BASE_VERSIONS or version == ARCH_PREVIEW_VERSION:
        import furros_dl_live as live
        if live.PINS:
            for image in (build, build.select_variant(True), build.ubuntu):
                if image is None:
                    continue
                if image.size not in live.PINS or live.PINS[image.size][1] != image.base:
                    raise unavailable()
                image._sha = live.pinned(image.size)
                if core.BUNDLED_HASHES and core.BUNDLED_HASHES.get(image.iso_name) != image._sha:
                    raise unavailable()
                build._iso_hashes[image.iso_name] = image._sha
    build.whole_mirrors = True
    if getattr(build, "ubuntu", None) is not None:
        build.ubuntu.whole_mirrors = build.whole_mirrors
    return build


def _confirmed_index(version):
    """Use only the exact bundled parts and public checksums of this channel."""
    catalog = _parts(version)
    if not catalog or (version != R4_VERSION and not core.BUNDLED_HASHES):
        return None
    tag = preview_tag(version)
    github = f"https://github.com/{core.REPO}/releases/download/{tag}/"
    r4 = version == R4_VERSION
    assets = []
    checksums = []
    for image, (size, hashes) in catalog.items():
        ubuntu = image.startswith("furros-ubuntu-")
        filename = image.replace("-x86_64", "-r4b-x86_64") if r4 else image
        part = "" if version == ARCH_PREVIEW_VERSION else ".ubuntu" if ubuntu else ".r4b" if r4 else ".preview"
        for i, digest in enumerate(hashes):
            name = filename + part + f".part{i + 1}" + (f"-of-{len(hashes)}" if ubuntu else "")
            assets.append(dict(name=name, state="uploaded", browser_download_url=github + name,
                               size=min(PART_BYTES, size - i * PART_BYTES), digest="sha256:" + digest))
        name = filename + (".ubuntu.sha256" if ubuntu else ".sha256")
        assets.append(dict(name=name, state="uploaded", browser_download_url=github + name))
        checksums.append((name, filename, ubuntu))
    build = select_release(version, dict(tag_name=tag, draft=False, prerelease=not (r4 or is_promoted(version)),
                                         assets=assets, bundled_index=True))
    expected = dict(build._iso_hashes)
    expected.update(core.BUNDLED_HASHES)
    if any(not core.SHA256.fullmatch(expected.get(name, "")) for name in catalog):
        return None

    def published(base):
        try:
            for name, (sidecar, filename, ubuntu) in zip(catalog, checksums):
                if base == github:
                    with core._request(base + sidecar, timeout=3) as stream:
                        if stream.read(4096).split()[:1] != [expected[name].encode("ascii")]:
                            return False
                elif not core.mirror_checksum_matches(base + filename, expected[name], ubuntu=ubuntu, timeout=3):
                    return False
            return True
        except core.TRANSFER_ERRORS:
            return False

    # A missing edition on one mirror can mean that publication is still in progress.
    bases = [f"https://{host}/downloads/releases/{tag}/" for host in core.PROJECT_MIRRORS]
    with ThreadPoolExecutor(max_workers=4) as pool:
        if any(pool.map(published, [*bases, github])):
            return build
    return None


def find_preview(version=None):
    stage = "main/VERSION"
    try:
        version = version or PINNED_VERSION
        if version is None:
            with core._request(VERSION_URL, timeout=15) as response:
                version = response.read(128).decode("ascii").strip()
        if not _allowed_version(version):
            raise unavailable()
        stage = "GitHub Releases"
        url = f"https://api.github.com/repos/{core.REPO}/releases/tags/{preview_tag(version)}"
        try:
            with core._request(url, accept="application/vnd.github+json", timeout=8) as response:
                release = json.load(response)
        except core.TRANSFER_ERRORS as error:
            if (isinstance(error, urllib.error.HTTPError)
                    and error.code not in (403, 408, 429) and not 500 <= error.code < 600):
                raise
            build = _confirmed_index(version)
            if build is None:
                raise
            return build
        return select_release(version, release)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            raise unavailable() from error
        raise core.DLError(f"Не удалось получить данные о выпуске (HTTP {error.code})",
                           f"Release lookup failed (HTTP {error.code})") from error
    except (ValueError, *core.TRANSFER_ERRORS) as error:
        raise core.DLError(f"Не удалось получить данные из {stage} ({type(error).__name__})",
                           f"Could not read {stage} ({type(error).__name__})") from error
