"""Opt-in user-manager integration test using only disposable sleep units."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import uuid

BIN = Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin"


class WallpaperTests(unittest.TestCase):
    def test_no_process_name_kills(self):
        for name in ("furros-wallpaper", "furros-set-wallpaper"):
            script = (BIN / name).read_text()
            self.assertNotRegex(script, r"\b(pkill|killall)\b")
            subprocess.run(["bash", "-n", BIN / name], check=True)

    def test_explicit_picture_overrides_video_and_missing_is_visible(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "furros").mkdir()
            (root / "systemctl").write_text("#!/bin/sh\necho ActiveState=inactive\n")
            (root / "systemctl").chmod(0o755)
            video = root / "test file.mp4"
            video.touch()
            (root / "system.conf").write_text(f"WALLPAPER_VIDEO={video}\n")
            user = root / "furros/wallpaper.conf"
            script = root / "controller"
            script.write_text((BIN / "furros-wallpaper").read_text().replace(
                "/etc/furros/settings.conf", str(root / "system.conf")))

            def status():
                return subprocess.check_output(
                    ["bash", script, "--status"],
                    env=dict(os.environ, PATH=work + ":" + os.environ["PATH"], WAYLAND_DISPLAY="qa",
                             XDG_RUNTIME_DIR=work, XDG_CONFIG_HOME=work), text=True, timeout=5)

            self.assertIn("Source=system\nDesired=video", status())
            user.write_text("WALLPAPER=/tmp/custom.png\n")
            self.assertIn("Source=user\nDesired=static", status())
            user.write_text(f"WALLPAPER_VIDEO={video}\n")
            self.assertIn("Desired=video\nPlayer=idle", status())
            video.unlink()
            self.assertIn("Desired=missing\nPlayer=idle", status())

    def test_cosmic_uses_the_same_config_root_and_controller(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            image = root / "picture.png"
            video = root / "animation.mp4"
            image.touch()
            video.touch()
            for name, body in [("furros-desktop", "echo COSMIC"),
                               ("furros-wallpaper", 'printf "%s\\n" "$@" >"$HOME/request"')]:
                cmd = root / name
                cmd.write_text("#!/bin/sh\n" + body + "\n")
                cmd.chmod(0o755)
            config = root / "custom config"
            env = dict(os.environ, HOME=work, XDG_CONFIG_HOME=str(config),
                       PATH=work + ":" + os.environ["PATH"])
            helper = root / "assets"
            helper.write_text("#!/usr/bin/python3\nimport json,sys\nassert sys.argv[1]=='--json-string'\n"
                              "print(json.dumps(sys.argv[2]))\n")
            helper.chmod(0o755)
            setter = root / "set-wallpaper"
            setter.write_text((BIN / "furros-set-wallpaper").read_text().replace(
                "/usr/lib/furros/wallpapers/furros-wallpaper-assets", str(helper)))
            subprocess.run(["bash", setter, image, video],
                           check=True, timeout=10, env=env, capture_output=True)
            self.assertEqual((root / "request").read_text().splitlines(), ["--apply", str(video)])
            self.assertEqual((config / "furros/wallpaper.conf").read_text(),
                             f"WALLPAPER={image}\nWALLPAPER_VIDEO={video}\n")
            for suffix in ("", ".Dark", ".Light"):
                bg = config / "cosmic" / ("com.system76.CosmicBackground" + suffix) / "v1"
                self.assertIn(str(image), (bg / "all").read_text())
                self.assertEqual((bg / "same-on-all").read_text(), "true\n")
            self.assertFalse((root / ".config").exists())

    @unittest.skipUnless(os.environ.get("FURROS_TEST_USER_UNITS") == "1", "needs a user systemd instance")
    def test_session_ownership(self):
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "controller"
            source = (BIN / "furros-wallpaper").read_text()
            worker = "/usr/local/bin/furros-wallpaper --render"
            self.assertEqual(source.count(worker), 1)
            script.write_text(source.replace(worker, "/usr/bin/sleep 90"))
            first, second = ["test" + uuid.uuid4().hex for _ in range(2)]

            def call(display, *args):
                return subprocess.run(["bash", script, *args], check=True, timeout=20,
                                      env=dict(os.environ, WAYLAND_DISPLAY=display),
                                      text=True, stdout=subprocess.PIPE).stdout

            def pid(display):
                return subprocess.check_output(["systemctl", "--user", "show", "-p", "MainPID",
                                                "--value", f"furros-wallpaper@{display}.service"],
                                               text=True).strip()

            try:
                call(first)
                call(second)
                a, b = pid(first), pid(second)
                self.assertNotIn(a, ("", "0", b))
                with ThreadPoolExecutor(max_workers=4) as pool:
                    list(pool.map(call, [first] * 8))
                self.assertEqual(pid(first), a)
                call(first, "--game-start")
                self.assertIn("FreezerState=frozen", call(first, "--status"))
                call(first, "--apply")
                self.assertNotEqual(pid(first), a)
                self.assertIn("FreezerState=frozen", call(first, "--status"))
                call(first, "--pause")
                call(first, "--pause", "display")
                call(first, "--game-end")
                self.assertIn("FreezerState=frozen", call(first, "--status"))
                call(first, "--resume", "display")
                self.assertIn("PauseReason=user", call(first, "--status"))
                call(first, "--resume")
                self.assertIn("FreezerState=running", call(first, "--status"))
                call(first, "--stop")
                call(first, "--game-end")
                self.assertEqual(pid(first), "0")
                self.assertEqual(pid(second), b)
            finally:
                for display in (first, second):
                    call(display, "--stop")
                    (Path(os.environ["XDG_RUNTIME_DIR"]) / f"furros-wallpaper@{display}.service.lock").unlink(missing_ok=True)
