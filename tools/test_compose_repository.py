import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from compose_repository import copy_pair, replacements


class ComponentUpdates(unittest.TestCase):
    def test_only_requested_package_changes(self):
        old = {"one": ("1", "a"), "two": ("2", "b")}
        new = replacements(old, {"one": ("2", "c")})
        self.assertEqual(new, {"one": ("2", "c"), "two": ("2", "b")})
        self.assertEqual(old["one"], ("1", "a"))

    def test_requires_existing_package_and_version_change(self):
        old = {"one": ("1", "a")}
        for changes in ({}, {"one": ("1", "b")}, {"other": ("2", "c")}):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                replacements(old, changes)

    def test_pair_requires_signature_and_never_overwrites(self):
        with tempfile.TemporaryDirectory() as tmp:
            package = Path(tmp) / "one-1-1-any.pkg.tar.zst"
            package.write_bytes(b"archive")
            dest = Path(tmp) / "out"
            dest.mkdir()
            with self.assertRaises(ValueError):
                copy_pair(package, dest)
            self.assertEqual(list(dest.iterdir()), [])
            package.with_name(package.name + ".sig").write_bytes(b"signature")
            copy_pair(package, dest)
            with self.assertRaises(FileExistsError):
                copy_pair(package, dest)
            self.assertEqual((dest / package.name).read_bytes(), b"archive")
