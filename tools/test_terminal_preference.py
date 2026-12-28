"""Exercise the actual interactive Bash startup with a stand-in for fastfetch."""
import os
from pathlib import Path
import select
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
    @unittest.skipUnless(hasattr(os, "openpty"), "requires a POSIX terminal")
    def test_temporary_boot_notice_once_without_fastfetch(self):
        rc = (ROOT / "profile/airootfs/etc/furros/bashrc").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "rc").write_text(rc.replace("/proc/cmdline", "./boot").replace(
                "/etc/furros/settings.conf", "./settings"), encoding="utf-8")
            (folder / "settings").write_text("FASTFETCH=0\n")

            def output(cmdline, language="en", interactive=True):
                (folder / "boot").write_text(cmdline + "\n")
                master, slave = os.openpty()
                try:
                    env = {"LANG": language, "PATH": "/usr/bin:/bin", "HOME": work}
                    subprocess.run(["bash", "--noprofile", "--norc", "-ic" if interactive else "-c",
                                    ". ./rc; . ./rc; exit 0"], env=env, cwd=work, stdout=slave,
                                   stderr=subprocess.DEVNULL, check=True, timeout=5)
                    return os.read(master, 2048).decode() if select.select([master], [], [], 0.1)[0] else ""
                finally:
                    os.close(slave)
                    os.close(master)

            marker = "systemd.volatile=overlay"
            for lang, word in (("ru", "Временный"), ("en", "Temporary"), ("de", "Temporärer"),
                               ("es", "Instantánea"), ("pl", "Tymczasowa")):
                message = output(f"ro {marker} private=fixture", lang)
                self.assertEqual(message.count(word), 1)
                self.assertIn("FurrOS", message)
                self.assertNotIn("private", message)
            for cmdline in ("ro quiet", "x" + marker, marker + "x", "systemd.volatile=yes"):
                self.assertEqual(output(cmdline), "")
            self.assertEqual(output(marker, interactive=False), "")

    @unittest.skipUnless(hasattr(os, "openpty"), "requires a POSIX terminal")
    def test_driver_notice_only_on_affected_persistent_text_login(self):
        rc = (ROOT / "profile/airootfs/etc/furros/bashrc").read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            (folder / "rc").write_text(rc.replace("/proc/cmdline", "./boot").replace(
                "/etc/furros/settings.conf", "./settings").replace("/sys/module/nvidia", "./module")
                .replace("/var/lib/pacman/local/", "./").replace("/usr/local/bin/furros-drivers", "./driver"),
                encoding="utf-8")
            (folder / "settings").write_text("FASTFETCH=0\n")
            (folder / "driver").write_text("#!/bin/sh\ntouch executed\n")
            (folder / "driver").chmod(0o755)
            for name in ("module", "nvidia-580xx-utils-580.196.11-1", "xorg-server-26.1.0-4"):
                (folder / name).mkdir()

            def output(cmdline="quiet", **environment):
                (folder / "boot").write_text(cmdline + "\n")
                master, slave = os.openpty()
                try:
                    env = {"LANG": "en", "PATH": "/usr/bin:/bin", "HOME": work,
                           "XDG_SESSION_TYPE": "tty", **environment}
                    subprocess.run(["bash", "--noprofile", "--norc", "-ic", ". ./rc; . ./rc; exit 0"],
                                   env=env, cwd=work, stdin=slave, stdout=slave, stderr=subprocess.DEVNULL,
                                   check=True, timeout=5)
                    return os.read(master, 8192).decode() if select.select([master], [], [], 0.1)[0] else ""
                finally:
                    os.close(slave)
                    os.close(master)

            command = "furros-drivers --repair-x11 --check"
            for lang, word in (("ru", "несовместим"), ("en", "incompatible"), ("de", "inkompatibel"),
                               ("es", "incompatible"), ("pl", "niezgodny")):
                message = output(LANG=lang)
                self.assertEqual(message.count(command), 1)
                self.assertIn(word, message)
            self.assertNotIn(command, output("systemd.volatile=overlay"))
            for env in ({"DISPLAY": ":1"}, {"WAYLAND_DISPLAY": "wayland-0"}, {"SSH_CONNECTION": "remote"},
                        {"XDG_SESSION_TYPE": "x11"}):
                self.assertEqual(output(**env), "")
            (folder / "xorg-server-26.1.0-4").rmdir()
            self.assertEqual(output(), "")
            self.assertFalse((folder / "executed").exists())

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
