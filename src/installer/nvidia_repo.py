"""Resolve the signed FurrOS NVIDIA 580xx package set for a network installation."""

import base64
import hashlib
import re
import subprocess
import tempfile
import time
from pathlib import Path

from repo_urls import read_mirrorlist


DRIVER_PACKAGES = frozenset({"nvidia-580xx-dkms", "nvidia-580xx-utils"})
LIB32_PACKAGE = "lib32-nvidia-580xx-utils"
VERSION = r"580\.[0-9]+(?:\.[0-9]+)?-[1-9][0-9]*(?:\.[0-9]+)?"
MAX_INDEX_BYTES = 2 * 1024**2
MAX_SIGNATURE_BYTES = 16 * 1024
MAX_PACKAGE_BYTES = 512 * 1024**2
DOWNLOAD_SECONDS = 420
MAX_MIRRORS = 4


class NvidiaRepoError(ValueError):
    """No complete, trusted driver set was available."""


def _read_fields(data):
    fields = {}
    for section in data.strip().split("\n\n"):
        key, separator, value = section.partition("\n")
        if not separator or key in fields:
            raise NvidiaRepoError("Invalid NVIDIA repository metadata")
        fields[key] = value
    return fields


def _read_index(index, names):
    # repo-add emits one block of fields per package; %FILENAME% starts each block.
    output = subprocess.check_output(
        ["bsdtar", "-xOf", str(index), "--include", "*/desc"],
        text=True, encoding="utf-8", stderr=subprocess.DEVNULL, timeout=15,
    )
    index_entries = {}
    for block in re.split(r"(?m)(?=^%FILENAME%\n)", output):
        if not block.strip():
            continue
        fields = _read_fields(block)
        name = fields.get("%NAME%")
        if name not in names:
            continue
        version = fields.get("%VERSION%", "")
        filename = fields.get("%FILENAME%")
        digest = fields.get("%SHA256SUM%", "")
        size = int(fields.get("%CSIZE%", "0"))
        signature = base64.b64decode(fields.get("%PGPSIG%", ""), validate=True)
        if (name in index_entries or not re.fullmatch(VERSION, version)
                or filename != f"{name}-{version}-x86_64.pkg.tar.zst"
                or fields.get("%ARCH%") != "x86_64"
                or not re.fullmatch("[a-f0-9]{64}", digest)
                or not 0 < size <= MAX_PACKAGE_BYTES
                or not 0 < len(signature) <= MAX_SIGNATURE_BYTES):
            raise NvidiaRepoError("Invalid NVIDIA archive metadata")
        index_entries[name] = (version, filename, digest, size, signature)
    if index_entries.keys() != names:
        raise NvidiaRepoError("NVIDIA 580xx packages are missing from the signed index")
    if len({record[0] for record in index_entries.values()}) != 1:
        raise NvidiaRepoError("The signed NVIDIA archives have different versions")
    return index_entries


class _Verifier:
    def __init__(self, embedded, revoked, gpg_home):
        self.fingerprint = (embedded / "furros.fingerprint").read_text(
            encoding="ascii",
        ).strip().upper()
        self.revoked = {line.strip().upper() for line in revoked.read_text(encoding="ascii").splitlines()}
        if not re.fullmatch("[0-9A-F]{40}", self.fingerprint) or self.fingerprint in self.revoked:
            raise NvidiaRepoError("Invalid FurrOS repository signing key")
        self.command = [
            "gpg", "--no-options", "--homedir", str(gpg_home), "--batch",
            "--no-autostart", "--no-auto-key-retrieve",
        ]
        certificate = str(embedded / "furros.gpg")
        records = self._run("--with-colons", "--show-keys", "--", certificate)
        primary = []
        public = False
        for record in records.splitlines():
            fields = record.split(":")
            if fields[0] in {"pub", "sub"}:
                public = fields[0] == "pub"
            elif fields[0] == "fpr" and public:
                primary.append(fields[9])
                public = False
        if primary != [self.fingerprint]:
            raise NvidiaRepoError("The FurrOS repository certificate does not match the pinned key")
        self._run("--import", "--", certificate)

    def _run(self, *args):
        return subprocess.check_output(
            [*self.command, *args], text=True, encoding="utf-8",
            stderr=subprocess.DEVNULL, timeout=20,
        )

    def verify(self, artifact, signature):
        status = self._run("--assert-signer", self.fingerprint, "--status-fd", "1",
                           "--verify", str(signature), str(artifact))
        valid = [line.split() for line in status.splitlines() if line.startswith("[GNUPG:] VALIDSIG ")]
        if (not valid or any(len(fields) < 4 or fields[-1] != self.fingerprint or fields[2] in self.revoked
                             for fields in valid)
                or re.search(r"(?m)^\[GNUPG:\] (?:EXPSIG|EXPKEYSIG|REVKEYSIG) ", status)):
            raise NvidiaRepoError("Invalid, expired or revoked NVIDIA repository signature")


