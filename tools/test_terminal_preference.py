"""Exercise the actual interactive Bash startup with a stand-in for fastfetch."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/furros_data"))
from profile_config import terminal_settings  # noqa: E402


@unittest.skipUnless(shutil.which("bash"), "Bash required")
class TerminalPreferenceTests(unittest.TestCase):
    def test_interactive_terminal(self):
        current = (ROOT / "profile/airootfs/etc/furros/bashrc").read_text(encoding="utf-8")
        legacy = current.split("if ! command grep -Fqx FASTFETCH=0", 1)[0] + "if " + current.split(
            "2>/dev/null &&\n        ", 1)[1]
        self.assertEqual(terminal_settings(legacy), current)
        self.assertEqual(terminal_settings(current), current)
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "rc").write_text(current.replace("/etc/furros/settings.conf", "./settings"),
                                       encoding="utf-8", newline="\n")
            for flag, override, count in [(None, "", 1), ("0", "", 0), ("1", "", 1), ("1", "1", 0)]:
                with self.subTest(flag=flag, override=override):
                    if flag is not None:
                        (folder / "settings").write_bytes(f"FASTFETCH={flag}\n".encode())
                    env = dict(os.environ, SHLVL="0", FURROS_NO_FETCH=override, FURROS_FETCHED="")
                    proc = subprocess.run(["bash", "--noprofile", "--norc", "-ic",
                                           "fastfetch() { echo called; }; . ./rc; . ./rc; exit 0"],
                                          cwd=work, env=env, capture_output=True, timeout=10, check=True)
                    self.assertEqual(proc.stdout.splitlines().count(b"called"), count)


if __name__ == "__main__":
    unittest.main()
