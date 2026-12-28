"""Read-only Arch signer diagnosis after migration."""

from contextlib import redirect_stdout
from io import StringIO
import importlib.util
from pathlib import Path
import tempfile
import sys
import unittest
from unittest.mock import patch

SOURCE = Path(__file__).resolve().parents[1] / "src/update-center/update_keys.py"
spec = importlib.util.spec_from_file_location("update_keys", SOURCE)
keys = importlib.util.module_from_spec(spec)
spec.loader.exec_module(keys)

ACTIVE = "A" * 40
OLD = "B" * 40


class KeyChecks(unittest.TestCase):
    def test_exact_fingerprint_and_matching_retirement_lists(self):
        self.assertEqual(keys.check_policy(f"{ACTIVE}:4:\n", OLD.lower(), OLD), (ACTIVE, {OLD}))
        for trusted, revoked, expected in (
            (ACTIVE, OLD, OLD), (ACTIVE + ":3:", OLD, OLD),
            (ACTIVE + ":4:", OLD, ""), (ACTIVE + ":4:", "", ""),
            (ACTIVE + ":4:", ACTIVE, ACTIVE), (ACTIVE + ":4:", "short", "short"),
            (ACTIVE[:16] + ":4:", OLD, OLD),
        ):
            with self.subTest(trusted=trusted, revoked=revoked), self.assertRaises(ValueError):
                keys.check_policy(trusted, revoked, expected)

    def test_subkey_fingerprint_cannot_replace_primary(self):
        pub = "pub:f:255:22:123:1:::-:::scSC::::\n"
        sub = "sub:f:255:22:456:1:::-:::s::::\n"
        records = f"{pub}fpr:::::::::{OLD}:\n{sub}fpr:::::::::{ACTIVE}:\n"
        self.assertEqual(keys.public_keys(records), {OLD: ("f", "scSC")})

    def test_malformed_gpg_output_is_rejected(self):
        for records in ("pub:f", "pub:f::::::::::SC:\nfpr:"):
            with self.assertRaises(ValueError):
                keys.public_keys(records)

    def test_invalid_key_is_an_error(self):
        for record in (("r", "S"), ("f", "s"), ("e", "S"), ("m", "S"), ("u", "SD")):
            with self.assertRaises(ValueError):
                keys.verify({ACTIVE: record}, ACTIVE, {OLD})
        with self.assertRaises(ValueError):
            keys.verify({}, ACTIVE, {OLD})

    def test_retired_key_must_be_disabled_revoked_or_absent(self):
        with redirect_stdout(StringIO()) as out:
            for extra in ({}, {OLD: ("r", "sc")}, {OLD: ("f", "SCdD")}):
                keys.verify({ACTIVE: ("f", "scSC"), **extra}, ACTIVE, {OLD})
            with self.assertRaisesRegex(ValueError, "still enabled"):
                keys.verify({ACTIVE: ("u", "S"), OLD: ("f", "S")}, ACTIVE, {OLD})
        self.assertIn("is absent", out.getvalue())
        self.assertIn("revoked or disabled", out.getvalue())

    @unittest.skipUnless(sys.platform.startswith("linux"), "Unix permissions")
    def test_copy_only_the_public_ring_and_trustdb(self):
        with tempfile.TemporaryDirectory() as work:
            home = Path(work)
            for name in ("pubring.gpg", "trustdb.gpg", "unrelated"):
                (home / name).write_bytes(b"fixture")

            def gpg(argv, **kwargs):
                copy = Path(argv[argv.index("--homedir") + 1])
                self.assertNotEqual(copy, home)
                self.assertEqual({p.name for p in copy.iterdir()}, {"pubring.gpg", "trustdb.gpg"})
                (copy / "pubring.gpg").write_bytes(b"modified")
                self.assertIn("--no-autostart", argv)
                self.assertIn("--list-keys", argv)
                return keys.subprocess.CompletedProcess(argv, 0, stdout=b"")

            with patch.object(keys.subprocess, "run", gpg), patch.object(keys, "KEY_OWNER", home.stat().st_uid):
                self.assertEqual(keys.snapshot(home), {})
            self.assertEqual((home / "pubring.gpg").read_bytes(), b"fixture")
            (home / "pubring.kbx").write_bytes(b"ambiguous")
            with self.assertRaises(ValueError):
                keys.snapshot(home)

    @unittest.skipUnless(sys.platform.startswith("linux"), "Unix permissions")
    def test_public_ring_cannot_be_writable_by_another_user(self):
        with tempfile.TemporaryDirectory() as work, patch.object(keys.subprocess, "run") as run:
            home = Path(work)
            ring = home / "pubring.gpg"
            (home / "trustdb.gpg").write_bytes(b"fixture")
            ring.write_bytes(b"fixture")
            with patch.object(keys, "KEY_OWNER", home.stat().st_uid):
                for target in (home, ring, home / "trustdb.gpg"):
                    before = target.stat().st_mode
                    target.chmod(before | 0o020)
                    with self.assertRaisesRegex(ValueError, "permissions"):
                        keys.snapshot(home)
                    target.chmod(before)
            with patch.object(keys, "KEY_OWNER", -1):
                with self.assertRaisesRegex(ValueError, "permissions"):
                    keys.snapshot(home)
            run.assert_not_called()

    def test_pacnew_is_reported_without_reading_or_merging_contents(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "furros-mirrorlist"
            pending = Path(str(path) + ".pacnew")
            path.write_bytes(b"keep")
            pending.write_bytes(b"\xff")
            self.assertEqual(list(keys.pending_configs([path, path.parent / "other"])), [pending])
            self.assertEqual(path.read_bytes(), b"keep")
            self.assertEqual(pending.read_bytes(), b"\xff")