def _download(url, path, max_bytes, deadline, limit_seconds):
    timeout = min(limit_seconds, deadline - time.monotonic())
    if timeout < 1:
        raise NvidiaRepoError("NVIDIA mirror download timed out")
    subprocess.run(
        ["curl", "--disable", "--fail", "--silent", "--globoff", "--location",
         "--max-redirs", "5", "--disallow-username-in-url", "--proto", "=https",
         "--proto-redir", "=https", "--connect-timeout", "5",
         "--max-time", f"{timeout:.2f}", "--speed-limit", "32768", "--speed-time", "12",
         "--max-filesize", str(max_bytes), "--output", str(path), "--", url],
        check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=timeout + 2,
    )


def _check_package_identity(archive, name, version):
    pkginfo = subprocess.check_output(
        ["bsdtar", "-xOf", str(archive), ".PKGINFO"],
        text=True, encoding="utf-8", stderr=subprocess.DEVNULL, timeout=15,
    )
    for field, expected in (("pkgname", name), ("pkgver", version), ("arch", "x86_64")):
        if re.findall(rf"(?m)^{field} = (.+)$", pkginfo) != [expected]:
            raise NvidiaRepoError("An NVIDIA archive did not match its signed package metadata")


def _embedded_set(embedded, names, verifier):
    versions = set()
    for name in sorted(names):
        archives = list(embedded.glob(f"{name}-[0-9]*.pkg.tar.zst"))
        if len(archives) != 1:
            raise NvidiaRepoError("The ISO does not contain a complete NVIDIA package set")
        archive = archives[0]
        signature = archive.with_name(archive.name + ".sig")
        match = re.fullmatch(rf"{name}-({VERSION})-x86_64\.pkg\.tar\.zst", archive.name)
        if not match or not archive.is_file() or not signature.is_file():
            raise NvidiaRepoError("The ISO NVIDIA archive name or signature is missing or invalid")
        verifier.verify(archive, signature)
        _check_package_identity(archive, name, match[1])
        versions.add(match[1])
    if len(versions) != 1:
        raise NvidiaRepoError("The ISO NVIDIA archives have different versions")
    return embedded


def _download_set(mirrors, scratch, staging, names, verifier):
    deadline = time.monotonic() + DOWNLOAD_SECONDS
    reason = "No NVIDIA mirror replied"
    index = scratch / "furros.db"
    signature = scratch / "furros.db.sig"
    for mirror in mirrors[:MAX_MIRRORS]:
        try:
            _download(f"{mirror}/furros.db", index, MAX_INDEX_BYTES, deadline, 10)
            _download(f"{mirror}/furros.db.sig", signature, MAX_SIGNATURE_BYTES, deadline, 10)
            verifier.verify(index, signature)
            entries = _read_index(index, names)
            for name, (version, filename, digest, size, detached_signature) in entries.items():
                archive = staging / filename
                _download(f"{mirror}/{filename}", archive, size, deadline, DOWNLOAD_SECONDS)
                with archive.open("rb") as stream:
                    if archive.stat().st_size != size or hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                        raise NvidiaRepoError("An NVIDIA archive did not match the signed index SHA-256")
                archive_signature = staging / (filename + ".sig")
                archive_signature.write_bytes(detached_signature)
                verifier.verify(archive, archive_signature)
                _check_package_identity(archive, name, version)
            return staging
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            reason = str(error) if isinstance(error, NvidiaRepoError) else "NVIDIA mirror unavailable or signature invalid"
            for unused in staging.iterdir():
                unused.unlink()
    raise NvidiaRepoError(reason)


def driver_repository(embedded: Path, mirrorlist: Path, revoked: Path, names, staging: Path):
    """Prefer the signed ISO packages. Fetch a coherent set into an empty private directory."""
    names = set(names)
    if names not in (DRIVER_PACKAGES, DRIVER_PACKAGES | {LIB32_PACKAGE}):
        raise NvidiaRepoError("Unexpected NVIDIA package selection")
    try:
        if any(staging.iterdir()):
            raise NvidiaRepoError("NVIDIA staging directory is not empty")
        with tempfile.TemporaryDirectory(prefix="furros-nvidia-verify-") as directory:
            scratch = Path(directory)
            verifier = _Verifier(embedded, revoked, scratch)
            try:
                return _embedded_set(embedded, names, verifier)
            except (OSError, ValueError, subprocess.SubprocessError):
                return _download_set(read_mirrorlist(mirrorlist), scratch, staging, names, verifier)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        if isinstance(error, NvidiaRepoError):
            raise
        raise NvidiaRepoError("Unable to verify or download NVIDIA 580xx packages") from error
