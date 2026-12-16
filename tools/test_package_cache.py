import hashlib
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/furros_data"))

import installer_cli as planner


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

    def inspect(self):
        return planner.call("--check-cache", dict(directory=str(self.cache), offline=str(self.offline),
                                                   files={self.name: self.checksum}))

    def test_corrupt_archive_needs_download(self):
        self.archive.write_bytes(self.corrupt)
        self.assertEqual(self.inspect(), dict(invalid=[self.name], reuse=[]))
        self.assertEqual(self.archive.read_bytes(), self.corrupt)

    def test_valid_iso_can_replace_corrupt_cache(self):
        self.offline.mkdir()
        (self.offline / self.name).write_bytes(self.valid)
        self.archive.write_bytes(self.corrupt)
        self.assertEqual(self.inspect(), dict(invalid=[self.name], reuse=[self.name]))

    def test_valid_cache_does_not_depend_on_the_iso(self):
        self.offline.mkdir()
        (self.offline / self.name).write_bytes(self.corrupt)
        self.archive.write_bytes(self.valid)
        self.assertEqual(self.inspect(), dict(invalid=[], reuse=[]))

    def test_invalid_archive_path_is_rejected(self):
        self.name = "../base-1-1-any.pkg.tar.zst"
        with self.assertRaises(planner.PlanningError):
            self.inspect()
