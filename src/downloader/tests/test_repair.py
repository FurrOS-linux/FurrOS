from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_repair as r


TARGET = "{11111111-2222-3333-4444-555555555555}"
OTHER = "{22222222-2222-3333-4444-555555555555}"
VOLUME = r"\Device\HarddiskVolume12"


def state(**kwargs):
    return dict({"plain": True, "order": [r.WINDOWS, OTHER, TARGET],
                 "found": [{"id": TARGET, "volume": VOLUME}]}, **kwargs)


class TestRepair(unittest.TestCase):
    def setUp(self):
        for obj, key, value in [(r, "trusted", True), (r.boot, "system_directory", Path("test")),
                                (r.subprocess, "run", None)]:
            p = patch.object(obj, key, return_value=value)
            setattr(self, "execute" if key == "run" else key, p.start())
            self.addCleanup(p.stop)
        p = patch.object(subprocess, "CREATE_NO_WINDOW", 0, create=True)
        p.start()
        self.addCleanup(p.stop)

    def test_move_only_confirmed_existing_entry(self):
        after = state(order=[TARGET, r.WINDOWS, OTHER])
        with patch.object(r, "snapshot", side_effect=[state(), state(), after]):
            self.assertEqual(r.repair(lambda: True), "done")
        self.execute.assert_called_once()
        self.assertEqual(self.execute.call_args.args[0], [str(Path("test/bcdedit.exe")), "/set", "{fwbootmgr}",
                                                       "displayorder", TARGET, "/addfirst"])

    def test_cancel_or_changed(self):
        with patch.object(r, "snapshot", return_value=state()):
            self.assertEqual(r.repair(lambda: False), "cancelled")
        with patch.object(r, "snapshot", side_effect=[state(), state(order=[r.WINDOWS, TARGET, OTHER])]):
            self.assertEqual(r.repair(lambda: True), "changed")
        self.execute.assert_not_called()

    def test_block_ambiguous_encrypted_or_invalid(self):
        for change in (dict(plain=False), dict(plain=None), dict(found=[]),
                       dict(found=state()["found"] * 2), dict(order=[TARGET, r.WINDOWS]),
                       dict(order=[r.WINDOWS, TARGET, TARGET]), dict(order=[OTHER, TARGET]),
                       dict(order=[OTHER, r.WINDOWS, TARGET]), dict(order=[r.WINDOWS, "bad", TARGET]),
                       dict(found=[dict(id=r.WINDOWS, volume=VOLUME)]),
                       dict(found=[dict(id=TARGET, volume=r"\\server\share")])):
            with self.subTest(change=change), patch.object(r, "snapshot", return_value=state(**change)):
                with self.assertRaises(ValueError):
                    r.repair(lambda: True)
        self.execute.assert_not_called()

    def test_signed_desktop_release_loaders(self):
        # Extracted from the reviewed 4.6 and 4.7 Arch packages.
        for digest in ("b19531af9c88f8f3a8a2f18c8aef6de4100a4dbff3b8d3f94c55f13e45910af6",
                       "0b8dd845fcd8f8c8a92ab61c10d854038d87d8d0428351e4cad90666c4181c16"):
            self.assertIn(digest, r.KNOWN)
        self.assertNotIn("0" * 64, r.KNOWN)

    def test_unknown_binary(self):
        self.trusted.return_value = False
        with patch.object(r, "snapshot", return_value=state()), self.assertRaises(ValueError):
            r.repair(lambda: True)
        self.execute.assert_not_called()

    def test_file_read_errors_have_distinct_statuses(self):
        for error, status in [(FileNotFoundError, "file_missing"), (PermissionError, "file_unreadable")]:
            self.trusted.side_effect = error
            with self.subTest(status=status), self.assertRaisesRegex(ValueError, f"^{status}$"):
                r.plan(state())
        self.execute.assert_not_called()

    def test_bcd_query_failure_has_own_status(self):
        self.execute.side_effect = subprocess.CalledProcessError(1, "powershell")
        with patch.object(r.boot, "firmware_mode", return_value="uefi"), \
                patch.object(r.boot, "secure_boot_enabled", return_value=False), \
                self.assertRaisesRegex(ValueError, "^query$"):
            r.snapshot()

    def test_never_retry_uncertain_write(self):
        with patch.object(r, "snapshot", return_value=state()):
            self.assertEqual(r.repair(lambda: True), "verify")
            self.execute.side_effect = subprocess.TimeoutExpired("bcdedit", 20)
            self.assertEqual(r.repair(lambda: True), "verify")
        self.assertEqual(self.execute.call_count, 2)

    def test_no_query_on_legacy_or_secure_boot(self):
        for mode, secure in (("legacy", False), ("unknown", False), ("uefi", True), ("uefi", None)):
            with patch.object(r.boot, "firmware_mode", return_value=mode), \
                    patch.object(r.boot, "secure_boot_enabled", return_value=secure), self.assertRaises(ValueError):
                r.snapshot()
        self.execute.assert_not_called()
