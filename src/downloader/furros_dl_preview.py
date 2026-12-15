"""Resolve only the experimental installer channel. Never use public fallback mirrors."""
import json
import re
import urllib.error

import furros_dl_core as core

R4_VERSION = "1.0-beta.4.3.2.1"
R4_SHA256 = "f368d28c5e1f60fe0b70f5ef9cddc8400318be874c2905f7fa0e63fa4fbfda2f"


def preview_tag(version):
    return "v" + version + ("-r4" if version == R4_VERSION else "")


BRANCH = "rust-installer"
VERSION_URL = f"https://raw.githubusercontent.com/{core.REPO}/{BRANCH}/VERSION"
VERSION_PATTERN = re.compile(r"1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}")


def unavailable():
    return core.DLError("Тестовая сборка rust-installer ещё не готова. Повторите позже.",
                        "The rust-installer preview is not ready yet. Please try again later.")


def select_release(version, release):
    if (not VERSION_PATTERN.fullmatch(version) or not isinstance(release, dict)
            or release.get("tag_name") != preview_tag(version) or release.get("draft") is not False
            or release.get("prerelease") is not True or not isinstance(release.get("assets"), list)):
        raise unavailable()
    assets = {}
    for entry in release["assets"]:
        if not isinstance(entry, dict) or not isinstance(entry.get("name"), str):
            raise unavailable()
        # A separate suffix keeps these images out of older public downloaders.
        name = entry["name"].replace(".iso.preview", ".iso", 1)
        if name == entry["name"] and not name.endswith(".iso.sha256"):
            continue
        if entry.get("state") != "uploaded" or name in assets:
            raise unavailable()
        assets[name] = dict(entry, name=name)
    offline_only = version == R4_VERSION
    build = core.Build(dict(release, assets=list(assets.values())), None,
                       offline=offline_only, project_mirrors=False)
    if offline_only:
        if build.size != 4872273920 or len(build.pieces) != 7:
            raise unavailable()
        build._sha = R4_SHA256
        build.offline_only = True
    variants = [(True, "furros-offline")]
    if not offline_only:
        variants.append((False, "furros"))
    for offline, prefix in variants:
        iso = f"{prefix}-{version}-x86_64.iso"
        variant = build.select_variant(offline)
        if variant.iso_name != iso or iso+".sha256" not in assets:
            raise unavailable()
        if iso in assets and any(k.startswith(iso+".part") for k in assets):
            raise unavailable()
        for file in [*variant.pieces, iso+".sha256"]:
            if not isinstance(assets[file].get("browser_download_url"), str):
                raise unavailable()
    return build


def find_preview():
    try:
        with core._request(VERSION_URL, timeout=15) as response:
            version = response.read(128).decode("ascii").strip()
        if not VERSION_PATTERN.fullmatch(version):
            raise unavailable()
        url = f"https://api.github.com/repos/{core.REPO}/releases/tags/{preview_tag(version)}"
        with core._request(url, accept="application/vnd.github+json", timeout=30) as response:
            release = json.load(response)
        return select_release(version, release)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            raise unavailable() from error
        raise core.DLError(f"Ошибка загрузки бета-версии (HTTP {error.code})",
                           f"Preview lookup failed (HTTP {error.code})") from error
    except (ValueError, OSError) as error:
        raise core.DLError("Не удалось проверить версию rust-installer",
                           "Could not check the rust-installer version") from error
