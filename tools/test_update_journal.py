import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/update-center"))
import update_journal as journal


@unittest.skipUnless(os.name == "posix", "The update journal runs on Linux")
class JournalTests(unittest.TestCase):
    def test_interrupted_operation_requires_acknowledgement(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            path = root / "last.json"
            with patch.object(journal, "STATE", root), patch.object(journal, "JOURNAL", path), \
                    patch.object(journal.os, "geteuid", return_value=0):
                def call(*args):
                    with patch.object(sys, "argv", ["journal", *args]):
                        journal.main()

                call("begin", "first", "arch")
                self.assertEqual(json.loads(path.read_text())["boot_id"], journal.BOOT_ID.read_text().strip())
                call("stage", "first", "pacman")
                with self.assertRaises(SystemExit) as stopped:
                    call("begin", "second", "arch")
                self.assertEqual(stopped.exception.code, 1)
                self.assertEqual(json.loads(path.read_text())["stages"][0]["name"], "pacman")
                call("acknowledge")
                call("begin", "second", "arch")
                call("stage", "second", "snapshot", "21")
                call("finish", "second", "143")
                self.assertEqual(json.loads(path.read_text())["signal"], 15)

                for stage in ("initramfs", "dkms", "furrboot", "boot-mounts"):
                    call("begin", stage, "arch")
                    call("stage", stage, stage)
                    call("finish", stage, "1")
                    self.assertEqual(json.loads(path.read_text())["result"], "recovery-required")
                    with self.assertRaises(SystemExit):
                        call("begin", "other", "arch")
                    call("acknowledge")

    def test_retention_and_deduplication(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with patch.object(journal, "STATE", root), patch.object(journal, "JOURNAL", root / "last.json"):
                past = [dict(id=str(n)) for n in range(50)]
                journal.save(root / "history.json", past)
                journal.store(dict(id="0"))
                records = journal.history()
                self.assertEqual(len(records), 30)
                self.assertEqual([x["id"] for x in records], [str(n) for n in range(30)])
                (root / "last.json").write_text("[]")
                with self.assertRaises(ValueError):
                    journal.history()
