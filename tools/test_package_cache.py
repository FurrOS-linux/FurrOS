import hashlib
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))

import backend


class PackageCacheTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        directory = Path(temporary.name)
        self.offline = directory / "offline"
        self.cache = directory / "cache"
        self.cache.mkdir()
        self.name = "base-1-1-any.pkg.tar.zst"
        self.valid = b"signed package archive"
        self.corrupt = b"!" * len(self.valid)
        self.checksum = hashlib.sha256(self.valid).hexdigest()
        self.archive = self.cache / self.name
        self.signature = self.cache / (self.name + ".sig")

    def prepare(self):
        with patch.object(backend, "OFFLINE_REPO", self.offline), patch.object(
            backend, "package_manifest", return_value={self.name: self.checksum}
        ):
            backend.prepare_package_cache(["pacman"], ["base"], self.cache)

    def test_bad_cache_file_is_removed_before_online_download(self):
        self.archive.write_bytes(self.corrupt)
        self.signature.write_bytes(b"old signature")
        incomplete = self.cache / "other-1-1-any.pkg.tar.zst.part"
        incomplete.write_bytes(b"saved transfer")

        self.prepare()

        self.assertFalse(self.archive.exists())
        self.assertFalse(self.signature.exists())
        self.assertEqual(incomplete.read_bytes(), b"saved transfer")

    def test_bad_cache_file_is_replaced_with_matching_offline_archive(self):
        self.offline.mkdir()
        source = self.offline / self.name
        source.write_bytes(self.valid)
        source.with_name(source.name + ".sig").write_bytes(b"offline signature")
        self.archive.write_bytes(self.corrupt)
        self.signature.write_bytes(b"old signature")

        self.prepare()

        self.assertEqual(self.archive.readlink(), source)
        self.assertEqual(self.archive.read_bytes(), self.valid)
        self.assertEqual(self.signature.read_bytes(), b"offline signature")

    def test_valid_cached_archive_is_kept(self):
        self.offline.mkdir()
        (self.offline / self.name).write_bytes(self.corrupt)
        self.archive.write_bytes(self.valid)
        self.signature.write_bytes(b"valid local signature")

        self.prepare()

        self.assertFalse(self.archive.is_symlink())
        self.assertEqual(self.archive.read_bytes(), self.valid)
        self.assertEqual(self.signature.read_bytes(), b"valid local signature")

    def test_invalid_borrowed_archive_does_not_change_the_source(self):
        self.offline.mkdir()
        source = self.offline / self.name
        source.write_bytes(self.corrupt)
        source_sig = source.with_name(source.name + ".sig")
        source_sig.write_bytes(b"signature")
        self.archive.symlink_to(source)
        self.signature.symlink_to(source_sig)

        self.prepare()

        self.assertFalse(self.archive.is_symlink())
        self.assertFalse(self.signature.is_symlink())
        self.assertEqual(source.read_bytes(), self.corrupt)
        self.assertEqual(source_sig.read_bytes(), b"signature")


if __name__ == "__main__":
    unittest.main()
