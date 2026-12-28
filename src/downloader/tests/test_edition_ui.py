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

    def test_channel_popup_uses_dark_rows_and_visible_selection(self):
        gui = self.gui
        gui.apply_theme(self.app)
        self.assertTrue(self.app.testAttribute(gui.Qt.ApplicationAttribute.AA_DontUseNativeDialogs))
        picker = gui.ChannelPicker()
        self.addCleanup(picker.deleteLater)
        picker.addItems(["Stabil · 4.6", "Vorschau · 5.0"])
        picker.resize(340, picker.sizeHint().height())
        picker.show()
        self.addCleanup(picker.close)
        picker.showPopup()
        self.addCleanup(picker.hidePopup)
        self.app.processEvents()
        view = picker.view()
        image = view.viewport().grab().toImage()
        for i, selected in enumerate((True, False)):
            row = view.visualRect(picker.model().index(i, 0))
            self.assertTrue(view.viewport().rect().contains(row))
            scale = image.devicePixelRatio()
            color = image.pixelColor(round((row.right() - 15) * scale), round(row.center().y() * scale))
            self.assertEqual(color.lightness() > 130, selected)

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

    def test_channel_defaults(self):
        self.win.channel = "stable"
        self.discover(self.build)
        self.assertEqual(self.win.build.base, "arch")
        self.assertTrue(self.page.bases.isHidden())
        self.win.channel = "preview"
        self.discover(self.dual())
        self.assertEqual(self.win.build.base, "ubuntu")
        self.assertFalse(self.page.bases.isHidden())

    def test_combined_uses_promoted_release_without_retired_choice(self):
        self.win.args.combined = True
        self.win.channel = "stable"
        self.win.find_build = Mock()
        with patch.object(self.gui, "LANG", "en"):
            page = self.gui.SetupPage(self.win)
        self.addCleanup(page.deleteLater)
        self.assertEqual(page.channels.count(), 1)
        self.assertEqual(page.channels.currentData(), "stable")
        self.assertEqual(page.channels.currentText(), "Stable · 4.7")
        self.assertTrue(page.channels.isHidden())
        result = Mock()
        worker = self.gui.FindWorker(self.gui.core.REPO, None, None, channel="stable")
        worker.found.connect(result)
        with patch("furros_dl_preview.find_preview", return_value=self.build) as lookup:
            worker.run()
        lookup.assert_called_once_with("1.0-beta.4.7")
        result.assert_called_once_with(self.build)

    def test_unavailable_preview_allows_return_to_stable(self):
        self.win.args.combined = True
        self.win.channel = "stable"
        self.win.find_build = Mock()
        with patch("furros_dl_preview.bundled_channels",
                   return_value={"stable": "1.0-beta.4.6", "preview": "1.0-beta.4.7"}):
            page = self.gui.SetupPage(self.win)
        self.addCleanup(page.deleteLater)
        self.win.current = page
        self.win.build = self.build
        self.win.resume_on_open = True
        page.channels.setCurrentIndex(page.channels.findData("preview"))
        self.assertIsNone(self.win.build)
        self.assertFalse(self.win.resume_on_open)
        self.assertEqual(self.win.channel, "preview")
        page.loading_channel()
        page.channel_failed("Нет сборки", "Release unavailable", False)
        self.assertFalse(page.retry_release.isHidden())
        self.assertFalse(page.go.isEnabled())
        page.channels.setEnabled(True)
        page.channels.setCurrentIndex(page.channels.findData("stable"))
        self.assertEqual(self.win.channel, "stable")
        self.assertEqual(self.win.find_build.call_count, 2)
