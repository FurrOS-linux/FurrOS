"""One-click Live must keep the selected image through staging and restart."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_live as live


@unittest.skipUnless(sys.platform == "win32", "Windows file attributes")
class Editions(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.dest, self.efi = root / "dest", root / "efi"
        self.full, self.lite = root / "full.iso", root / "lite.iso"
        self.full.write_bytes(b"offline")
        self.lite.write_bytes(b"lite")
        self.header = root / "loader"
        self.guid = "00000000-1111-2222-3333-444444444444"
        self.header.write_bytes(b"copytoram=y furros_keep_windows=$fid " + live.MARKER)
        self.enterContext(patch.multiple(live, HEADER=self.header, DEST=self.dest,
            HEADER_SHA=live.digest(self.header), DIRECT=True, SIZE=7, LITE_SIZE=4,
            SHA=live.digest(self.full), LITE_SHA=live.digest(self.lite)))
        self.enterContext(patch.object(live, "target", return_value=(self.guid, self.efi)))
        self.enterContext(patch.object(live.layout, "allowed", return_value=True))
        self.enterContext(patch.object(live.checks, "probe", return_value=None))
        self.restart = self.enterContext(patch.object(live, "direct"))

    def invoke(self, path, action="--stage-live"):
        return live.desktop_boot(path, path.stat().st_size, self.guid, self.efi, "en", action)

    def test_change_edition_and_reuse(self):
        for path in [self.full, self.lite, self.lite, self.full]:
            self.assertEqual(self.invoke(path), 410)
            self.assertEqual((self.dest / "live.iso").read_bytes(), path.read_bytes())
            self.assertNotIn(b"furros_resize", (self.efi / "live.efi").read_bytes())
            self.restart.assert_not_called()
            self.assertEqual(self.invoke(path, "--restart-live"), 411)
            self.restart.assert_called_once_with(self.guid, self.efi, path.stat().st_size)
            self.restart.reset_mock()

    def test_wrong_edition_and_corrupt_image_cannot_restart(self):
        self.assertEqual(self.invoke(self.full), 410)
        self.assertEqual(self.invoke(self.lite, "--restart-live"), 2)
        (self.dest / "live.iso").write_bytes(b"xxxxxxx")
        self.assertEqual(self.invoke(self.full, "--restart-live"), 2)
        with self.assertRaises(ValueError):
            self.invoke(self.lite)
        self.restart.assert_not_called()
        self.assertEqual((self.dest / "live.iso").read_bytes(), b"xxxxxxx")

    def test_combined_bundle_stages_both_channels(self):
        preview = self.full.with_name("preview.iso")
        preview.write_bytes(b"preview iso")
        preview_sha = live.digest(preview)
        ubuntu_header = self.full.with_name("ubuntu.efi")
        ubuntu_header.write_bytes(b"Ubuntu " + live.MARKER)
        with patch.multiple(live, COMBINED=True, PINS={11: (preview_sha, "ubuntu")},
                            TEMPLATES={"ubuntu": live.digest(ubuntu_header)}, __file__=str(self.full)):
            self.assertTrue(live.recognized(preview_sha))
            self.assertTrue(live.recognized(live.LITE_SHA))
            for path, template in [(self.full, b"copytoram"), (preview, b"Ubuntu"), (self.lite, b"copytoram")]:
                self.assertEqual(self.invoke(path), 410)
                self.assertTrue((self.efi / "live.efi").read_bytes().startswith(template))
                self.assertEqual(self.invoke(path, "--restart-live"), 411)
