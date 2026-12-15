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
        plan = {"offline": True, "_work": self.root, "desktop": "xfce"}
        with patch.object(backend, "driver_repository") as packages:
            backend.check_additional_packages(plan, ["linux"], lambda targets: None)
        packages.assert_not_called()

    def test_offline_driver_fails_without_trying_a_mirror(self):
        with patch.object(nvidia_repo, "_Verifier"), \
                patch.object(nvidia_repo, "_embedded_set", side_effect=ValueError("invalid signature")), \
                patch.object(nvidia_repo, "_download_set") as download:
            with self.assertRaisesRegex(nvidia_repo.NvidiaRepoError, "offline NVIDIA"):
                nvidia_repo.driver_repository(
                    self.embedded, None, self.revoked, self.names, self.staging,
                )
        download.assert_not_called()

    def test_offline_preflight_uses_the_embedded_repo_and_includes_dependencies(self):
        names = sorted(nvidia_repo.DRIVER_PACKAGES)
        plan = {"offline": True, "_work": self.root, "desktop": "xfce",
                "_gpu": {"repo_packages": ["linux-headers", *names]}}
        with patch.object(backend, "SHARE", self.root), \
                patch.object(backend, "driver_repository", return_value=self.embedded) as packages, \
                patch.object(backend, "signed_archive", side_effect=lambda repo, name: repo / name), \
                patch.object(backend, "signed_dependencies", return_value=["dkms", "egl-wayland"]):
            targets = backend.check_additional_packages(plan, ["linux"], lambda targets: None)
        packages.assert_called_once_with(
            self.root / "repo", None, self.root / "revoked-signers", names, self.root / "nvidia",
        )
        self.assertEqual(targets, ["linux", "linux-headers", "dkms", "egl-wayland"])

    def test_release_mirrorlist_uses_versioned_project_paths(self):
        (self.root / "build-version").write_text("1.0-beta.4.3.2\n")
        self.mirrorlist.write_text(
            "Server = https://furros.online/repo/x86_64\n"
            "Server = https://custom.example/packages/x86_64\n"
        )
        with patch.object(backend, "SHARE", self.root):
            backend.pin_project_mirrors(self.mirrorlist)
        self.assertEqual(backend.read_mirrorlist(self.mirrorlist), [
            "https://furros.online/repo/1.0-beta.4.3.2/x86_64",
            "https://custom.example/packages/x86_64",
        ])

    def test_missing_driver_is_skipped_during_package_preflight(self):
        plan = {"_work": self.root, "desktop": "xfce",
                "_gpu": {"repo_packages": ["linux-headers", *self.names]}}
        with (patch.object(backend, "SHARE", self.root),
              patch.object(backend, "signed_archive", return_value=self.root / "mirrorlist.pkg.tar.zst"),
              patch.object(backend, "driver_repository",
                           side_effect=nvidia_repo.NvidiaRepoError("no mirrors")),
              patch.object(backend, "run", return_value="Server = https://one.example"),
              patch.object(backend, "offer_skip") as fallback):
            targets = backend.check_additional_packages(plan, ["linux"], lambda targets: None)
        self.assertEqual(targets, ["linux"])
        self.assertEqual(plan["_gpu"]["repo_packages"], [])
        fallback.assert_called_once()

    def test_invalid_index_never_reaches_pacman(self):
        repo = self.root / "repo"
        repo.mkdir()
        (repo / "furros.db").write_bytes(b"index")
        (repo / "furros.db.sig").write_bytes(b"bad")
        with (patch.object(backend, "MNT", self.root), patch.object(backend, "SHARE", self.root),
              patch.object(backend, "RepositoryVerifier") as verifier):
            verifier.return_value.verify.side_effect = ValueError("invalid signature")
            with self.assertRaises(ValueError):
                backend.seed_repository_database()
        self.assertEqual(list((self.root / "var/lib/pacman/sync").iterdir()), [])

    def test_furros_repo_registration_follows_package_transactions(self):
        etc = self.root / "etc"
        (etc / "pacman.d").mkdir(parents=True)
        (self.root / "var/tmp").mkdir(parents=True)
        conf = etc / "pacman.conf"
        conf.write_text("[options]\n[core]\n")
        (etc / "pacman.d/furros-mirrorlist").write_text("Server = https://one.example\n")
        (self.root / "revoked-signers").write_text("")
        (self.embedded / "furros.fingerprint").write_text("A" * 40)
        (self.embedded / "furros.gpg").write_bytes(b"fixture")

        repo = self.root / "repo"
        repo.mkdir()
        (repo / "furros.db").write_bytes(b"index")
        (repo / "furros.db.sig").write_bytes(b"signature")

        def verify_before_registration(cmd, **_):
            if cmd != "sync":
                self.assertNotIn("[furros]", conf.read_text())
            return ""

        with patch.object(backend, "MNT", self.root), patch.object(backend, "SHARE", self.root), \
                patch.object(backend, "install_signed_archives"), patch.object(backend, "progress"), \
                patch.object(backend, "step"), patch.object(backend, "release_installation_resources"), \
                patch.object(backend, "RepositoryVerifier") as verifier, \
                patch.object(backend, "verify_target_files"), \
                patch.object(backend, "run", side_effect=verify_before_registration):
            backend.install_furros_repo(self.embedded, None)
            self.assertNotIn("[furros]", conf.read_text())
            backend.finish({"kernel": "linux", "_furros_repo_installed": True})
            backend.enable_furros_repository()
        verifier.return_value.verify.assert_called_once()
        sync = self.root / "var/lib/pacman/sync"
        self.assertEqual((sync / "furros.db").read_bytes(), b"index")
        self.assertEqual((sync / "furros.db.sig").read_bytes(), b"signature")
        self.assertEqual(conf.read_text().count("[furros]"), 1)
        self.assertIn("SigLevel = Required", conf.read_text())


if __name__ == "__main__":
    unittest.main()
