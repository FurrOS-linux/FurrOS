"""Deepin launcher compatibility during installation and package upgrades."""
import gzip
import hashlib
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


SOURCE = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/lib/furros/deepin_lock.py"
SPEC = importlib.util.spec_from_file_location("deepin_lock", SOURCE)
lock = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(lock)
SCRIPT = b'#!/bin/bash\n' + lock.FROM + b'\nexec "$REAL_BINARY" "$@"\n'


@unittest.skipUnless(os.name == "posix", "requires Unix file modes")
class DeepinLock(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.wrapper = self.root / lock.LAUNCHER
        self.binary = self.root / "usr/lib/deepin/dde-lock"
        self.original = self.root / "usr/libexec/deepin/dde-lock"
        self.mtree = self.root / "var/lib/pacman/local/deepin-session-shell-6.3.2-1/mtree"
        for path in (self.wrapper, self.binary, self.original, self.mtree):
            path.parent.mkdir(parents=True)
        self.binary.write_bytes(b"binary")
        self.binary.chmod(0o755)
        self.package(SCRIPT)

    def package(self, data):
        self.wrapper.write_bytes(data)
        self.wrapper.chmod(0o755)
        digest = hashlib.sha256(data).hexdigest()
        with gzip.open(self.mtree, "wt") as stream:
            stream.write("#mtree\n./usr/bin/dde-lock type=file mode=755 sha256digest=" + digest + "\n")

    def untouched(self):
        before = self.wrapper.lstat()
        self.assertFalse(lock.repair(self.root))
        self.assertEqual(self.wrapper.lstat().st_ino, before.st_ino)

    def test_install_then_reinstall(self):
        for data in (SCRIPT, SCRIPT + b"# revision\n"):
            self.package(data)
            self.assertTrue(lock.repair(self.root))
            self.assertEqual(self.wrapper.read_bytes(), data.replace(lock.FROM, lock.TO))
            self.assertEqual(self.wrapper.stat().st_mode & 0o777, 0o755)
            self.untouched()

    def test_local_edit_or_missing_manifest(self):
        self.wrapper.write_bytes(SCRIPT + b"# local\n")
        self.untouched()
        self.wrapper.write_bytes(SCRIPT)
        self.mtree.unlink()
        self.untouched()

    def test_new_package_and_ambiguous_values(self):
        for data in (SCRIPT.replace(lock.FROM, lock.TO), SCRIPT + lock.FROM, b"# " + lock.FROM):
            self.package(data)
            self.untouched()
        self.package(SCRIPT)
        self.original.touch(mode=0o755)
        self.untouched()

    def test_symbolic_link(self):
        alternate = self.wrapper.with_suffix(".local")
        self.wrapper.rename(alternate)
        self.wrapper.symlink_to(alternate)
        self.untouched()
        self.assertTrue(self.wrapper.is_symlink())

    def test_without_deepin(self):
        self.wrapper.unlink()
        self.binary.unlink()
        self.mtree.unlink()
        self.assertFalse(lock.repair(self.root))
        self.assertFalse(self.wrapper.exists())

    def test_optional_desktop_is_not_a_hook_dependency(self):
        hook = SOURCE.parents[2] / "share/libalpm/hooks/62-furros-deepin-lock.hook"
        lines = hook.read_text(encoding="utf-8").splitlines()
        self.assertIn("When = PostTransaction", lines)
        self.assertIn("Target = deepin-session-shell", lines)
        self.assertIn("Target = furros-core", lines)
        self.assertNotIn("Depends = deepin-session-shell", lines)

    def test_no_executable(self):
        self.binary.chmod(0o644)
        with self.assertRaises(OSError):
            lock.repair(self.root)
        self.assertEqual(self.wrapper.read_bytes(), SCRIPT)

    def test_write_failure(self):
        with patch.object(lock.os, "replace", side_effect=OSError("cannot commit")):
            with self.assertRaises(OSError):
                lock.repair(self.root)
        self.assertEqual(list(self.wrapper.parent.iterdir()), [self.wrapper])
        self.assertEqual(self.wrapper.read_bytes(), SCRIPT)


if __name__ == "__main__":
    unittest.main()
