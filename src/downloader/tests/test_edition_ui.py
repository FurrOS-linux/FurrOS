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

    def dual(self):
        release = self.build._release
        for suffix in ("sha256", "part1-of-2", "part2-of-2"):
            name = "furros-ubuntu-1-x86_64.iso.ubuntu." + suffix
            release["assets"].append(dict(name=name, state="uploaded", size=125,
                                          browser_download_url="https://example.invalid/" + name))
        return self.gui.core.Build(release, None)

    def test_select_base_and_retain_arch_lite(self):
        self.discover(self.dual())
        self.assertEqual(self.win.build.base, "ubuntu")
        self.assertEqual(self.win.build.size, 250)
        self.assertTrue(self.page.offline.isHidden())
        self.assertTrue(self.page.base_buttons["ubuntu"].isChecked())
        with patch.object(self.gui.QTimer, "singleShot"):
            self.page.base_buttons["arch"].click()
            self.assertEqual(self.win.build.size, 200)
            self.page.offline.click()
            self.page.base_buttons["ubuntu"].click()
            self.assertTrue(self.win.build.offline)
            self.page.base_buttons["arch"].click()
            self.assertEqual(self.win.build.size, 100)
            self.assertNotEqual(self.win.build.iso_name, self.win.ubuntu_build.iso_name)

    def test_incomplete_ubuntu_never_offered(self):
        release = self.dual()._release
        release["assets"].pop()
        self.discover(self.gui.core.Build(release, None))
        self.assertEqual(self.win.build.base, "arch")
        self.assertTrue(self.page.bases.isHidden())

    def test_explicit_digest_keeps_original_base(self):
        self.win.args.sha256 = "a" * 64
        self.discover(self.dual())
        self.assertTrue(self.page.bases.isHidden())
        self.assertEqual(self.win.build.base, "arch")

    def test_resume_arch_after_ubuntu_appears(self):
        self.win.resume_on_open = True
        self.win.settings.value.side_effect = lambda key, default, **kwargs: {
            "resumeTag": "v1", "resumeBase": "arch", "offline": False}.get(key, default)
        self.discover(self.dual())
        self.assertEqual(self.win.build.base, "arch")
        self.assertFalse(self.win.build.offline)
