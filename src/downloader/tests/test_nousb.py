import json
import os
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_nousb as qa
import furros_dl_localqa as local

try:
    from PySide6.QtTest import QTest
    from PySide6.QtWidgets import QApplication, QWidget
    import furros_downloader_gui as gui
    import furros_dl_localqa_ui as local_ui
    import furros_dl_nousb_ui as preflight_ui
except ImportError:
    QApplication = None


ISO = 4_909_891_584
G, M = qa.GIB, qa.MIB
BASIC_TYPE = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7"


def model():
    return {
        "firmware": "uefi", "secure_boot": False, "installed_memory": 8 * G, "physical_disks": [0],
        "disks": [{"number": 0, "bus": "NVMe", "style": "GPT", "partitions": 3,
                   "is_offline": False, "is_readonly": False, "largest_free": 27 * G, "size": 80 * G}],
        "partitions": [
            {"number": 1, "disk": 0, "drive": "", "type": "{" + qa.EFI_GUID.upper() + "}",
             "system": True, "size": 512 * M, "offset": M},
            {"number": 2, "disk": 0, "drive": "C", "type": BASIC_TYPE,
             "system": False, "size": 49 * G, "offset": 528 * M},
            {"number": 3, "disk": 0, "drive": "", "type": "de94bba4-06d1-4d40-a16a-bfd50179d6ac",
             "system": False, "size": 750 * M, "offset": 52 * G},
        ],
        "esp_volume": {"disk": 0, "number": 1, "fs": "FAT32", "free": 16 * M},
        "os_drive": "C:",
        "windows_volume": {"fs": "NTFS", "dirty": False, "size": 49 * G - M, "free": ISO + G},
        "encryption": {"method": "None", "protection": "Off", "conversion": "FullyDecrypted", "percent": 0},
    }


def checks(sample, iso=ISO):
    return {entry.key: entry for entry in qa.assess(sample, iso).checks}


