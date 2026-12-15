import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_boot as boot

try:
    from PySide6.QtTest import QTest
    from PySide6.QtWidgets import QApplication, QMessageBox, QWidget
    import furros_downloader_gui as downloader
    from furros_dl_boot_ui import BootGuide, instructions, LANG_INDEX, TEXT
except ImportError:
    QApplication = None


class WindowsBootTests(unittest.TestCase):
    def test_device_families_use_oem_data(self):
        cases = [
            ({"manufacturer": "Dell Inc.", "model": "Latitude 5430"}, "dell"),
            ({"manufacturer": "Hewlett-Packard", "model": "ProBook"}, "hp"),
            ({"manufacturer": "LENOVO", "model": "21KH", "family": "ThinkPad T14"}, "lenovo_think"),
            ({"manufacturer": "LENOVO", "model": "82XF", "family": "IdeaPad 5"}, "lenovo_idea"),
            ({"manufacturer": "LENOVO", "model": "82XF"}, "lenovo"),
            ({"manufacturer": "ASUSTeK COMPUTER INC.", "model": "Notebook"}, "asus"),
            ({"manufacturer": "Acer", "model": "Swift"}, "acer"),
            ({"manufacturer": "Micro-Star International Co., Ltd.", "model": "Modern"}, "msi"),
            ({"manufacturer": "To Be Filled By O.E.M.", "board_maker": "Gigabyte Technology",
              "board_model": "B760 DS3H"}, "gigabyte"),
            ({"manufacturer": "Unknown manufacturer", "model": "ThinkPad A1"}, "generic"),
        ]
        for data, family in cases:
            with self.subTest(data=data):
                info = boot.computer_from_oem(data, "uefi", True)
                self.assertEqual(info.family, family)
                self.assertEqual(info.mode, "uefi")
                self.assertIs(info.secure_boot, True)
        fallback = boot.computer_from_oem(cases[-2][0], "legacy", None)
        self.assertEqual((fallback.manufacturer, fallback.model), ("Gigabyte Technology", "B760 DS3H"))

    def test_firmware_input_drops_placeholder_and_control_chars(self):
        self.assertEqual(boot.clean_oem("System Product Name"), "")
        self.assertEqual(boot.clean_oem("  Foo \u202e bar  "), "Foo bar")
        self.assertEqual(boot.clean_oem(None), "")
        self.assertEqual(len(boot.clean_oem("x" * 1000)), 96)

    def test_oem_probe_timeout_retains_windows_boot_information(self):
        with patch.object(boot.sys, "platform", "win32"), patch.object(boot, "system_directory", return_value=Path("system")), \
                patch.object(boot, "firmware_mode", return_value="uefi"), patch.object(boot, "secure_boot_enabled", return_value=False), \
                patch.object(boot.subprocess, "CREATE_NO_WINDOW", 0, create=True), \
                patch.object(boot.subprocess, "run", side_effect=subprocess.TimeoutExpired("powershell", boot.PROBE_TIMEOUT)):
            self.assertEqual(boot.detect_computer(), boot.Computer(mode="uefi", secure_boot=False))

    def test_confirmed_power_actions_are_local_and_nonforcing(self):
        with patch.object(boot.sys, "platform", "win32"), patch.object(boot, "system_directory", return_value=Path("system")), \
                patch.object(boot.subprocess, "CREATE_NO_WINDOW", 0, create=True), \
                patch.object(boot.subprocess, "run", return_value=SimpleNamespace(returncode=0)) as run:
            for action, expected in {"firmware": ["/r", "/fw"], "startup": ["/r", "/o"], "shutdown": ["/s"]}.items():
                with self.subTest(action=action):
                    self.assertEqual(boot.run_power_action(action), "accepted")
                    self.assertEqual(run.call_args.args[0], [str(Path("system") / "shutdown.exe"), *expected, "/t", "0"])
                    self.assertNotIn("/f", run.call_args.args[0])
                    self.assertNotIn("/hybrid", run.call_args.args[0])
                    self.assertNotIn("shell", run.call_args.kwargs)

    def test_power_failures_do_not_fall_back_to_another_action(self):
        with patch.object(boot.sys, "platform", "win32"), patch.object(boot, "system_directory", return_value=Path("system")), \
                patch.object(boot.subprocess, "CREATE_NO_WINDOW", 0, create=True), \
                patch.object(boot.subprocess, "run") as run:
            for code, expected in [(5, "permission"), (1314, "permission"), (203, "unavailable"), (1223, "cancelled")]:
                with self.subTest(code=code):
                    run.reset_mock()
                    run.return_value = SimpleNamespace(returncode=code)
                    self.assertEqual(boot.run_power_action("firmware"), expected)
                    run.assert_called_once()
            run.side_effect = subprocess.TimeoutExpired("shutdown", 10)
            self.assertEqual(boot.run_power_action("firmware"), "uncertain")

    def test_elevation_uses_fixed_args_and_reports_uac_cancel(self):
        system = Path("Windows's path") / "System32"
        with patch.object(boot.sys, "platform", "win32"), patch.object(boot, "system_directory", return_value=system), \
                patch.object(boot.subprocess, "CREATE_NO_WINDOW", 0, create=True), \
                patch.object(boot.subprocess, "run", return_value=SimpleNamespace(returncode=1223)) as run:
            self.assertEqual(boot.run_power_action("firmware", elevated=True), "cancelled")
            self.assertEqual(run.call_args.args[0][0], str(system / "WindowsPowerShell" / "v1.0" / "powershell.exe"))
            self.assertIn("Windows''s path", run.call_args.args[0][-1])
            self.assertIn("$options = '/r /fw /t 0'", run.call_args.args[0][-1])
            self.assertIn("-Verb RunAs", run.call_args.args[0][-1])


