from pathlib import Path
import hashlib
import json
import tempfile
import unittest
from unittest.mock import patch

import stage_arch_47 as stage


class StageArchMedia(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.source = self.home / "images"
        self.source.mkdir()
        self.out = self.home / "result"
        self.enterContext(patch.object(stage.bundle, "MIN_LENGTH", 65536))
        self.keys = self.enterContext(patch.object(stage.candidate, "check_keys",
                                                   return_value={"iso": b"test certificate"}))
        self.verify = self.enterContext(patch.object(stage.downloads, "table", return_value="links"))
        for index, name in enumerate(stage.candidate.IMAGES):
            data = bytes([index]) * (128 + index * 8) * 1024
            (self.source / name).write_bytes(data)
            (self.source / (name + ".sha256")).write_text(f"{hashlib.sha256(data).hexdigest()}  {name}\n")
            (self.source / (name + ".sig")).write_bytes(b"test signature")
        self.name = stage.candidate.IMAGES[0]

    def test_split_and_whole_images_produce_the_same_manifest(self):
        result = stage.prepare(self.source, self.out)
        self.verify.assert_called_once()
        self.assertEqual(self.verify.call_args.args[1], stage.candidate.VERSION)
        self.assertEqual(self.verify.call_args.kwargs, {"preview": False})
        self.assertEqual(set(result), {"tag", *stage.candidate.IMAGES})
        self.assertEqual(result["tag"], "v1.0-beta.4.7-rc2")
        pins = self.out / "images-1.0-beta.4.7-rc2.json"
        self.assertEqual(json.loads(pins.read_text()), result)
        self.assertEqual(result, stage.bundle.measure(self.source, stage.candidate.VERSION))
        assets = self.out / "assets"
        self.assertEqual(len(list(assets.iterdir())), 6)
        for name in stage.candidate.IMAGES:
            self.assertEqual((assets / (name + ".part1")).read_bytes(), (self.source / name).read_bytes())
        other = self.home / "other"
        self.assertEqual(stage.prepare(assets, other, split=True), result)
        self.assertEqual(self.verify.call_count, 2)
        self.assertEqual((self.out / "SHA256SUMS").read_bytes(), (other / "SHA256SUMS").read_bytes())
        for line in (self.out / "SHA256SUMS").read_text().splitlines():
            checksum, path = line.split("  ")
            self.assertEqual(checksum, hashlib.sha256((self.out / path).read_bytes()).hexdigest())

    def test_signature_failure_discards_every_output(self):
        self.verify.side_effect = ValueError("untrusted signature")
        with self.assertRaisesRegex(ValueError, "untrusted signature"):
            stage.prepare(self.source, self.out)
        self.assertEqual(list(self.home.iterdir()), [self.source])

    def test_unsigned_and_mixed_archives_fail_before_copy(self):
        extra = self.source / "furros-ubuntu.iso"
        extra.write_bytes(b"extra")
        with self.assertRaises(ValueError):
            stage.prepare(self.source, self.out)
        extra.unlink()
        (self.source / (self.name + ".sig")).unlink()
        with self.assertRaises(ValueError):
            stage.prepare(self.source, self.out)
        self.keys.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_wrong_bytes_leave_no_stage(self):
        (self.source / self.name).write_bytes(b"a" * (128 * 1024))
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            stage.prepare(self.source, self.out)
        self.verify.assert_not_called()
        self.assertFalse(self.out.exists())

    def test_ambiguous_length_and_incomplete_parts(self):
        other = stage.candidate.IMAGES[1]
        data = (self.source / self.name).read_bytes()
        (self.source / other).write_bytes(data)
        (self.source / (other + ".sha256")).write_text(f"{hashlib.sha256(data).hexdigest()}  {other}\n")
        with self.assertRaisesRegex(ValueError, "unique"):
            stage.prepare(self.source, self.out)
        self.assertFalse(self.out.exists())
        for image in stage.candidate.IMAGES:
            (self.source / image).rename(self.source / (image + ".part1"))
        (self.source / (other + ".part3")).write_bytes(data)
        with self.assertRaisesRegex(ValueError, "Missing parts"):
            stage.prepare(self.source, self.out, split=True)
        self.assertFalse(self.out.exists())

    def test_cannot_replace_existing_or_write_under_the_checkout(self):
        self.out.mkdir()
        for path in (self.out, self.source / "assets", stage.candidate.HERE / "result"):
            with self.assertRaisesRegex(ValueError, "new directory"):
                stage.prepare(self.source, path)
        self.keys.assert_not_called()

    def test_unexpected_and_inactive_signing_keys(self):
        fake = "F" * 40
        for state, fingerprint in [("r", stage.candidate.KEYS["package"]),
                                   ("e", stage.candidate.KEYS["package"]), ("-", fake)]:
            listing = f"pub:{state}:\nfpr:::::::::{fingerprint}:\n".encode()
            with patch.object(stage.subprocess, "check_output", return_value=listing):
                with self.assertRaisesRegex(ValueError, "signing certificate"):
                    self.keys_original()

    keys_original = staticmethod(stage.candidate.check_keys)