class NoUsbModels(unittest.TestCase):
    def assert_check(self, sample, key, expected, iso=ISO):
        result = qa.assess(sample, iso)
        self.assertEqual(next(row.state for row in result.checks if row.key == key), expected)
        if expected != "pass":
            self.assertFalse(result.compatible)

    def test_exact_capacity_thresholds_and_basic_configuration(self):
        sample = model()
        sample["disks"][0]["largest_free"] = 24 * G
        self.assertTrue(qa.assess(sample, ISO).compatible)
        self.assertEqual(len(checks(sample)), 12)

        sample["esp_volume"]["free"] -= 1
        self.assert_check(sample, "esp_free", "fail")
        sample["windows_volume"]["free"] -= 1
        self.assert_check(sample, "windows_free", "fail")
        sample["disks"][0]["largest_free"] -= 1
        self.assert_check(sample, "unallocated", "fail")

    def test_windows_partition_details_remain_visible_with_multiple_internal_disks(self):
        sample = model()
        sample["disks"].append({"number": 2, "bus": "SATA"})
        sample["physical_disks"].append(2)
        sample["partitions"].reverse()
        sample.update(hibernation=True, fast_startup=False)
        report = qa.assess(sample, ISO)
        self.assertFalse(report.compatible)
        self.assertEqual(report.windows_disk, 0)
        self.assertEqual([(p.number, p.drive, p.role) for p in report.windows_partitions],
                         [(1, "", "efi"), (2, "C:", "windows"), (3, "", "recovery")])
        self.assertIs(report.hibernation, True)
        self.assertIs(report.fast_startup, False)

    def test_inconsistent_partition_bounds_are_not_displayed(self):
        sample = model()
        sample["partitions"][1]["offset"] = M
        report = qa.assess(sample, ISO)
        self.assertEqual(report.windows_disk, 0)
        self.assertEqual(report.windows_partitions, ())
        self.assertIsNone(report.fast_startup)

    def test_ram_reservation_allowance_uses_installed_memory_first(self):
        sample = model()
        sample["visible_memory"] = 8_569_884_672
        sample["installed_memory"] = 7 * G
        self.assert_check(sample, "memory", "fail")
        sample["installed_memory"] = None
        self.assert_check(sample, "memory", "pass")
        self.assertEqual(checks(sample)["memory"].reason, "memory_reserved")
        sample["memory_modules"] = [4 * G, 4 * G]
        self.assertTrue(qa.assess(sample, ISO).compatible)
        sample["memory_modules"] = [4 * G, None]
        sample["visible_memory"] = 8 * G - 256 * M - 1
        self.assert_check(sample, "memory", "unknown")

    def test_firmware_and_secure_boot_each_block(self):
        sample = model()
        sample["secure_boot"] = True
        self.assert_check(sample, "secure_boot", "fail")
        sample["secure_boot"] = None
        self.assert_check(sample, "secure_boot", "unknown")
        sample["firmware"] = "legacy"
        self.assert_check(sample, "firmware", "fail")

    def test_additional_internal_and_unclassified_disks(self):
        sample = model()
        sample["disks"].append({"number": 2, "bus": "USB", "style": "GPT"})
        sample["physical_disks"].append(2)
        self.assertTrue(qa.assess(sample, ISO).compatible)
        sample["disks"][1]["bus"] = "SATA"
        self.assert_check(sample, "disk", "fail")
        sample["disks"][1]["bus"] = "RAID"
        self.assert_check(sample, "disk", "unknown")
        sample["physical_disks"].append(3)
        self.assertEqual(checks(sample)["disk"].reason, "disk_inventory")

    def test_mbr_readonly_and_inconsistent_partition_list(self):
        sample = model()
        sample["disks"][0]["style"] = "MBR"
        self.assert_check(sample, "gpt", "fail")
        sample["disks"][0]["style"] = "GPT"
        sample["disks"][0]["is_readonly"] = True
        self.assertEqual(checks(sample)["gpt"].reason, "disk_unavailable")
        sample["disks"][0]["is_readonly"] = False
        sample["partitions"].pop()
        self.assert_check(sample, "esp", "unknown")
        self.assert_check(sample, "unallocated", "unknown")

    def test_two_efi_partitions_are_rejected(self):
        sample = model()
        sample["disks"][0]["partitions"] += 1
        sample["partitions"].append({
            "number": 4, "disk": 0, "drive": "", "system": False, "type": qa.EFI_GUID,
            "size": 256 * M, "offset": 51 * G,
        })
        result = checks(sample)
        self.assertEqual((result["esp"].state, result["esp"].actual), ("fail", 2))

    def test_efi_free_unknown_or_wrong_volume_is_not_treated_as_zero(self):
        sample = model()
        for change in (None, {"disk": 7, "number": 1, "fs": "FAT32", "free": 200 * M},
                       {"disk": 0, "number": 1, "fs": "FAT32", "free": None},
                       {"disk": 0, "number": 1, "fs": "FAT32", "free": 600 * M}):
            sample["esp_volume"] = change
            self.assert_check(sample, "esp_free", "unknown")
        sample["esp_volume"] = {"disk": 0, "number": 1, "fs": "NTFS", "free": 200 * M}
        self.assertEqual(checks(sample)["esp"].reason, "esp_format")
        sample["partitions"][0]["system"] = False
        self.assert_check(sample, "esp", "fail")

    def test_ntfs_status_and_current_windows_are_checked(self):
        sample = model()
        sample["windows_volume"]["dirty"] = True
        self.assert_check(sample, "dirty_bit", "fail")
        sample["windows_volume"]["dirty"] = None
        self.assert_check(sample, "dirty_bit", "unknown")
        sample["os_drive"] = "D:"
        self.assert_check(sample, "windows_ntfs", "fail")
        sample["os_drive"] = "C:"
        sample["windows_volume"]["fs"] = "exFAT"
        self.assert_check(sample, "windows_ntfs", "fail")

    def test_encrypted_paused_or_partially_decrypted_cannot_pass(self):
        sample = model()
        sample["encryption"]["conversion"] = "FullyEncrypted"
        self.assert_check(sample, "encryption", "fail")
        sample["encryption"]["conversion"] = "DecryptionInProgress"
        self.assert_check(sample, "encryption", "fail")
        sample["encryption"]["conversion"] = "FullyDecrypted"
        sample["encryption"]["protection"] = "Unknown"
        self.assert_check(sample, "encryption", "unknown")
        sample["encryption"] = None
        self.assert_check(sample, "encryption", "unknown")

    def test_several_small_gaps_and_stale_largest_extent(self):
        sample = model()
        sample["disks"][0]["partitions"] = 4
        sample["partitions"].append({
            "number": 4, "disk": 0, "drive": "", "system": False, "type": BASIC_TYPE,
            "size": 2 * G, "offset": 64 * G,
        })
        sample["disks"][0]["largest_free"] = 14 * G
        self.assert_check(sample, "unallocated", "fail")
        sample["disks"][0]["largest_free"] = 24 * G
        self.assert_check(sample, "unallocated", "unknown")

    def test_unknown_image_size_is_not_zero(self):
        sample = model()
        result = checks(sample, iso=None)["windows_free"]
        self.assertEqual((result.state, result.reason), ("unknown", "image_size"))

    def test_probe_uses_one_read_only_command_and_handles_timeout(self):
        payload = model()
        payload["visible_memory"] = 8_569_884_672
        with patch.object(qa.sys, "platform", "win32"), patch.object(qa.boot, "firmware_mode", return_value="uefi"), \
                patch.object(qa.boot, "secure_boot_enabled", return_value=False), \
                patch.object(qa.boot, "system_directory", return_value=Path("system")), \
                patch.object(qa, "installed_memory", return_value=None), \
                patch.object(qa, "administrator_token", return_value=False), \
                patch.object(qa.subprocess, "CREATE_NO_WINDOW", 0, create=True), \
                patch.object(qa.subprocess, "run", return_value=SimpleNamespace(stdout=json.dumps(payload))) as command:
            result = qa.probe(ISO)
            self.assertTrue(result.compatible)
            self.assertIs(result.elevated, False)
            command.assert_called_once()
            self.assertEqual(command.call_args.args[0][-1], qa.INVENTORY)
            self.assertEqual(command.call_args.kwargs["timeout"], qa.QUERY_TIMEOUT)
            self.assertNotIn("shell", command.call_args.kwargs)
            command.side_effect = subprocess.TimeoutExpired("powershell", qa.QUERY_TIMEOUT)
            result = qa.probe(ISO)
            self.assertFalse(result.compatible)
            self.assertEqual(next(c.state for c in result.checks if c.key == "disk"), "unknown")

    def test_denial_reports_unknown_without_marking_hardware_incompatible(self):
        sample = model()
        sample.update(elevated=False, encryption=None, denied=["encryption", "encryption", "unexpected"])
        report = qa.assess(sample, ISO)
        self.assertIs(report.elevated, False)
        self.assertEqual(report.denied, ("encryption",))
        self.assertFalse(report.compatible)
        self.assertTrue(all(c.state == "pass" for c in report.checks if c.key != "encryption"))


