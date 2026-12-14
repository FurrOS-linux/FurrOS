import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import qemu_smoke
import release_downloads as downloads


class DownloadTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.name = "example.iso"

    def part(self, number):
        path = self.folder / f"{self.name}.part{number}"
        path.write_bytes(bytes([number]))
        return path

    def test_numeric_order(self):
        files = [self.part(i) for i in range(1, 13)]
        self.assertEqual(downloads.parts(self.folder, self.name), files)

    def test_missing_and_empty(self):
        self.part(1)
        self.part(3)
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)
        self.part(2).write_bytes(b"")
        with self.assertRaises(ValueError):
            downloads.parts(self.folder, self.name)

    def test_signature_and_checksum_are_both_required(self):
        self.part(1)
        path = self.folder / (self.name + ".sha256")
        digest = hashlib.sha256(b"\x01").hexdigest()
        path.write_text(f"{digest}  {self.name}")
        with patch.object(downloads.subprocess, "Popen") as process:
            verifier = process.return_value.__enter__.return_value
            verifier.returncode = 1
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")
            verifier.returncode = 0
            self.assertEqual(len(downloads.verify(self.folder, self.name, "keyring")), 3)
            self.part(2)
            with self.assertRaises(ValueError):
                downloads.verify(self.folder, self.name, "keyring")


class GuestPlanTests(unittest.TestCase):
    def plan(self, *args, **kwargs):
        script = qemu_smoke.install(*args, **kwargs)
        subprocess.run(["bash", "-n"], input=script, text=True, check=True)
        return json.loads(script.split("<<'PLAN'\n")[1].split("\nPLAN")[0]), script

    def test_kde_session(self):
        plan, script = self.plan(False, desktop="kde")
        self.assertTrue(plan["autologin"])
        self.assertEqual(plan["desktop"], "kde")
        self.assertNotIn("mkfs.ntfs", script)

    def test_alongside(self):
        for mode in ("free", "shrink"):
            plan, script = self.plan(True, alongside=mode)
            self.assertEqual(plan["mode"], "alongside")
            self.assertEqual(plan["esp"], "/dev/vda1")
            self.assertEqual("shrink" in plan, mode == "shrink")
            self.assertLess(script.index("FURROSQA"), script.index("sgdisk"))
            self.assertLess(script.index("wipefs -n"), script.index("sgdisk"))
            self.assertGreater(script.index("NTFS_OK"), script.index("backend.py"))
            self.assertNotIn("RELEASE_BYTES", script)
            self.assertNotIn("NTFS_END", script)
