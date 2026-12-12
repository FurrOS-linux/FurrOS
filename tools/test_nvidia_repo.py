"""Tests for the installer's signed NVIDIA download and its Nouveau fallback."""

import base64
import hashlib
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
if os.name == "nt":
    from unittest.mock import Mock

    sys.modules.setdefault("fcntl", Mock())
import backend  # noqa: E402
import nvidia_repo  # noqa: E402


class NvidiaRepositoryTests(unittest.TestCase):
    def setUp(self):
        self.addCleanup(patch.stopall)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.embedded = self.root / "iso"
        self.embedded.mkdir()
        self.staging = self.root / "staging"
        self.staging.mkdir()
        self.mirrorlist = self.root / "mirrors"
        self.mirrorlist.write_text("Server = https://one.example\nServer = https://two.example\n")
        self.revoked = self.root / "revoked"
        self.names = nvidia_repo.DRIVER_PACKAGES | {nvidia_repo.LIB32_PACKAGE}
        self.packages = {}
        self.signature = b"detached signature"
        for name in sorted(self.names):
            filename = f"{name}-580.196.11-1-x86_64.pkg.tar.zst"
            self.packages[name] = (
                "580.196.11-1", filename, hashlib.sha256(name.encode()).hexdigest(),
                len(name), self.signature,
            )

    def make_index(self):
        return "".join(
            f"%FILENAME%\n{filename}\n\n%NAME%\n{name}\n\n%VERSION%\n{version}\n\n"
            f"%ARCH%\nx86_64\n\n%CSIZE%\n{size}\n\n%SHA256SUM%\n{digest}\n\n"
            f"%PGPSIG%\n{base64.b64encode(sig).decode()}\n\n"
            for name, (version, filename, digest, size, sig) in self.packages.items()
        )

    def test_signed_iso_needs_no_mirror(self):
        for _, filename, _, _, signature in self.packages.values():
            (self.embedded / filename).write_bytes(b"fixture")
            (self.embedded / (filename + ".sig")).write_bytes(signature)
        self.mirrorlist.unlink()
        with patch.object(nvidia_repo, "_Verifier") as verifier, \
                patch.object(nvidia_repo, "_check_package_identity"), \
                patch.object(nvidia_repo, "_download") as download:
            given = nvidia_repo.driver_repository(
                self.embedded, self.mirrorlist, self.revoked, self.names, self.staging,
            )
        self.assertEqual(given, self.embedded)
        self.assertEqual(verifier.return_value.verify.call_count, 3)
        download.assert_not_called()

    def test_mirror_fallback_uses_complete_verified_set(self):
        downloads = []

        def download(url, path, *_):
            downloads.append(url)
            for name, (_, filename, _, _, _) in self.packages.items():
                if path.name == filename:
                    contents = name.encode()
                    # The first mirror delivers an archive with a wrong SHA-256 and the right size.
                    path.write_bytes(b"0" * len(contents) if "one.example" in url else contents)
                    return
            path.write_bytes(b"index fixture")

        with patch.object(nvidia_repo, "_Verifier") as verifier, \
                patch.object(nvidia_repo, "_check_package_identity"), \
                patch.object(nvidia_repo, "_download", side_effect=download), \
                patch.object(subprocess, "check_output", return_value=self.make_index()):
            given = nvidia_repo.driver_repository(
                self.embedded, self.mirrorlist, self.revoked, self.names, self.staging,
            )
        self.assertEqual(given, self.staging)
        self.assertEqual(len(downloads), 8)
        self.assertEqual(verifier.return_value.verify.call_count, 5)
        for name, (_, filename, _, _, signature) in self.packages.items():
            self.assertEqual((self.staging / filename).read_bytes(), name.encode())
            self.assertEqual((self.staging / (filename + ".sig")).read_bytes(), signature)

    def test_unsigned_index_cannot_trigger_package_requests(self):
        with patch.object(nvidia_repo, "_Verifier") as verifier, \
                patch.object(nvidia_repo, "_read_index") as read_index, \
                patch.object(nvidia_repo, "_download") as download:
            verifier.return_value.verify.side_effect = nvidia_repo.NvidiaRepoError("invalid signature")
            with self.assertRaisesRegex(nvidia_repo.NvidiaRepoError, "invalid signature"):
                nvidia_repo.driver_repository(
                    self.embedded, self.mirrorlist, self.revoked, self.names, self.staging,
                )
        self.assertEqual(download.call_count, 4)
        read_index.assert_not_called()
        self.assertEqual(list(self.staging.iterdir()), [])

    def test_index_requires_single_version_and_exact_filenames(self):
        original = self.make_index()
        _, filename, _, _, _ = self.packages[nvidia_repo.LIB32_PACKAGE]
        changed = original.replace(filename, filename.replace("580.196.11-1", "580.195.01-1"))
        changed = changed.replace("%VERSION%\n580.196.11-1", "%VERSION%\n580.195.01-1", 1)
        for bad_index in (changed, original.replace(filename, "../" + filename)):
            with self.subTest(bad_index=bad_index), \
                    patch.object(subprocess, "check_output", return_value=bad_index), \
                    self.assertRaises(nvidia_repo.NvidiaRepoError):
                nvidia_repo._read_index(self.root / "furros.db", self.names)

    def test_explicit_offline_mode_never_uses_network(self):
        plan = {"offline": True, "_gpu": {"repo_packages": list(self.names)}}
        with patch.object(backend, "driver_repository") as packages:
            backend.nvidia_legacy_driver(plan)
        packages.assert_not_called()

    def test_missing_driver_keeps_nouveau_and_leaves_headers_alone(self):
        (self.root / "var/tmp").mkdir(parents=True)
        plan = {"_gpu": {"repo_packages": ["linux-headers", *self.names]}}
        with patch.object(backend, "MNT", self.root), \
                patch.object(backend, "driver_repository",
                             side_effect=nvidia_repo.NvidiaRepoError("no mirrors")), \
                patch.object(backend, "run", return_value=""), \
                patch.object(backend, "run_package_download") as download, \
                patch.object(backend, "offer_skip") as fallback, \
                patch.object(backend, "progress"):
            backend.nvidia_legacy_driver(plan)
        download.assert_not_called()
        fallback.assert_called_once()
        self.assertNotIn("early_kms", plan["_gpu"])


if __name__ == "__main__":
    unittest.main()
