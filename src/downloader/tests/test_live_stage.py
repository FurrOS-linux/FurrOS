from pathlib import Path
import hashlib
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_live as live


class LiveStageTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.iso = root / "input.iso"
        self.iso.write_bytes(b"fixture")
        self.dest, self.efi = root / "FurrOS", root / "FurrOS-Live"
        for key, value in (("SIZE", 7), ("SHA", hashlib.sha256(b"fixture").hexdigest())):
            change = patch.object(live, key, value)
            change.start()
            self.addCleanup(change.stop)

    def stage(self):
        live.stage(self.iso, self.dest, self.efi, "01234567-89ab-cdef-0123-456789abcdef")

    def test_create_distinct_files(self):
        with patch.object(live, "live_efi", return_value=b"test EFI"):
            self.stage()
        self.assertEqual((self.dest / "live.iso").read_bytes(), self.iso.read_bytes())
        self.assertEqual((self.efi / "live.efi").read_bytes(), b"test EFI")

    def test_previous_r4_only_permits_replacement_of_a_verified_pair(self):
        self.dest.mkdir()
        self.efi.mkdir()
        image = self.dest / "live.iso"
        image.write_bytes(b"old")
        loader = self.efi / "live.efi"
        loader.write_bytes(b"efi")
        sha = hashlib.sha256(b"old").hexdigest()
        with (patch.object(live, "PREVIOUS_R4", {3: sha}),
              patch.object(live, "COMBINED", True),
              patch.object(live, "HEADER", loader),
              patch.object(live, "live_efi", return_value=b"efi"),
              patch.object(live, "single", side_effect=lambda folder, name: folder / name)):
            self.assertTrue(live.candidate(self.dest))
            self.assertFalse(live.recognized(sha))
            self.assertEqual(live.verify_pair(self.dest, self.efi, "guid"), sha)
            with self.assertRaises(ValueError):
                live.verify_pair(self.dest, self.efi, "guid", current=True)
            loader.write_bytes(b"bad")
            with self.assertRaises(ValueError):
                live.verify_pair(self.dest, self.efi, "guid")
            loader.write_bytes(b"efi")
            image.write_bytes(b"bad")
            with self.assertRaises(ValueError):
                live.verify_pair(self.dest, self.efi, "guid")

    def test_existing_folders_are_never_replaced(self):
        for folder in (self.efi, self.dest):
            folder.mkdir()
            existing = folder / "existing"
            existing.write_bytes(b"keep")
            with self.assertRaises(FileExistsError):
                self.stage()
            self.assertEqual(existing.read_bytes(), b"keep")
            existing.unlink()
            folder.rmdir()
            self.assertFalse(self.dest.exists())

    def test_corrupt_or_truncated_image_leaves_no_files(self):
        for body in (b"short", b"changed", b"fixture+"):
            self.iso.write_bytes(body)
            with self.assertRaises(ValueError):
                self.stage()
            self.assertFalse(self.dest.exists())
            self.assertFalse(self.efi.exists())
            self.assertEqual(self.iso.read_bytes(), body)

    def test_failed_efi_readback_cleans_up(self):
        with patch.object(live, "live_efi", return_value=b"test EFI"), \
                patch.object(live, "digest", side_effect=[live.SHA, "invalid"]), self.assertRaises(ValueError):
            self.stage()
        self.assertFalse(self.dest.exists())
        self.assertFalse(self.efi.exists())

    def test_incomplete_restore_preserves_previous_files_and_restores_other_folder(self):
        for folder, name in ((self.dest, "live.iso"), (self.efi, "live.efi")):
            folder.mkdir()
            (folder / name).write_bytes(b"previous")
        with (patch.object(live, "DIRECT", True), patch.object(live, "DEST", self.dest),
              patch.object(live, "verify_pair"), self.assertRaises(live.RecoveryIncomplete)):
            with live.previous(self.efi, "guid", "en", confirmed=True):
                self.efi.mkdir()
                (self.efi / "unknown").write_bytes(b"untouched")
                raise ValueError("Preparation failed")
        self.assertEqual((self.efi / "unknown").read_bytes(), b"untouched")
        previous, = self.efi.parent.glob(self.efi.name + ".previous-*")
        self.assertEqual((previous / "live.efi").read_bytes(), b"previous")
        self.assertEqual((self.dest / "live.iso").read_bytes(), b"previous")

    def test_missing_header_and_wrong_size_skip_inventory(self):
        with patch.object(live.sys, "frozen", True, create=True), patch.object(live, "HEADER", self.efi), \
                patch.object(live.checks, "probe") as probe:
            self.assertFalse(live.supported(7))
            self.assertFalse(live.supported(8))
            probe.assert_not_called()