@unittest.skipIf(QApplication is None, "PySide6 is required for the guide UI")
class GuideTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        cls.app = QApplication.instance() or QApplication(["FurrOS Boot Guide QA"])
        cls.app.setStyleSheet(downloader.QSS)
        cls.app.setQuitOnLastWindowClosed(False)

    def setUp(self):
        self.host = QWidget()
        self.host.show()
        self.detect = self.enterContext(patch.object(boot, "detect_computer",
            return_value=boot.Computer("Dell Inc.", "Latitude 5430", "dell", "uefi", True)))
        self.command = self.enterContext(patch.object(boot, "run_power_action", return_value="accepted"))
        self.question = self.enterContext(patch.object(QMessageBox, "question", return_value=QMessageBox.Cancel))

    def wait_for(self, condition):
        for _ in range(100):
            if condition():
                return
            QTest.qWait(20)
        self.fail("Guide did not reach the expected state")

    def test_tooltip_has_contrasting_pixels(self):
        from PySide6.QtWidgets import QToolTip
        from PySide6.QtCore import QPoint, Qt
        self.app.processEvents()
        QToolTip.showText(QPoint(50, 50), "UEFI Windows Boot Manager", self.host)
        try:
            self.app.processEvents()
            tip = next(w for w in self.app.topLevelWidgets()
                       if w.isVisible() and w.windowType() == Qt.ToolTip)
            image = tip.grab().toImage()
            pixels = [image.pixelColor(x, y).lightness()
                      for x in range(3, image.width()-3) for y in range(3, image.height()-3)]
            self.assertLess(sum(pixels)/len(pixels), 110)
            self.assertGreater(max(pixels), 220)
        finally:
            QToolTip.hideText()

    def test_message_boxes_use_dark_background_with_light_text(self):
        from PySide6.QtWidgets import QLabel

        for icon in (QMessageBox.Question, QMessageBox.Information, QMessageBox.Warning):
            with self.subTest(icon=icon):
                box = QMessageBox(icon, "FurrBoot", "Windows Boot Manager", parent=self.host)
                box.show()
                try:
                    self.app.processEvents()
                    label = next(item for item in box.findChildren(QLabel) if item.text() == box.text())
                    self.assertEqual(label.palette().windowText().color().name(),
                                     downloader.C["text"].lower())
                    self.assertEqual(box.grab().toImage().pixelColor(5, 5).name(),
                                     downloader.C["surface"].lower())
                finally:
                    box.close()

    def dialog(self, lang="en", **kwargs):
        guide = BootGuide(self.host, lang, **kwargs)
        guide.show()
        self.wait_for(lambda: guide.computer is not None)
        self.addCleanup(guide.close)
        return guide

    def go_to_actions(self, guide):
        guide.read.click()
        guide.next.click()
        self.assertEqual(guide.pages.currentIndex(), 1)

    def test_action_requires_reading_and_explicit_confirmation(self):
        guide = self.dialog()
        self.assertFalse(guide.next.isEnabled())
        guide.confirm_action("firmware")
        self.question.assert_not_called()
        self.go_to_actions(guide)
        guide.actions["firmware"].click()
        self.command.assert_not_called()
        self.question.return_value = QMessageBox.Yes
        guide.actions["firmware"].click()
        self.wait_for(lambda: guide.power is None)
        self.command.assert_called_once_with("firmware", elevated=False)
        self.assertEqual(guide.status.text(), guide.t("accepted"))
        self.assertFalse(guide.actions["shutdown"].isEnabled())

    def test_admin_prompt_requires_another_confirmation(self):
        guide = self.dialog()
        self.go_to_actions(guide)
        self.question.side_effect = [QMessageBox.Yes, QMessageBox.Cancel]
        self.command.return_value = "permission"
        guide.actions["firmware"].click()
        self.wait_for(lambda: guide.power is None)
        self.command.assert_called_once_with("firmware", elevated=False)
        self.assertEqual(guide.status.text(), guide.t("cancelled"))

        self.command.reset_mock()
        self.command.side_effect = ["permission", "cancelled"]
        self.question.side_effect = [QMessageBox.Yes, QMessageBox.Yes]
        guide.actions["firmware"].click()
        self.wait_for(lambda: guide.power is None)
        self.assertEqual([call.kwargs["elevated"] for call in self.command.call_args_list], [False, True])
        self.assertEqual(guide.status.text(), guide.t("cancelled"))

    def test_legacy_and_unknown_offer_full_shutdown(self):
        for mode in ("legacy", "unknown"):
            with self.subTest(mode=mode):
                self.detect.return_value = boot.Computer(mode=mode)
                guide = self.dialog()
                self.go_to_actions(guide)
                self.assertTrue(guide.actions["firmware"].isHidden())
                self.assertTrue(guide.actions["startup"].isHidden())
                guide.confirm_action("firmware")
                self.command.assert_not_called()
                self.question.return_value = QMessageBox.Yes
                guide.actions["shutdown"].click()
                self.wait_for(lambda: guide.power is None)
                self.command.assert_called_once_with("shutdown", elevated=False)
                self.command.reset_mock()

    def test_guides_are_translated_and_scroll_on_small_windows(self):
        for lang in LANG_INDEX:
            with self.subTest(lang=lang):
                self.assertTrue(all(values[LANG_INDEX[lang]] for values in TEXT.values()))
                guide = self.dialog(lang)
                guide.resize(420, 400)
                self.app.processEvents()
                self.assertLessEqual(guide.width(), 430)
                self.assertLessEqual(guide.height(), 410)
                self.assertGreater(guide.guide.verticalScrollBar().maximum(), 0)
                self.go_to_actions(guide)
                self.assertTrue(guide.actions["shutdown"].isVisible())
                self.assertTrue(guide.rect().contains(guide.actions["shutdown"].mapTo(guide, guide.actions["shutdown"].rect().bottomRight())))

    def test_firmware_details_escaped_and_saved_readably(self):
        info = boot.Computer("Name", "<img src=secret>", "dell", "uefi", False)
        result = instructions("en", info)
        self.assertIn("&lt;img src=secret&gt;", result)
        self.assertIn("Secure Boot is already off", result)
        self.assertIn("One-Time Boot Menu", result)
        self.assertNotIn("Choose Disabled or Off", result)
        self.detect.return_value = info
        guide = self.dialog()
        with tempfile.TemporaryDirectory() as tmp, patch("furros_dl_boot_ui.QFileDialog.getSaveFileName") as dialog:
            path = Path(tmp) / "instructions.txt"
            dialog.return_value = (str(path), "*.txt")
            guide.save.click()
            contents = path.read_text(encoding="utf-8")
            self.assertIn("BitLocker", contents)
            self.assertIn("https://www.dell.com/support/", contents)
            self.assertIn("UEFI", contents)
            self.command.assert_not_called()

    def test_demo_cannot_run_power_actions(self):
        guide = self.dialog(allow_power=False)
        self.go_to_actions(guide)
        self.assertFalse(guide.actions["firmware"].isEnabled())
        self.assertFalse(guide.actions["shutdown"].isEnabled())
        guide.confirm_action("firmware")
        self.command.assert_not_called()
        self.question.assert_not_called()

    def test_done_page_uses_guide_only_after_usb_is_verified(self):
        with patch.object(downloader, "WINDOWS", True), patch("furros_dl_boot_ui.BootGuide") as modal:
            self.host.folder, self.host.iso, self.host.iso_sha256 = ".", "furros.iso", "c" * 64
            self.host.args = SimpleNamespace(demo=False)
            page = downloader.DonePage(self.host)
            page.enter()
            self.assertTrue(page.boot.isHidden())
            page.open_boot_guide()
            modal.assert_not_called()
            page.enter(written=True)
            page.open_boot_guide()
            modal.assert_called_once()
            modal.return_value.exec.assert_called_once()
            self.command.assert_not_called()


if __name__ == "__main__":
    unittest.main()