@unittest.skipIf(QApplication is None, "PySide6 is required for the Windows preflight UI")
class NoUsbUiTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        cls.app = QApplication.instance() or QApplication(["FurrOS preflight tests"])
        cls.app.setQuitOnLastWindowClosed(False)
        cls.app.setStyleSheet(gui.QSS)

    def wait_for(self, condition):
        for _ in range(120):
            if condition():
                return
            QTest.qWait(20)
        self.fail("Preflight did not finish")

    def test_live_action_requires_verified_r4_and_positive_probe(self):
        import furros_dl_live as live
        with patch.object(gui, "WINDOWS", True), patch.object(live, "supported", return_value=True) as probe:
            identity = local.LocalImage("furros-offline-1.0-beta.4.3.2.1-x86_64.iso", live.SHA, live.SIZE)
            args = SimpleNamespace(lang="en", preview=True, demo=False, repo="local-qa")
            win = local_ui.LocalWindow(args, identity)
            win.show()
            self.wait_for(lambda: "local" in win.pages)
            self.assertFalse(hasattr(win.pages["local"], "no_usb"))
            done = win.pages["done"]
            done.check_live(live.SIZE)
            self.wait_for(lambda: done.live_check is None)
            probe.assert_called_once_with(live.SIZE)
            self.assertTrue(done.install_here.isHidden())
            win.iso = "C:/Downloads/image.iso"
            win.iso_sha256 = "f" * 64
            win.show_page("done")
            self.assertTrue(done.install_here.isHidden())
            win.iso_sha256 = live.SHA
            done.update_live()
            self.assertTrue(done.install_here.isVisible())
            self.app.processEvents()
            self.assertLess(done.install_here.y(), done.usb.y())
            with (patch.object(gui.QMessageBox, "question") as question,
                  patch.object(live.layout, "inspect") as inspect,
                  patch.object(live, "DIRECT", True),
                  patch.object(live, "launch", side_effect=[410, 1223]) as launch):
                done.install_here.click()
                page = win.pages["live"]
                self.assertIs(win.current, page)
                self.assertTrue(page.go.isEnabled())
                self.assertTrue(page.consent.isHidden())
                launch.assert_not_called()
                page.go.click()
                self.wait_for(lambda: page.job is None)
                launch.assert_called_once_with(win.iso, "en", action="--stage-live")
                self.assertFalse(page.go.isEnabled())
                self.assertTrue(page.restart)
                page.consent.click()
                page.go.click()
                self.wait_for(lambda: page.job is None)
                launch.assert_called_with(win.iso, "en", action="--restart-live")
                self.assertFalse(page.go.isEnabled())
                page.back.click()
                self.assertIs(win.current, done)
                question.assert_not_called()
                inspect.assert_not_called()
            done.enter(written=True)
            self.assertTrue(done.install_here.isHidden())
            done.enter()
            probe.return_value = False
            done.check_live(live.SIZE)
            self.wait_for(lambda: done.live_check is None)
            self.assertTrue(done.install_here.isHidden())
            self.assertTrue(done.usb.isVisible())
            win.close()

    def test_compatibility_is_available_before_download_and_does_not_gate_usb(self):
        with patch.object(gui, "WINDOWS", True):
            args = SimpleNamespace(lang=None, no_intro=True, preview=False, demo=False, repo="mock", sha256=None)
            ordinary = gui.Window(args)
            with patch.object(ordinary, "find_build"):
                ordinary.show()
                ordinary.choose_lang("en")
                setup = ordinary.pages["setup"]
                sample = model()
                sample.update(secure_boot=True, hibernation=True, fast_startup=False)
                done = ordinary.pages["done"]
                ordinary.iso = "test.iso"
                ordinary.iso_sha256 = "verified"
                with patch.object(qa, "probe", side_effect=lambda size: qa.assess(sample, size)) as probe:
                    setup.compatibility.click()
                    dialog = ordinary.compatibility_dialog
                    self.assertFalse(dialog.isModal())
                    self.wait_for(lambda: dialog.worker is None)
                    probe.assert_called_once_with(None)
                    self.assertIn("Secure Boot is enabled", dialog.details.toPlainText())
                    self.assertIn("Windows disk partitions", dialog.details.toPlainText())
                    dialog.update_size(ISO)
                    self.wait_for(lambda: dialog.worker is None)
                    self.assertEqual(probe.call_args.args, (ISO,))
                    ordinary.show_page("done")
                    self.assertTrue(done.usb.isVisible())
                    self.assertTrue(done.usb.isEnabled())
                    self.assertTrue(dialog.isVisible())
            ordinary.close()

    def test_no_gap_is_information_not_a_live_boot_failure(self):
        sample = model()
        sample["disks"][0]["largest_free"] = 24 * G - 1
        report = qa.assess(sample, ISO)
        self.assertEqual(next(c.state for c in report.checks if c.key == "unallocated"), "fail")
        for lang in preflight_ui.LANG_INDEX:
            html = preflight_ui.report_html(report, lang)
            self.assertIn(preflight_ui.translation(preflight_ui.TEXT, "plan_later", lang), html)
            self.assertNotIn(preflight_ui.STATUS_COLOR["fail"], html)

    def test_four_languages_and_small_dialog_show_results_without_a_launch_action(self):
        host = QWidget()
        host.show()
        for lang in preflight_ui.LANG_INDEX:
            with self.subTest(lang=lang), patch.object(qa, "probe", return_value=qa.assess(model(), ISO)) as read:
                dialog = preflight_ui.NoUsbDialog(host, lang, ISO)
                dialog.resize(420, 400)
                dialog.show()
                try:
                    self.wait_for(lambda: dialog.worker is None)
                    read.assert_called_once_with(ISO)
                    self.assertEqual(dialog.summary.text(), dialog.t("supported"))
                    self.assertEqual(dialog.boundary.text(), dialog.t("experiment"))
                    self.assertGreater(dialog.details.verticalScrollBar().maximum(), 0)
                    self.assertLessEqual(dialog.width(), 430)
                    self.assertLessEqual(dialog.height(), 410)
                    self.assertEqual(dialog.findChildren(preflight_ui.QPushButton)[-2].text(), dialog.t("retry"))
                finally:
                    dialog.close()
        host.close()

    def test_missing_data_and_known_failure_have_different_summaries(self):
        host = QWidget()
        with patch.object(qa, "probe", return_value=qa.assess({}, ISO)) as read:
            dialog = preflight_ui.NoUsbDialog(host, "en", ISO)
            self.wait_for(lambda: dialog.worker is None)
            self.assertEqual(dialog.summary.text(), dialog.t("unfinished"))
            self.assertIn("Windows did not report the free space on the EFI partition", dialog.details.toPlainText())
            sample = model()
            sample.update(elevated=False, encryption=None, denied=["encryption"])
            read.return_value = qa.assess(sample, ISO)
            dialog.retry.click()
            self.wait_for(lambda: dialog.worker is None)
            self.assertEqual(dialog.summary.text(), dialog.t("unfinished"))
            self.assertIn(dialog.t("access_denied"), dialog.boundary.text())
            sample["secure_boot"] = True
            read.return_value = qa.assess(sample, ISO)
            dialog.retry.click()
            self.wait_for(lambda: dialog.worker is None)
            self.assertEqual(dialog.summary.text(), dialog.t("blocked"))
            self.assertIn("Secure Boot is enabled", dialog.details.toPlainText())
            dialog.close()


if __name__ == "__main__":
    unittest.main()
