import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock, patch

from PySide6.QtWidgets import QApplication

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
import furros_installer as installer


GIB = 1024 ** 3


class DiskPreviewTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication([])

    def setUp(self):
        for name, value in (("DRY", True), ("LANG", "en")):
            setting = patch.object(installer, name, value)
            setting.start()
            self.addCleanup(setting.stop)
        self.disk = installer.scan_disks().disks[0]
        self.plan = {"disk": self.disk["path"], "_uefi": True}
        self.page = installer.DiskPage(SimpleNamespace(plan=self.plan, disks=[self.disk], disk_probe=Mock()))
        self.addCleanup(self.page.close)
        next(button for button in self.page.mode_group.buttons()
             if button.property("code") == "alongside").setChecked(True)

    def test_bios_shows_both_boot_partitions(self):
        self.plan["_uefi"] = False
        next(button for button in self.page.mode_group.buttons()
             if button.property("code") == "whole").setChecked(True)
        self.page.enter()
        preview = self.page.layout_preview.text()
        self.assertIn("BIOS boot 1 MB", preview)
        self.assertIn("EFI 1 GB (FAT32)", preview)

    def test_existing_free_space_does_not_change_windows(self):
        self.page.enter()
        self.assertNotIn("shrink", self.plan)
        self.assertNotIn("Shrinking the Windows partition", self.page.layout_preview.text())
        self.assertIn("EFI partition", self.page.layout_preview.text())

    def test_shrink_preview_uses_planned_space_and_escapes_the_disk_label(self):
        self.disk["free"] = 0
        self.disk["shrink"][0]["label"] = "<Windows>"
        self.page.enter()
        self.assertEqual(self.plan["shrink"]["bytes"], 40 * GIB)
        self.assertIn("40.0 GB", self.page.layout_preview.text())
        self.assertIn("Shrinking the Windows partition", self.page.layout_preview.text())
        self.assertIn("&lt;Windows&gt;", self.page.shrink_text.text())
        next(button for button in self.page.fs_group.buttons()
             if button.property("code") == "ext4").setChecked(True)
        self.page.sync()
        self.assertIn("/boot 1.0 GB", self.page.layout_preview.text())
        self.assertIn("39.0 GB", self.page.layout_preview.text())

    def test_refresh_rechecks_the_maximum_for_the_same_windows_partition(self):
        self.disk["free"] = 0
        self.page.enter()
        self.page.shrink_gb.setValue(60)
        self.disk["shrink"][0]["min"] = 100 * GIB
        self.page.sync()
        self.assertEqual(self.plan["shrink"]["bytes"], 25 * GIB)
        self.assertIn("25.0 GB", self.page.layout_preview.text())


if __name__ == "__main__":
    unittest.main()
