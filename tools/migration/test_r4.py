"""Verify R4 mirror fallbacks without network or package installation."""
import hashlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import migrate_r4


class MirrorTests(unittest.TestCase):
    def test_incomplete_and_corrupt_downloads_fall_back(self):
        complete = b"expected R4 archive"
        with tempfile.TemporaryDirectory() as directory:
            dest = Path(directory) / "download"
            payloads = iter([(1, b"partial"), (0, b"corrupt"), (0, complete)])

            def curl(argv):
                self.assertFalse(dest.exists())
                status, payload = next(payloads)
                dest.write_bytes(payload)
                return subprocess.CompletedProcess(argv, status)

            with patch.object(migrate_r4, "DIGEST", hashlib.sha256(complete).hexdigest()), \
                    patch.object(migrate_r4.subprocess, "run", side_effect=curl) as run, \
                    patch("sys.stderr", new_callable=io.StringIO) as stderr:
                migrate_r4.fetch(dest)
            self.assertEqual(run.call_count, 3)
            self.assertEqual(dest.read_bytes(), complete)
            self.assertIn("https://furros.ru/downloads/releases", stderr.getvalue())


    def test_expire_only_furros_indexes_after_switch(self):
        with tempfile.TemporaryDirectory() as folder:
            sync = Path(folder)
            path = sync / "mirrors"
            path.write_bytes(migrate_r4.LEGACY_LIST)
            for name in ("core.db", "furros.db", "furros.db.sig"):
                (sync / name).write_bytes(b"fixture")
            migrate_r4.refresh_mirrors(path, True, sync)
            self.assertGreater((sync / "furros.db").stat().st_mtime, 1)
            migrate_r4.refresh_mirrors(path, False, sync)
            self.assertGreater((sync / "core.db").stat().st_mtime, 1)
            for name in ("furros.db", "furros.db.sig"):
                self.assertEqual((sync / name).stat().st_mtime, 1)
                self.assertEqual((sync / name).read_bytes(), b"fixture")

    def test_exact_legacy_list_backup_check_and_repeat(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "mirrors"
            path.write_bytes(migrate_r4.LEGACY_LIST)
            backup = Path(folder) / "mirrors.before-r4b"
            migrate_r4.refresh_mirrors(path, True, path.parent)
            self.assertFalse(backup.exists())
            self.assertEqual(path.read_bytes(), migrate_r4.LEGACY_LIST)
            for _ in range(2):
                migrate_r4.refresh_mirrors(path, False, path.parent)
                self.assertEqual(path.read_bytes(), migrate_r4.STABLE_LIST)
                self.assertEqual(backup.read_bytes(), migrate_r4.LEGACY_LIST)

    def test_preserve_custom_list_and_existing_backup(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "mirrors"
            data = migrate_r4.LEGACY_LIST + b"# custom"
            path.write_bytes(data)
            migrate_r4.refresh_mirrors(path, False, path.parent)
            self.assertEqual(path.read_bytes(), data)
            path.write_bytes(migrate_r4.LEGACY_LIST)
            backup = Path(folder) / "mirrors.before-r4b"
            backup.write_bytes(b"keep")
            with self.assertRaises(RuntimeError):
                migrate_r4.refresh_mirrors(path, True, path.parent)
            with self.assertRaises(RuntimeError):
                migrate_r4.refresh_mirrors(path, False, path.parent)
            self.assertEqual(backup.read_bytes(), b"keep")
            self.assertEqual(path.read_bytes(), migrate_r4.LEGACY_LIST)


    def test_fresh_arch_43_and_432_pin_system_mirrors(self):
        for stock in migrate_r4.PINNED_LISTS:
            with tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "mirrors"
                path.write_bytes(stock)
                migrate_r4.refresh_mirrors(path, True, path.parent)
                self.assertEqual(path.read_bytes(), stock)
                migrate_r4.refresh_mirrors(path, False, path.parent)
                self.assertEqual(path.read_bytes(), migrate_r4.STABLE_LIST)
                self.assertEqual((path.parent / "mirrors.before-r4b").read_bytes(), stock)
                path.write_bytes(stock + b"# custom")
                migrate_r4.refresh_mirrors(path, False, path.parent)
                self.assertEqual(path.read_bytes(), stock + b"# custom")

    def test_stock_43_list_pinned_to_42(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "mirrors"
            path.write_bytes(migrate_r4.STOCK_43_LIST)
            migrate_r4.refresh_mirrors(path, False, path.parent)
            self.assertEqual(path.read_bytes(), migrate_r4.STABLE_LIST)
            self.assertEqual((path.parent / "mirrors.before-r4b").read_bytes(),
                             migrate_r4.STOCK_43_LIST)


if __name__ == "__main__":
    unittest.main()
