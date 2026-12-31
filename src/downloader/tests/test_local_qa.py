import hashlib
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
import os
import sys


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_localqa as qa

try:
    from PySide6.QtTest import QTest
    from PySide6.QtWidgets import QApplication
    import furros_dl_localqa_ui as local_ui
except ImportError:
    QApplication = None


NAME = "furros-offline-1.0-beta.4.3.2.1-x86_64.iso"
PAYLOAD = b"FurrOS test image"
IDENTITY = qa.LocalImage(NAME, hashlib.sha256(PAYLOAD).hexdigest(), len(PAYLOAD))


class LocalImageTests(unittest.TestCase):
    def setUp(self):
        temporary = self.enterContext(tempfile.TemporaryDirectory())
        self.path = Path(temporary) / NAME
        self.path.write_bytes(PAYLOAD)
        self.network = self.enterContext(patch.object(qa.core, "_request", side_effect=AssertionError("network used")))

    def test_verification_uses_build_hash_regardless_of_environment(self):
        report = Mock()
        with patch.dict(os.environ, {"FURROS_ISO_SHA256": "a" * 64, "GITHUB_TOKEN": "dummy"}):
            check = qa.LocalCheck(IDENTITY, self.path, report)
            self.assertEqual(check.run(), str(self.path.resolve()))
        self.assertEqual(check.verified_sha256, IDENTITY.sha256)
        report.assert_any_call("check", len(PAYLOAD), len(PAYLOAD), 0)
        self.network.assert_not_called()

    def test_wrong_name_size_or_content_cannot_advance(self):
        wrong = self.path.with_name("not-this-iso.iso")
        for invalid, data in [(wrong, PAYLOAD), (self.path, PAYLOAD[:-1]), (self.path, b"A" * len(PAYLOAD))]:
            invalid.write_bytes(data)
            check = qa.LocalCheck(IDENTITY, invalid, Mock())
            with self.assertRaises(qa.core.DLError):
                check.run()
            self.assertIsNone(check.verified_sha256)
        self.network.assert_not_called()

    def test_nonlocal_paths_and_cancel_are_rejected(self):
        check = qa.LocalCheck(IDENTITY, self.path, Mock())
        with patch.object(qa, "on_local_drive", return_value=False), self.assertRaises(qa.core.DLError):
            check.run()
        check.stop()
        with self.assertRaises(qa.core.DLError):
            check.run()
        self.assertIsNone(check.verified_sha256)

    def test_runtime_arguments_have_no_pin_or_download_override(self):
        for args in (["--sha256", "a" * 64], ["--repo", "some/repo"], ["--tag", "test"], ["--demo"], ["--local-iso", str(self.path)]):
            with self.subTest(args=args), patch("sys.stderr"), self.assertRaises(SystemExit) as exit_code:
                qa.parse_cli(args)
            self.assertEqual(exit_code.exception.code, 2)
        self.assertEqual(qa.parse_cli(["--lang", "pl"]).lang, "pl")

    def test_usb_dispatch_checks_pinned_identity_before_calling_worker(self):
        elevated = Mock(return_value=0)
        with patch.object(qa.sys, "platform", "win32"), patch.dict(sys.modules, {"furros_dl_winusb": SimpleNamespace(worker_main=elevated)}), \
                patch.object(qa, "on_local_drive", return_value=True):
            self.assertEqual(qa.usb_worker(IDENTITY, [str(self.path), "disk", "a" * 64, "response"]), 2)
            self.assertEqual(qa.usb_worker(IDENTITY, [str(self.path.with_name("bad.iso")), "disk", IDENTITY.sha256, "response"]), 2)
            self.assertEqual(qa.usb_worker(IDENTITY, [str(self.path), IDENTITY.sha256, "response"]), 2)
            elevated.assert_not_called()
            self.assertEqual(qa.usb_worker(IDENTITY, [str(self.path), "disk", IDENTITY.sha256, "response"]), 0)
            elevated.assert_called_once_with(str(self.path.resolve()), "disk", IDENTITY.sha256, "response")


@unittest.skipIf(QApplication is None, "PySide6 is required for the local ISO UI")
class LocalUiTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        cls.app = QApplication.instance() or QApplication(["Local QA tests"])
        cls.app.setQuitOnLastWindowClosed(False)

    def wait_for(self, condition):
        for _ in range(120):
            if condition():
                return
            QTest.qWait(20)
        self.fail("Local QA did not reach the expected stage")

    def test_bootstrap_no_network_no_automatic_usb_and_explicit_choice(self):
        with tempfile.TemporaryDirectory() as path, \
                patch.object(qa.core, "_request", side_effect=AssertionError("network used")) as network, \
                patch.object(qa.core, "write_usb") as write, \
                patch.object(qa.core, "usb_disks", return_value=[{"path": "Disk 7", "model": "Test USB", "size": 1 << 30, "sector": 512}]) as scan:
            iso = Path(path) / NAME
            iso.write_bytes(b"X" * len(PAYLOAD))
            args = SimpleNamespace(lang="en", preview=True, demo=False, repo="local-qa")
            window = local_ui.LocalWindow(args, IDENTITY)
            window.show()
            try:
                self.wait_for(lambda: window.current is window.pages.get("local") and window.current is not None)
                self.assertNotIn("setup", window.pages)
                with patch("furros_dl_localqa_ui.QFileDialog.getOpenFileName", return_value=(str(iso), "")):
                    window.pages["local"].pick.click()
                    self.wait_for(lambda: "SHA-256" in window.pages["local"].error.text())
                    self.assertIsNone(window.iso_sha256)
                    iso.write_bytes(PAYLOAD)
                    window.pages["local"].pick.click()
                    self.wait_for(lambda: window.current is window.pages["done"])
                self.assertEqual(window.iso_sha256, IDENTITY.sha256)
                # Reuse the stock USB page. Scanning starts only after clicking Write to a USB stick.
                scan.assert_not_called()
                write.assert_not_called()
                window.pages["done"].usb.click()
                usb = window.pages["usb"]
                self.wait_for(lambda: bool(usb.buttons))
                self.assertIsNone(usb.chosen)
                self.assertFalse(usb.go.isEnabled())
                usb.buttons[0].click()
                self.assertFalse(usb.go.isEnabled())
                usb.sure.click()
                self.assertTrue(usb.go.isEnabled())
                write.assert_not_called()
                network.assert_not_called()
            finally:
                window.close()
                self.wait_for(lambda: not window.isVisible())


if __name__ == "__main__":
    unittest.main()
