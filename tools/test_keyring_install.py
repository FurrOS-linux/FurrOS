"""Run the actual pacman installation scriptlet against isolated public-key fixtures."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

BUILD = Path(__file__).with_name("build_repo.sh")
ACTIVE, RETIRED = "A" * 40, "B" * 40
MISSING = "gpg: error reading key: No public key"


def record(fingerprint, validity="f", flags="scSC"):
    return f"pub:{validity}::::::::::{flags}:\nfpr:::::::::{fingerprint}:\n"


@unittest.skipUnless(os.name == "posix" and shutil.which("bash"), "requires Bash")
class KeyringInstall(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.home = self.root / "shared"
        self.home.mkdir(mode=0o755)
        self.keys = self.root / "usr/share/pacman/keyrings"
        self.keys.mkdir(parents=True)
        (self.keys / "furros-trusted").write_text(f"{ACTIVE}:4:\n")
        (self.keys / "furros-revoked").write_text(RETIRED + "\n")
        (self.home / "pubring.gpg").write_text("public\n")
        (self.home / "trustdb.gpg").write_text("trust\n")
        (self.home / "unrelated").write_text("unrelated\n")
        self.script = BUILD.read_text().split("furros-keyring.install\" <<'EOF'\n", 1)[1].split("\nEOF", 1)[0]
        self.cmd("pacman-conf", 'test "$1" = GPGDir\nprintf "%s/\\n" "$PWD/shared"')
        self.cmd("pacman-key", r"""
if [[ "$1" == -l ]]; then exit 0; fi
[[ "$*" == "--populate furros" ]]
echo '==> Appending keys from furros.gpg...'
printf '%s\n' "$DIAGNOSTIC" >&2
echo '==> Disabling revoked keys in keyring...'
exit "$STATUS"
""")
        self.cmd("gpg", r"""
[[ "$1" == --no-options && "$2" == --homedir ]]
work=$3
echo "$work" > location
[[ "$work" != "$PWD/shared" && "$(stat -c '%a' "$work")" == 700 ]]
[[ "$*" == *--no-autostart* && "$*" == *--no-auto-check-trustdb* ]]
[[ "$*" == *"--with-colons --list-keys" ]]
[[ ! -e "$work/unrelated" ]]
[[ -s "$work/pubring.gpg" || -s "$work/pubring.kbx" ]]
[[ -s "$work/trustdb.gpg" ]]
if [[ "$CHANGE" == yes ]]; then echo changed >> shared/trustdb.gpg; fi
printf '%s\n' "$RECORDS"
""")

    def cmd(self, name, body):
        path = self.root / "usr/bin" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("#!/usr/bin/bash\nset -eu\n" + body + "\n")
        path.chmod(0o755)

    def invoke(self, records=record(ACTIVE), status=0, diagnostic=MISSING, change="no"):
        result = subprocess.run(
            ["bash", "-c", self.script + "\npost_upgrade"], cwd=self.root, timeout=5,
            env=dict(PATH="/usr/bin:/bin", RECORDS=records, STATUS=str(status), DIAGNOSTIC=diagnostic, CHANGE=change),
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
        )
        location = self.root / "location"
        if location.exists():
            self.assertFalse(Path(location.read_text().strip()).exists())
        return result

    def test_confirmed_absent_key_is_explained(self):
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"Retired signer {RETIRED} is absent", result.stdout)
        self.assertIn("No public key", result.stdout)
        self.assertNotIn(MISSING, result.stdout)

    def test_unrelated_diagnostics_survive(self):
        other = "gpg: another diagnostic"
        for value in (MISSING + "\n" + other, other, MISSING + "\n" + MISSING):
            with self.subTest(value=value):
                self.assertIn(value, self.invoke(diagnostic=value).stdout)

    def test_failed_population_preserves_original_error(self):
        result = self.invoke(status=1)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(MISSING, result.stdout)
        self.assertNotIn("verified the trusted", result.stdout)

    def test_disabled_and_revoked_do_not_count_as_missing(self):
        for validity, flags in (("r", "s"), ("f", "scD")):
            result = self.invoke(record(ACTIVE) + record(RETIRED, validity, flags))
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertIn(MISSING, result.stdout)

    def test_reject_unusable_signer_or_still_enabled_retired_key(self):
        for state in ("", record(ACTIVE, "r"), record(ACTIVE, "e"), record(ACTIVE, flags="scSD"),
                      record(ACTIVE, flags="sc"), record(ACTIVE) + record(RETIRED)):
            with self.subTest(state=state):
                result = self.invoke(state)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(MISSING, result.stdout)
                self.assertNotIn("verified the trusted", result.stdout)

    def test_invalid_retirement_records(self):
        for data in ("", "not a fingerprint\n", ACTIVE + "\n"):
            (self.keys / "furros-revoked").write_text(data)
            self.assertNotEqual(self.invoke().returncode, 0)

    def test_changed_unsafe_or_ambiguous_ring_fails(self):
        self.assertNotEqual(self.invoke(change="yes").returncode, 0)
        ring = self.home / "pubring.gpg"
        ring.chmod(0o666)
        self.assertNotEqual(self.invoke().returncode, 0)
        ring.chmod(0o644)
        shutil.copyfile(ring, ring.with_suffix(".kbx"))
        self.assertNotEqual(self.invoke().returncode, 0)
        ring.unlink()
        self.assertEqual(self.invoke().returncode, 0)


if __name__ == "__main__":
    unittest.main()
