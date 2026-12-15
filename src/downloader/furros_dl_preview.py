"""Resolve only the experimental installer channel. Never use public fallback mirrors."""
import json
import re
import urllib.error

import furros_dl_core as core

R4_VERSION = "1.0-beta.4.3.2.1"
R4_SHA256 = "1e3bd77fd345457c8b7f79c2e9749955d729c17520a91221602dc15eca7c6f06"


R4_LITE_SHA256 = "cde9e6b6b46e1d10cde4114e6cd2432981940ffa8183ffa82269df5920a1d42e"


def preview_tag(version):
    return "v" + version + ("-r4" if version == R4_VERSION else "")


BRANCH = "main"
VERSION_URL = f"https://raw.githubusercontent.com/{core.REPO}/{BRANCH}/VERSION"
VERSION_PATTERN = re.compile(r"1\.0-beta\.4\.3\.2\.[1-9][0-9]{0,5}")


def unavailable():
    return core.DLError("Тестовая сборка FurrOS ещё не готова. Повторите позже.",
                        "The FurrOS preview is not ready yet. Please try again later.")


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
        if version == R4_VERSION:
            # R4 and R4a share the release tag. Never mix their chunks.
            match = re.fullmatch(
                rf"(furros(?:-offline)?)-{re.escape(version)}-r4a-x86_64[.]iso([.]sha256|[.]r4a[.]part[1-9][0-9]*)",
                entry["name"],
            )
            if not match:
                continue
            name = f"{match[1]}-{version}-x86_64.iso" + match[2].replace(".r4a.part", ".part")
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
            expected_size, parts = (4872273920, 7) if offline else (2338062336, 4)
            if variant.size != expected_size or len(variant.pieces) != parts:
                raise unavailable()
        if variant.iso_name != iso or iso+".sha256" not in assets:
            raise unavailable()
        if iso in assets and any(k.startswith(iso+".part") for k in assets):
            raise unavailable()
        for file in [*variant.pieces, iso+".sha256"]:
            if not isinstance(assets[file].get("browser_download_url"), str):
                raise unavailable()
    return build


def find_preview():
    stage = "main/VERSION"
    try:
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
        raise core.DLError(f"Ошибка загрузки бета-версии (HTTP {error.code})",
                           f"Preview lookup failed (HTTP {error.code})") from error
    except (ValueError, OSError) as error:
        raise core.DLError(f"Не удалось получить данные из {stage} ({type(error).__name__})",
                           f"Could not read {stage} ({type(error).__name__})") from error
