"""Verify the exact kernel artifacts before signing or embedding them."""
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import cachyos_packages as kernels


class CachyPackageTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.out = self.root / "staging"
        self.out.mkdir()
        self.files = {}
        self.rows = {}
        version = kernels.version()
        digest = hashlib.sha256(kernels.recipe().read_bytes()).hexdigest()
        for name in kernels.PACKAGES:
            pkg = self.root / f"{name}-{version}-x86_64.pkg.tar.zst"
            pkg.write_bytes(name.encode())
            self.files[name] = pkg
            self.rows[name, ".PKGINFO"] = [f"pkgname = {name}", f"pkgbase = {kernels.KERNEL}",
                                           "arch = x86_64", f"pkgver = {version}"]
            self.rows[name, ".BUILDINFO"] = [f"pkgbuild_sha256sum = {digest}"]
        self.rows[kernels.HEADERS, ".PKGINFO"].append("depend = " + kernels.KERNEL)
        mock = patch.object(kernels, "metadata", side_effect=lambda p, m: self.rows[p.read_text(), m])
        mock.start()
        self.addCleanup(mock.stop)

    def test_exact_pair(self):
        kernels.stage(self.root, self.out)
        self.assertEqual({p.name for p in self.out.iterdir()}, kernels.expected_names())
        with self.assertRaises(FileExistsError):
            kernels.stage(self.root, self.out)

    def test_preexisting_headers_cannot_leave_a_partial_pair(self):
        old = self.out / self.files[kernels.HEADERS].name
        old.write_bytes(b"existing")
        with self.assertRaises(FileExistsError):
            kernels.stage(self.root, self.out)
        self.assertEqual(list(self.out.iterdir()), [old])
        self.assertEqual(old.read_bytes(), b"existing")

    def test_copy_failure_removes_only_new_files(self):
        existing = self.out / "furros.db"
        existing.write_bytes(b"existing")
        with patch.object(kernels.shutil, "copyfileobj", side_effect=[None, OSError("disk full")]):
            with self.assertRaisesRegex(OSError, "disk full"):
                kernels.stage(self.root, self.out)
        self.assertEqual(list(self.out.iterdir()), [existing])

    def test_wrong_recipe_and_ambiguous_metadata(self):
        for name in kernels.PACKAGES:
            for field, row in [(".PKGINFO", "arch = x86_64"), (".PKGINFO", "pkgname = linux"),
                               (".BUILDINFO", "pkgbuild_sha256sum = bad")]:
                with self.subTest(name=name, row=row):
                    self.rows[name, field].append(row)
                    with self.assertRaises(ValueError):
                        kernels.stage(self.root, self.out)
                    self.assertFalse(list(self.out.iterdir()))
                    self.rows[name, field].pop()
        self.rows[kernels.HEADERS, ".PKGINFO"].pop()
        with self.assertRaisesRegex(ValueError, "dependency"):
            kernels.validate(self.root)

    def test_missing_and_duplicate_headers(self):
        wrong = self.root / "linux-cachyos-headers-0.1-1-x86_64.pkg.tar.zst"
        wrong.write_bytes(b"old")
        with self.assertRaisesRegex(ValueError, "headers"):
            kernels.validate(self.root)
        wrong.unlink()
        self.files[kernels.HEADERS].unlink()
        with self.assertRaisesRegex(ValueError, "headers"):
            kernels.validate(self.root)
