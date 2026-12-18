"""Resolve the pinned R4b and preview ISO assets from GitHub Releases."""
import json
import re
import urllib.error

import furros_dl_core as core

R4_VERSION = "1.0-beta.4.3.2.1"
PREVIEW_VERSION = "1.0-beta.4.5"
PREVIEW_TAG = "v" + PREVIEW_VERSION
R4_SHA256 = "e317c3ecc1117bbcdd4782b70897b13bded7d6b46936ce5e3659ed2c877751bc"


R4_LITE_SHA256 = "7ed94e02d4dedc3606e3ae39fe07ef763f790ec19bd9d2f835081ff107455fac"


def preview_tag(version):
    if version == PREVIEW_VERSION:
        return PREVIEW_TAG
    return "v" + version + ("-r4" if version == R4_VERSION else "")


PINNED_VERSION = None
BRANCH = "main"
VERSION_URL = f"https://raw.githubusercontent.com/{core.REPO}/{BRANCH}/VERSION"
VERSION_PATTERN = re.compile(r"1\.0-beta\.4\.(?:3\.2\.[1-9][0-9]{0,5}|5)")


def unavailable():
    return core.DLError("Выбранный выпуск FurrOS пока недоступен. Повторите позже.",
                        "The selected FurrOS release is unavailable. Please try again later.")


def select_release(version, release):
    if (not VERSION_PATTERN.fullmatch(version) or not isinstance(release, dict)
            or release.get("tag_name") != preview_tag(version) or release.get("draft") is not False
            or type(release.get("prerelease")) is not bool
            or (version != R4_VERSION and release["prerelease"] is not True)
            or not isinstance(release.get("assets"), list)):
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
    if version == PREVIEW_VERSION:
        # RC tags have their own mirror directory but retain canonical ISO names.
        build.ubuntu = core.ubuntu_image(release, image_version=version)
    if version == PREVIEW_VERSION and build.ubuntu is None:
        raise unavailable()
    if version == PREVIEW_VERSION:
        import furros_dl_live as live
        if live.PINS:
            for image in (build, build.select_variant(True), build.ubuntu):
                if image.size not in live.PINS or live.PINS[image.size][1] != image.base:
                    raise unavailable()
                image._sha = live.pinned(image.size)
                build._iso_hashes[image.iso_name] = image._sha
    build.whole_mirrors = True
    if getattr(build, "ubuntu", None) is not None:
        build.ubuntu.whole_mirrors = build.whole_mirrors
    return build


def find_preview(version=None):
    stage = "main/VERSION"
    try:
        version = version or PINNED_VERSION
        if version is None:
            with core._request(VERSION_URL, timeout=15) as response:
                version = response.read(128).decode("ascii").strip()
        if not VERSION_PATTERN.fullmatch(version):
            raise unavailable()
        stage = "GitHub Releases"
        url = f"https://api.github.com/repos/{core.REPO}/releases/tags/{preview_tag(version)}"
        with core._request(url, accept="application/vnd.github+json", timeout=30) as response:
            release = json.load(response)
        return select_release(version, release)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            raise unavailable() from error
        raise core.DLError(f"Не удалось получить данные о выпуске (HTTP {error.code})",
                           f"Release lookup failed (HTTP {error.code})") from error
    except (ValueError, OSError) as error:
        raise core.DLError(f"Не удалось получить данные из {stage} ({type(error).__name__})",
                           f"Could not read {stage} ({type(error).__name__})") from error
