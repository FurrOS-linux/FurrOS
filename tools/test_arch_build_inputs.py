from hashlib import sha256
from io import BytesIO
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import arch_build_inputs as arch


class Inputs(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.src = self.work / "input.tar"
        self.dest = self.work / "output"
        self.dest.mkdir()
        self.pins = {"furros.db": sha256(b"database").hexdigest()}

    def write(self, names, symlink=False):
        with tarfile.open(self.src, "w") as archive:
            for name in names:
                item = tarfile.TarInfo(name)
                if symlink:
                    item.type = tarfile.SYMTYPE
                    item.linkname = "../outside"
                else:
                    item.size = len(b"database")
                archive.addfile(item, BytesIO(b"database"))

    def test_exact_bytes_only(self):
        self.write(["./furros.db"])
        arch.unpack(self.src, self.dest, self.pins)
        self.assertEqual((self.dest / "furros.db").read_bytes(), b"database")

    def test_unsafe_incomplete_and_duplicate_archives(self):
        for names, link in [([], False), (["../outside"], False), (["furros.db"], True),
                            (["furros.db", "./furros.db"], False)]:
            with self.subTest(names=names), self.assertRaises(ValueError):
                self.write(names, link)
                arch.unpack(self.src, self.dest, self.pins)
        self.assertFalse((self.work / "outside").exists())

    def test_modified_bytes_rejected(self):
        self.write(["furros.db"])
        with self.assertRaisesRegex(ValueError, "digest"):
            arch.unpack(self.src, self.dest, {"furros.db": "0" * 64})

    def test_no_unsigned_fallback_for_release_builds(self):
        for edition in ("lite", "offline"):
            dest = self.work / edition
            with patch.object(arch.subprocess, "run") as curl:
                curl.return_value.returncode = 22
                with self.assertRaisesRegex(RuntimeError, "verified copy"):
                    arch.prepare(edition, dest)
                self.assertEqual(curl.call_count, 4)
                for call in curl.call_args_list:
                    self.assertIn(f"/{arch.feeds.channel.preview_tag()}/", call.args[0][-3])
            self.assertFalse(dest.exists())

    def test_drivers_use_the_same_candidate_as_the_iso(self):
        with patch.object(arch.subprocess, "run") as curl:
            curl.return_value.returncode = 22
            with self.assertRaisesRegex(RuntimeError, "verified copy"):
                arch.prepare("drivers", self.work / "drivers")
            sources = [call.args[0][-3].rsplit("/", 1)[0] for call in curl.call_args_list]
            self.assertEqual(sources, arch.feeds.channel.urls("arch"))

    def test_checked_in_manifests(self):
        expected = arch.feeds.expected_assets(arch.feeds.channel.preview_tag())
        self.assertEqual(len([n for n in expected if n.endswith(".tar")]), 2)
        self.assertEqual(len(arch.drivers(expected)), 3)
        self.assertEqual(len(expected), 43)
