"""Opt-in updates for the signed, portable Windows Downloader."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import tempfile
from dataclasses import dataclass
from urllib.parse import urlsplit
from urllib.request import build_opener, HTTPSHandler, Request

import furros_dl_core as core


RELEASES = f"https://api.github.com/repos/{core.REPO}/releases"
DOWNLOADS = f"https://github.com/{core.REPO}/releases/download"
MAX_EXE_SIZE = 512 * 1024 * 1024
MAX_RELEASE_PAGE = 4 * 1024 * 1024
COMBINED_PUBLISHER_SHA256 = ""  # Embedded by the combined production build.
VERSION = r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}"


class UpdateError(Exception):
    pass


@dataclass(frozen=True)
class Update:
    version: str
    name: str
    url: str
    size: int
    digest: str
    combined: bool = False


def release_namespace(combined):
    return "downloader-combined" if combined else "downloader"


def asset_name(version, combined):
    prefix = "FurrOS-Downloader-4.3.2.1-4.6" if combined else "FurrOS-Downloader"
    return f"{prefix}-{version}.exe"


def version_number(version):
    if not isinstance(version, str) or not re.fullmatch(VERSION, version):
        raise UpdateError("Invalid downloader version")
    numbers = tuple(map(int, version.split(".")))
    if max(numbers) > 65535:
        raise UpdateError("Invalid downloader version")
    return numbers


class UpdateRedirect(core.HTTPSRedirect):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        allowed = {"github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"}
        if urlsplit(req.full_url).netloc not in allowed or urlsplit(newurl).netloc not in allowed:
            raise UpdateError("Unexpected update redirect")
        return super().redirect_request(req, fp, code, msg, headers, newurl)


OPENER = build_opener(UpdateRedirect(), HTTPSHandler(context=core.SSL_CTX))


def request(url, accept):
    return OPENER.open(Request(url, headers={"User-Agent": core.UA, "Accept": accept}), timeout=20)


def validate_update(update, installed, combined=False):
    number = version_number(update.version)
    name = asset_name(update.version, combined)
    namespace = release_namespace(combined)
    urls = {f"{DOWNLOADS}/{namespace}{separator}v{update.version}/{name}" for separator in ("/", "%2F")}
    if (update.combined != combined or number <= version_number(installed) or update.name != name or update.url not in urls
            or type(update.size) is not int or not 0 < update.size <= MAX_EXE_SIZE
            or not isinstance(update.digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", update.digest)):
        raise UpdateError("Invalid downloader asset")


def select_update(releases, installed, combined=False):
    prefix = release_namespace(combined) + "/v"
    current = version_number(installed)
    updates = {}
    for release in releases:
        if release.get("draft") is not False or release.get("prerelease") is not False:
            continue
        tag = release.get("tag_name")
        if not isinstance(tag, str) or not re.fullmatch(prefix + VERSION, tag):
            continue
        version = tag.removeprefix(prefix)
        number = version_number(version)
        if number <= current:
            continue
        name = asset_name(version, combined)
        assets = [asset for asset in release.get("assets", []) if asset.get("name") == name]
        if not assets:
            continue
        if len(assets) != 1 or number in updates:
            raise UpdateError("Ambiguous downloader release")
        asset, = assets
        if asset.get("state") != "uploaded":
            raise UpdateError("Invalid downloader asset")
        update = Update(version, name, asset.get("browser_download_url"), asset.get("size"), asset.get("digest"), combined)
        validate_update(update, installed, combined)
        updates[number] = update
    return updates[max(updates)] if updates else None


# A catalog signature cannot establish the executable publisher. Inspect the
# version resource only after Windows validates the embedded signature.
INSPECT = r"""
$ErrorActionPreference = 'Stop'
$env:PSModulePath = Join-Path $PSHOME 'Modules'
$path = $env:FURROS_UPDATE_IMAGE
$sig = Microsoft.PowerShell.Security\Get-AuthenticodeSignature -LiteralPath $path
if ($sig.Status -ne 'Valid' -or $sig.SignatureType -ne 'Authenticode' -or !$sig.SignerCertificate) {
    throw 'Windows rejected the embedded Authenticode signature'
}
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($path)
@{
    subject = $sig.SignerCertificate.Subject
    certificate = [Convert]::ToBase64String($sig.SignerCertificate.RawData)
    name = $info.OriginalFilename
    product = $info.ProductName
    version = $info.ProductVersion
    fileVersion = $info.FileVersion
    fileParts = @($info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart, $info.FilePrivatePart)
    productParts = @($info.ProductMajorPart, $info.ProductMinorPart, $info.ProductBuildPart, $info.ProductPrivatePart)
} | Microsoft.PowerShell.Utility\ConvertTo-Json -Compress
"""


def inspect_signed(path, combined=False):
    if os.name != "nt":
        raise UpdateError("Windows Authenticode is required")
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    try:
        result = subprocess.run(
            [str(shell), "-NoProfile", "-NonInteractive", "-EncodedCommand",
             base64.b64encode(INSPECT.encode("utf-16le")).decode("ascii")],
            env={**os.environ, "FURROS_UPDATE_IMAGE": str(path)}, capture_output=True,
            check=True, timeout=30, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        info = json.loads(result.stdout)
        certificate = base64.b64decode(info["certificate"], validate=True)
        version = info["version"]
        number = version_number(version)
        publisher = hashlib.sha256(certificate).hexdigest()
        if combined:
            subject = info["subject"]
            if (publisher != COMBINED_PUBLISHER_SHA256 or not isinstance(subject, str)
                    or "test certificate" in subject.casefold()):
                raise UpdateError("The combined downloader requires the pinned release publisher")
            parts = [*number, 0]
            if info["fileParts"] != parts or info["productParts"] != parts:
                raise UpdateError("Unexpected fixed version for the combined downloader")
        if (not certificate or info["product"] != "FurrOS" or info["fileVersion"] != version
                or info["name"] != asset_name(version, combined)):
            raise UpdateError("Unexpected signed downloader metadata")
        return version, publisher
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        raise UpdateError("Windows could not verify the downloader signature") from exc


def check(installed, *, combined=False):
    version, _ = inspect_signed(installed, combined)
    releases = []
    for page in range(1, 21):
        with request(f"{RELEASES}?per_page=100&page={page}", "application/vnd.github+json") as response:
            data = response.read(MAX_RELEASE_PAGE + 1)
        if len(data) > MAX_RELEASE_PAGE:
            raise UpdateError("The release index is too large")
        entries = json.loads(data)
        if not isinstance(entries, list):
            raise UpdateError("Invalid release index")
        releases.extend(entries)
        if len(entries) < 100:
            return select_update(releases, version, combined)
    raise UpdateError("Could not enumerate all downloader releases")


def download(update, path):
    with request(update.url, "application/octet-stream") as response, path.open("xb") as output:
        remaining = update.size
        while remaining:
            chunk = response.read(min(remaining, 1024 * 1024))
            if not chunk:
                raise UpdateError("Incomplete downloader download")
            output.write(chunk)
            remaining -= len(chunk)
        if response.read(1):
            raise UpdateError("Unexpected downloader download size")
        output.flush()
        os.fsync(output.fileno())


def verify_update(path, update, expected):
    with path.open("rb") as image:
        if os.fstat(image.fileno()).st_size != update.size:
            raise UpdateError("Unexpected downloader download size")
        digest = hashlib.file_digest(image, "sha256").hexdigest()
    if "sha256:" + digest != update.digest:
        raise UpdateError("The downloader checksum differs from the release index")
    if inspect_signed(path, update.combined) != expected:
        raise UpdateError("The update publisher or signed version is incorrect")


def launch_verified(path, update, expected):
    # Hold a Windows read handle that denies writers and renames while checking
    # the final path and starting it.
    import ctypes
    from ctypes import wintypes

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create_file = kernel.CreateFileW
    create_file.argtypes = (wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                           wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE)
    create_file.restype = wintypes.HANDLE
    close_handle = kernel.CloseHandle
    close_handle.argtypes = (wintypes.HANDLE,)
    handle = create_file(str(path), 0x80000000, 1, None, 3, 0x200000, None)
    if handle == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if path.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise UpdateError("The downloader destination is a reparse point")
        verify_update(path, update, expected)
        subprocess.Popen([str(path)], cwd=str(path.parent))
    finally:
        close_handle(handle)


def install(installed, update, *, combined=False):
    if os.name != "nt":
        raise UpdateError("Downloader updates require Windows")
    installed = installed.resolve(strict=True)
    version, publisher = inspect_signed(installed, combined)
    validate_update(update, version, combined)
    expected = update.version, publisher
    target = installed.parent / update.name
    if not target.exists():
        with tempfile.TemporaryDirectory(prefix=".furros-update-", dir=target.parent) as stage:
            candidate = Path(stage) / update.name
            download(update, candidate)
            verify_update(candidate, update, expected)
            # Windows rename is atomic and refuses to replace an existing file.
            try:
                candidate.rename(target)
            except FileExistsError:
                pass  # Another attempt won the race. Verify its result too.
    launch_verified(target, update, expected)
    return target
