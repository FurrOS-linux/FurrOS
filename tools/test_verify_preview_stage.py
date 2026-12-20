import hashlib
from pathlib import Path
import tempfile
from unittest import TestCase
from unittest.mock import patch

import verify_preview_stage as stage


class LocalStage(TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        self.payload = self.directory / stage.pub.MIGRATION
        self.payload.write_bytes(b"#!/bin/bash\nexit 0\n")
        self.sum = self.directory / (self.payload.name + ".sha256")
        self.digest = hashlib.sha256(self.payload.read_bytes()).hexdigest()
        self.sum.write_text(f"{self.digest}  {self.payload.name}\n", encoding="ascii")
        (self.directory / (self.payload.name + ".sig")).write_bytes(b"signature")

    def check(self, limit=1024):
        stage.check_program(self.directory, self.payload.name, limit)

    def test_program_bytes_and_signature_checked_together(self):
        with patch.object(stage.pub, "verify") as verify:
            self.check()
            verify.assert_called_once_with(self.payload.read_bytes(), b"signature")

    def test_changed_program_wrong_filename_and_limit(self):
        with self.assertRaisesRegex(ValueError, "Oversize"):
            self.check(1)
        self.sum.write_text(f"{self.digest}  different.sh\n", encoding="ascii")
        with self.assertRaisesRegex(ValueError, "Checksum"):
            self.check()
        self.payload.write_bytes(b"changed")
        self.sum.write_text(f"{self.digest}  {self.payload.name}\n", encoding="ascii")
        with self.assertRaisesRegex(ValueError, "Checksum"):
            self.check()

    def test_reject_empty_file_directory_and_symlink(self):
        p = self.directory / "extra"
        p.touch()
        with self.assertRaises(ValueError):
            stage.inventory(self.directory)
        p.unlink()
        p.mkdir()
        with self.assertRaises(ValueError):
            stage.inventory(self.directory)
        p.rmdir()
        try:
            p.symlink_to(self.payload)
        except OSError:
            self.skipTest("Symlinks not available on this filesystem")
        with self.assertRaises(ValueError):
            stage.inventory(self.directory)

    def test_missing_images_fail_before_gpg(self):
        with patch.object(stage.pub, "verify") as verify, self.assertRaisesRegex(ValueError, "No parts"):
            stage.verify_stage(self.directory)
        verify.assert_not_called()

    def test_changed_image_pins_rejected_before_streaming(self):
        with patch.object(stage.pub, "validate_inventory"), patch.object(stage, "check_program"), \
                patch.object(stage.stage_preview, "image_pins", return_value={"tag": "unexpected"}), \
                self.assertRaisesRegex(ValueError, "downloader pins"):
            stage.verify_stage(self.directory)
