from datetime import date, timedelta
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SOURCE = Path(__file__).resolve().parents[1] / "src/update-center/update_sources.py"
spec = importlib.util.spec_from_file_location("update_sources", SOURCE)
sources = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sources)


class UpdateSources(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(os, "getuid", return_value=1000, create=True))
        self.enterContext(patch.object(os, "access", return_value=True))

    def test_partial_reports_keep_failures_separate(self):
        with patch.object(sources, "pacman", return_value=0), \
                patch.object(sources, "aur", side_effect=OSError()), \
                patch.object(sources, "flatpak", side_effect=lambda scope: 2 if scope == "--system" else "disabled"):
            self.assertEqual(sources.report(), {"pacman": 0, "aur": "unavailable",
                                                 "flatpak-system": 2, "flatpak-user": "disabled"})

    def test_yay(self):
        for code, out, err, expected in [(0, "p1\np2\n", "", 2), (1, "", "", 0),
                                         (1, "", "connection refused", "unavailable"),
                                         (0, "p\n", "query interrupted", "unavailable"),
                                         (1, "warning", "", "unavailable"), (124, "", "", "unavailable")]:
            with self.subTest(code=code, err=err), patch.object(subprocess, "run") as cmd:
                if code:
                    cmd.side_effect = subprocess.CalledProcessError(code, [], output=out, stderr=err)
                else:
                    cmd.return_value = subprocess.CompletedProcess([], 0, out, err)
                self.assertEqual(sources.check(sources.aur), expected)

    def test_no_root_user_probe(self):
        with patch.object(os, "getuid", return_value=0), patch.object(sources, "probe") as cmd:
            self.assertEqual(sources.aur(), "skipped")
            self.assertEqual(sources.flatpak("--user"), "skipped")
            with self.assertRaises(ValueError):
                sources.schedule("weekly", date.today())
            cmd.assert_not_called()

    def test_no_application(self):
        with patch.object(os, "access", return_value=False):
            self.assertEqual(sources.flatpak("--user"), "missing")
            self.assertEqual(sources.aur(), "missing")

    def test_flatpak(self):
        for remote, expected in [([], "unconfigured"), (["a\tdisabled,no-gpg-verify"], "disabled"),
                                 (["a\tdisabled", "b"], 1)]:
            with patch.object(sources, "probe", side_effect=[remote, ["org.test.App\tx86_64\tstable"]]):
                self.assertEqual(sources.flatpak("--user"), expected)
        with patch.object(sources, "probe", side_effect=subprocess.TimeoutExpired([], 1)):
            self.assertEqual(sources.check(lambda: sources.flatpak("--system")), "unavailable")

    def test_bad_output(self):
        for rows in [[], ["-1"], ["1", "2"], ["not a count"], ["٠"]]:
            with patch.object(sources, "probe", return_value=rows):
                self.assertEqual(sources.check(sources.pacman), "unavailable")

    def test_user_schedule(self):
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ,
                XDG_CONFIG_HOME=work + "/config", XDG_STATE_HOME=work + "/state"):
            today = date(2026, 12, 31)
            next_day = today + timedelta(days=1)
            self.assertEqual(sources.schedule("schedule", today), "daily")
            self.assertEqual(sources.schedule("due", today), "check")
            sources.schedule("record", today)
            self.assertEqual(sources.schedule("due", today), "skip")
            self.assertEqual(sources.schedule("due", next_day), "check")
            sources.schedule("weekly", today)
            self.assertEqual(sources.schedule("due", next_day), "skip")
            self.assertEqual(sources.schedule("due", today + timedelta(days=7)), "check")
            self.assertEqual(sources.schedule("due", today - timedelta(days=1)), "check")
            sources.schedule("off", today)
            self.assertEqual(sources.schedule("due", today + timedelta(days=99)), "skip")
            with self.assertRaises(ValueError):
                sources.schedule("never", today)
