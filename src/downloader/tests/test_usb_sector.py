"""The hybrid ISO stores partition offsets in 512-byte logical sectors."""

import importlib.util
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
import furros_dl_core as core


def drive(sector):
    return {"path": "/dev/sdz", "size": 8 << 30, "model": "Test",
            "maj:min": "65:144", "sector": sector, "number": 7}


class UsbSectorTests(unittest.TestCase):
    def test_linux_writers_share_the_verified_helper(self):
        helper = Path(__file__).resolve().parents[1] / "rust/linux-usb.sh"
        self.assertEqual(helper.read_text(encoding="utf-8"), core.USB_WRITE)
        self.assertIn("swapon --show=NAME --noheadings --raw", core.USB_WRITE)
        self.assertIn("match_disk", core.USB_WRITE)

    def test_other_media_with_same_model_and_size_is_rejected(self):
        before = dict(drive(512), sequence="122", serial="USB002")
        for changed in (dict(before, sequence="123"), dict(before, serial="USB004")):
            with patch.object(sys, "platform", "linux"), patch.object(core, "usb_disks", return_value=[changed]), \
                    patch.object(core.subprocess, "Popen") as writer, self.assertRaises(core.DLError):
                core.write_usb("unused.iso", before, expected_sha256="b" * 64)
            writer.assert_not_called()

    def test_logical_sector_determines_compatibility(self):
        for size in (512, "512"):
            core.require_usb_sector(dict(drive(size), physical=4096))
        for size in (None, 0, 2048, 4096, "4096", ""):
            with self.subTest(size=size), self.assertRaises(core.DLError):
                core.require_usb_sector(drive(size))

    def test_lsblk_uses_logical_sector_and_only_usb_disks(self):
        rows = [{"type": kind, "tran": trans, "log-sec": size, "phy-sec": 4096}
                for kind, trans, size in (("disk", "usb", 512), ("disk", "usb", 4096),
                                          ("disk", "sata", 512), ("part", "usb", 512))]
        with patch.object(sys, "platform", "linux"), \
                patch.object(core.subprocess, "run") as query:
            query.return_value.stdout = json.dumps({"blockdevices": rows})
            self.assertEqual([d["sector"] for d in core.usb_disks()], [512, 4096])
            self.assertIn("LOG-SEC", query.call_args.args[0][-1].split(","))

    def test_invalid_or_changed_sector_prevents_opening_image_and_writer(self):
        with patch.object(sys, "platform", "linux"), \
                patch.object(core, "usb_disks", return_value=[drive(4096)]) as scan, \
                patch.object(core.os.path, "getsize") as size, \
                patch.object(core.subprocess, "Popen") as writer:
            for sector in (None, 4096, 512):
                with self.subTest(sector=sector), self.assertRaises(core.DLError):
                    core.write_usb("unused.iso", drive(sector), expected_sha256="b" * 64)
            scan.assert_called_once_with()
            size.assert_not_called()
            writer.assert_not_called()

    @unittest.skipUnless(sys.platform == "win32", "Windows USB worker")
    def test_windows_checks_before_prompt_and_again_after_identity(self):
        import furros_dl_winusb as worker

        with patch.object(worker.ctypes, "windll") as win, \
                patch.object(worker, "confirm_identity", return_value=drive(4096)) as check, \
                patch.object(worker, "open_device") as device:
            win.shell32.IsUserAnAdmin.return_value = True
            with self.assertRaises(core.DLError):
                worker.run_elevated_writer("unused.iso", drive(4096), Mock(), "a" * 64)
            self.assertFalse(win.mock_calls)
            with self.assertRaises(core.DLError):
                worker.elevated_write("unused.iso", drive(512), "a" * 64, Mock())
            check.assert_called_once_with(drive(512))
            device.assert_not_called()

    @unittest.skipUnless(importlib.util.find_spec("PySide6"), "requires Qt")
    def test_switching_to_4kn_clears_confirmation_and_blocks_writing(self):
        import furros_downloader_gui as gui

        app = gui.QApplication.instance() or gui.QApplication([])
        win = SimpleNamespace(iso="unused.iso", page_frames={"usb": Mock()}, start_write=Mock())
        view = gui.UsbPage(win)
        self.addCleanup(view.deleteLater)
        with patch.object(gui.os.path, "getsize", return_value=2346663936):
            view.show_disks([drive(512), dict(drive(4096), path="/dev/sdy", number=8)])
            view.buttons[0].click()
            view.sure.click()
            self.assertTrue(view.go.isEnabled())
            view.buttons[1].click()
            app.processEvents()
            self.assertFalse(view.sure.isChecked())
            self.assertFalse(view.sure.isEnabled())
            self.assertFalse(view.go.isEnabled())
            self.assertIn("512", view.capacity.text())
            view.go.click()
            win.start_write.assert_not_called()
