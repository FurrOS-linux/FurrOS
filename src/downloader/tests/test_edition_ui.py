import importlib.util
import os
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")


@unittest.skipUnless(importlib.util.find_spec("PySide6"), "requires Qt")
class EditionTests(unittest.TestCase):
    def setUp(self):
        import furros_downloader_gui as gui

        self.gui = gui
        self.app = gui.QApplication.instance() or gui.QApplication([])
        self.win = SimpleNamespace(args=SimpleNamespace(demo=False, sha256=None),
                                   settings=Mock(), resume_on_open=False)
        self.win.settings.value.side_effect = lambda key, default, **kwargs: default
        self.page = gui.SetupPage(self.win)
        self.addCleanup(self.page.deleteLater)
        self.page.queue_scan = Mock()
        self.win.current = self.page
        self.win.pages = {"setup": self.page}
        self.build = gui.core.Build(dict(name="Test", tag_name="v1", assets=[
            dict(name=f"furros-{prefix}test.iso", size=size)
            for prefix, size in (("", 100), ("offline-", 200))
        ]), None)

    def discover(self, build):
        with patch.object(self.gui.QTimer, "singleShot"), patch.object(self.gui, "LANG", "en"):
            self.gui.Window._found(self.win, build)

    def test_default_and_toggle(self):
        self.discover(self.build)
        self.assertTrue(self.page.offline.isChecked())
        self.assertEqual(self.win.build.size, 200)
        self.assertIn("Lite", self.page.edition_hint.text())
        with patch.object(self.gui, "LANG", "en"):
            self.page.offline.click()
        self.assertIn("Internet required", self.page.edition_hint.text())
        self.assertEqual(self.win.build.size, 100)

    def test_saved_lite_and_explicit_checksum(self):
        self.win.settings.value.return_value = False
        self.win.settings.value.side_effect = None
        self.discover(self.build)
        self.assertFalse(self.win.build.offline)
        self.win.settings.value.return_value = True
        self.win.args.sha256 = "a" * 64
        self.discover(self.build)
        self.assertFalse(self.win.build.offline)
        self.assertTrue(self.page.offline.isHidden())

    def test_only_offline_does_not_offer_lite(self):
        build = self.build.select_variant(True)
        build.offline_only = True
        self.discover(build)
        self.assertTrue(self.page.offline.isHidden())
        self.assertNotIn("Lite", self.page.edition_hint.text())
        self.assertTrue(self.win.build.offline)
