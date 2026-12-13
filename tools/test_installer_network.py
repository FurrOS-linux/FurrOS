"""Network gating tests for the Live installer."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
import mirrors


class NetworkTests(unittest.TestCase):
    def test_checks_enabled_mirrors_without_modifying_them(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "mirrorlist"
            original = "# Server = https://off/$repo\nServer = https://one/$repo\nServer = https://two/$repo\n"
            path.write_text(original)
            with patch.object(mirrors, "probe", return_value=None) as probe:
                self.assertFalse(mirrors.check_connection(path))
                self.assertEqual(probe.call_count, 2)
            with patch.object(mirrors, "probe", side_effect=lambda url, _: 0.1 if "two" in url else None):
                self.assertTrue(mirrors.check_connection(path))
            self.assertEqual(path.read_text(), original)

    def test_lite_requires_network_offline_does_not(self):
        try:
            import furros_installer as ui
        except ModuleNotFoundError as e:
            if e.name == "PySide6":
                self.skipTest("PySide6 not installed")
            raise
        app = ui.QApplication.instance() or ui.QApplication([])
        with patch.object(ui, "has_offline_packages", return_value=False):
            win = ui.Installer()
            win.show()
            page = win.pages[2]
            win.max_seen = 9
            with (patch.object(ui, "DRY", False), patch.object(win, "refresh_disks"),
                  patch.object(page, "check_gpu"), patch.object(page.network.worker, "run") as run):
                win.go(2)
                page.set("disk", "ok", "OK")
                key = run.call_args.args[0]
                self.assertFalse(win.next.isEnabled())
                page.network.result(key, False)
                self.assertEqual(page.state["net"], "bad")
                self.assertIn("Offline", page.rows["net"][1].text())
                app.processEvents()
                actions = page.network.actions
                for btn in actions.findChildren(ui.QPushButton):
                    shadow = btn.graphicsEffect().offset().toPoint()
                    self.assertTrue(actions.rect().contains(btn.geometry().translated(shadow)))
                self.assertFalse(win.step_btns[3].isEnabled())
                win.go(3)
                self.assertEqual(win.index, 2)
                page.network.retry.click()
                page.network.result(run.call_args.args[0], True)
                page.network.result(key, False)
                self.assertTrue(win.next.isEnabled())
                with patch.object(ui, "has_offline_packages", return_value=True):
                    page.enter()
                    page.set("disk", "ok", "OK")
                    self.assertTrue(page.valid())
                    self.assertEqual(run.call_count, 2)
                with patch.object(win.pages[4], "valid", return_value=True):
                    win.summary.confirm.blockSignals(True)
                    win.summary.confirm.setChecked(True)
                    win.plan["offline"] = False
                    self.assertFalse(win.summary.valid())
                    win.summary.network.result("0", True)
                    self.assertTrue(win.summary.valid())
                    win.summary.network.result("0", False)
                    self.assertFalse(win.summary.valid())
                    win.plan["offline"] = True
                    self.assertTrue(win.summary.valid())
            win.close()
            app.processEvents()


if __name__ == "__main__":
    unittest.main()
