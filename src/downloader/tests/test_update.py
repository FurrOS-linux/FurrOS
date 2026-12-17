import base64
import hashlib
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_update as updater


def release(version, *, draft=False, prerelease=False, combined=False):
    namespace = "downloader-combined" if combined else "downloader"
    prefix = "FurrOS-Downloader-4.3.2.1-4.5" if combined else "FurrOS-Downloader"
    tag = f"{namespace}/v{version}"
    name = f"{prefix}-{version}.exe"
    return {"tag_name": tag, "draft": draft, "prerelease": prerelease, "assets": [{
        "name": name, "state": "uploaded", "size": 6,
        "browser_download_url": f"{updater.DOWNLOADS}/{tag}/{name}",
        "digest": "sha256:" + hashlib.sha256(b"signed").hexdigest(),
    }]}


class UpdateSelectionTests(unittest.TestCase):
    def test_selects_newest_stable_downloader_by_numeric_version(self):
        releases = [
            release("1.2.0"), release("1.10.0"), release("0.9.9"),
            release("2.0.0", draft=True), release("2.1.0", prerelease=True),
            dict(release("3.0.0"), tag_name="v3.0.0"),
            dict(release("4.0.0"), assets=[]),
        ]
        self.assertEqual(updater.select_update(releases, "1.1.0").version, "1.10.0")
        self.assertIsNone(updater.select_update(releases, "1.10.0"))

    def test_rejects_duplicate_assets_and_untrusted_urls(self):
        item = release("2.0.0")
        with self.assertRaises(updater.UpdateError):
            updater.select_update([item, item], "1.0.0")
        item["assets"][0]["browser_download_url"] = "https://example.com/update.exe"
        with self.assertRaises(updater.UpdateError):
            updater.select_update([item], "1.0.0")

    def test_combined_and_standalone_versions_are_independent(self):
        combined = release("1.2.0", combined=True)
        standalone = release("10.0.0")
        update = updater.select_update([combined, standalone], "1.1.0", combined=True)
        self.assertEqual(update.version, "1.2.0")
        self.assertEqual(updater.select_update([combined, standalone], "1.1.0").version, "10.0.0")
        self.assertIsNone(updater.select_update([combined], "1.2.0", combined=True))
        with self.assertRaises(updater.UpdateError):
            updater.validate_update(update, "1.1.0")

    def test_combined_rejects_missing_digest(self):
        item = release("2.0.0", combined=True)
        del item["assets"][0]["digest"]
        with self.assertRaises(updater.UpdateError):
            updater.select_update([item], "1.0.0", combined=True)

    def test_download_size_must_match(self):
        update = updater.select_update([release("2.0.0")], "1.0.0")
        with tempfile.TemporaryDirectory() as folder:
            for index, content in enumerate((b"short", b"too long")):
                with self.subTest(content=content), patch.object(updater, "request", return_value=io.BytesIO(content)):
                    with self.assertRaises(updater.UpdateError):
                        updater.download(update, Path(folder) / str(index))


@unittest.skipUnless(os.name == "nt", "Windows portable updater")
class UpdateInstallationTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.installed = self.folder / "current.exe"
        self.installed.write_bytes(b"old")
        self.update = updater.select_update([release("2.0.0")], "1.0.0")
        self.target = self.folder / self.update.name

    def test_signature_or_metadata_mismatch_preserves_old_copy(self):
        for inspection in (("2.0.0", "different"), ("1.0.0", "publisher"), updater.UpdateError("unsigned")):
            with (
                self.subTest(inspection=inspection),
                patch.object(updater, "request", return_value=io.BytesIO(b"signed")),
                patch.object(updater, "inspect_signed", side_effect=[("1.0.0", "publisher"), inspection]),
                patch.object(updater, "launch_verified") as launch,
            ):
                with self.assertRaises(updater.UpdateError):
                    updater.install(self.installed, self.update)
                launch.assert_not_called()
            self.assertEqual(list(self.folder.iterdir()), [self.installed])
            self.assertEqual(self.installed.read_bytes(), b"old")

    def test_launch_failure_preserves_previous_executable(self):
        with (
            patch.object(updater, "request", return_value=io.BytesIO(b"signed")),
            patch.object(updater, "inspect_signed", side_effect=[("1.0.0", "publisher"), ("2.0.0", "publisher")]),
            patch.object(updater, "launch_verified", side_effect=OSError("cannot launch")) as launch,
        ):
            with self.assertRaises(OSError):
                updater.install(self.installed, self.update)
        launch.assert_called_once_with(self.target.resolve(strict=True), self.update, ("2.0.0", "publisher"))
        self.assertEqual(self.target.read_bytes(), b"signed")
        self.assertEqual(self.installed.read_bytes(), b"old")

    def test_rejects_unsigned_local_executable_before_network_access(self):
        with patch.object(updater, "request") as request:
            with self.assertRaises(updater.UpdateError):
                updater.check(self.installed)
            request.assert_not_called()

    def test_verifies_existing_destination_before_launch(self):
        self.target.write_bytes(b"signed")
        with (
            patch.object(updater, "inspect_signed", side_effect=[("1.0.0", "publisher"), ("2.0.0", "different")]),
            patch.object(updater, "request") as request,
            patch.object(updater.subprocess, "Popen") as popen,
        ):
            with self.assertRaises(updater.UpdateError):
                updater.install(self.installed, self.update)
        request.assert_not_called()
        popen.assert_not_called()
        self.assertEqual(self.target.read_bytes(), b"signed")

    def test_digest_mismatch_never_checks_or_launches_candidate(self):
        with (
            patch.object(updater, "request", return_value=io.BytesIO(b"forged")),
            patch.object(updater, "inspect_signed", return_value=("1.0.0", "publisher")) as inspect,
            patch.object(updater, "launch_verified") as launch,
        ):
            with self.assertRaises(updater.UpdateError):
                updater.install(self.installed, self.update)
        inspect.assert_called_once_with(self.installed.resolve(), False)
        launch.assert_not_called()
        self.assertFalse(self.target.exists())


@unittest.skipUnless(os.name == "nt", "Windows Authenticode inspection")
class CombinedSignatureTests(unittest.TestCase):
    def test_requires_pinned_release_certificate_and_signed_version_metadata(self):
        certificate = b"example DER certificate"
        publisher = hashlib.sha256(certificate).hexdigest()
        info = {
            "certificate": base64.b64encode(certificate).decode(),
            "name": "FurrOS-Downloader-4.3.2.1-4.5-2.0.0.exe",
            "subject": "CN=Release publisher",
            "product": "FurrOS",
            "version": "2.0.0",
            "fileVersion": "2.0.0",
            "fileParts": [2, 0, 0, 0],
            "productParts": [2, 0, 0, 0],
        }
        with patch.object(updater, "COMBINED_PUBLISHER_SHA256", publisher), patch.object(updater.subprocess, "run") as run:
            run.return_value = SimpleNamespace(stdout=json.dumps(info))
            self.assertEqual(updater.inspect_signed(Path("update.exe"), True), ("2.0.0", publisher))
            for bad in (
                {"subject": "CN=Test Certificate for FurrOS Downloader"},
                {"certificate": base64.b64encode(b"other publisher").decode()},
                {"name": "FurrOS-Downloader-2.0.0.exe"},
                {"fileVersion": "1.0.0"},
                {"fileParts": [1, 0, 0, 0]},
            ):
                with self.subTest(bad=bad), self.assertRaises(updater.UpdateError):
                    run.return_value = SimpleNamespace(stdout=json.dumps({**info, **bad}))
                    updater.inspect_signed(Path("update.exe"), True)
