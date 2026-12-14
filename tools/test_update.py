"""Exercise the CLI without contacting package repositories."""
import os
from pathlib import Path
import subprocess
import unittest


UPDATE = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin/furros-update"
STUBS = r"""
gettext() { printf '%s' "${!#}"; }
pacman-conf() { echo "$REPO"; }
checkupdates() { printf '%s' "$PACKAGES"; return "$RESULT"; }
notify-send() { echo notified; }
sudo() { echo transaction; return 1; }
yay() { echo aur; }
flatpak() { echo flatpak; }
"""


class UpdateTests(unittest.TestCase):
    def invoke(self, option, result=0, packages="", repo="core"):
        script = UPDATE.read_text(encoding="utf-8").replace(
            "/usr/share/pacman/keyrings/furros-trusted", "/dev/null/missing")
        return subprocess.run(["bash", "-s", "--", option], text=True, capture_output=True,
                              input=STUBS + script, env=dict(os.environ, RESULT=str(result),
                                                             PACKAGES=packages, REPO=repo))

    def test_numeric_output(self):
        for result, packages, count in [(2, "", "0"), (0, "a 1 -> 2\nb 2 -> 3\n", "2")]:
            run = self.invoke("--check", result, packages)
            self.assertEqual((run.returncode, run.stdout.strip(), run.stderr), (0, count, ""))

    def test_failure_is_not_zero_updates(self):
        run = self.invoke("--check", 1)
        self.assertEqual((run.returncode, run.stdout), (1, ""))
        self.assertIn("pacman", run.stderr)

    def test_migration_advice(self):
        for option in ("--check", "--notify", ""):
            run = self.invoke(option, repo="furros")
            self.assertEqual((run.returncode, run.stdout), (1, ""))
            self.assertIn("Migrate", run.stderr)

    def test_timer(self):
        self.assertEqual(self.invoke("--notify", 2).stdout, "")
        self.assertEqual(self.invoke("--notify", packages="a 1 -> 2").stdout, "notified\n")

    def test_transaction_failure_stops_other_sources(self):
        run = self.invoke("")
        self.assertEqual(run.returncode, 1)
        self.assertIn("transaction", run.stdout)
        self.assertNotIn("aur", run.stdout)
        self.assertNotIn("flatpak", run.stdout)
        self.assertNotIn("finished", run.stdout)

    def test_help(self):
        self.assertIn("pacman", self.invoke("--help").stdout)
