import os
from pathlib import Path
import subprocess
import tempfile
import unittest

HELPER = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin/furros-clipboard"


@unittest.skipUnless(os.name == "posix", "requires bash")
class ClipboardTest(unittest.TestCase):
    def test_setup_respects_custom_bindings(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, XDG_CONFIG_HOME=tmp)
            subprocess.run(["bash", HELPER, "--setup"], check=True, env=env)
            path, = Path(tmp).rglob("custom")
            self.assertIn('(modifiers: [Super, Ctrl], key: "v"): Spawn("/usr/local/bin/furros-clipboard")', path.read_text())
            self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            path.write_text("custom")
            subprocess.run(["bash", HELPER, "--setup"], check=True, env=env)
            self.assertEqual(path.read_text(), "custom")

    def test_dangling_symlink_is_preserved(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp) / "cosmic/com.system76.CosmicSettings.Shortcuts/v1"
            directory.mkdir(parents=True)
            custom = directory / "custom"
            custom.symlink_to("user-shortcuts")
            subprocess.run(["bash", HELPER, "--setup"], check=True, env=dict(os.environ, XDG_CONFIG_HOME=tmp))
            self.assertTrue(custom.is_symlink())
            self.assertFalse((directory / "user-shortcuts").exists())

    def test_first_login_after_upgrade_only_offers_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            state = home / "furros"
            state.mkdir()
            for marker in ("look-done-cosmic", "academy-shown"):
                (state / marker).touch()
            env = dict(PATH="/usr/bin:/bin", XDG_CONFIG_HOME=tmp, HOME=tmp, LOGIN_CHIME="0")
            first = (HELPER.parent / "furros-firstrun").read_text()
            first = first.replace("conf=/etc/furros/settings.conf", 'conf="$HOME/no-settings"')
            first = first.replace("/usr/local/bin/furros-clipboard", 'bash "$HELPER"')
            env["HELPER"] = str(HELPER)
            first = first.replace("desk=$(furros-desktop", "desk=$(echo cosmic")
            subprocess.run(["bash", "-c", first], env=env, check=True)
            path, = home.rglob("custom")
            self.assertTrue((state / "clipboard-configured").exists())
            path.unlink()
            subprocess.run(["bash", "-c", first], env=env, check=True)
            self.assertFalse(path.exists())

    def test_flatpak_precedes_copyq_and_never_starts_an_extra_instance(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "timeout").symlink_to("/usr/bin/timeout")
            for name in ("flatpak", "copyq"):
                binary = directory / name
                binary.write_text('#!/bin/sh\necho "$0 $@" >> "$LOG"\n')
                binary.chmod(0o755)
            log = directory / "calls"
            subprocess.run(["/usr/bin/bash", HELPER], env=dict(PATH=tmp, LOG=str(log)), check=True)
            self.assertEqual(log.read_text().splitlines(), [
                f"{tmp}/flatpak info io.github.k33wee.clippy-land",
                f"{tmp}/flatpak run io.github.k33wee.clippy-land --toggle",
            ])

    def test_backends_and_absent(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(PATH=tmp)
            for binary, expected in (("notify-send", "Clippy Land"), ("copyq", "toggle"),
                                     ("cosmic-applet-clippy-land", "--toggle")):
                script = Path(tmp) / binary
                script.write_text('#!/bin/sh\necho "$@"\n')
                script.chmod(0o755)
                r = subprocess.run(["/usr/bin/bash", HELPER], env=env, capture_output=True, text=True)
                self.assertIn(expected, r.stdout)
                self.assertEqual(r.returncode, int(binary == "notify-send"))
