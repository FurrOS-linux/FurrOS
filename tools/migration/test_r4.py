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


if __name__ == "__main__":
    unittest.main()
