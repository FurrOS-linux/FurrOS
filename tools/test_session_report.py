from pathlib import Path
import runpy
import tempfile
import unittest

report = runpy.run_path(str(Path(__file__).resolve().parents[1] / "profile/airootfs/usr/local/bin/furros-session-report"))


class DesktopInventoryTest(unittest.TestCase):
    def test_exact_game(self):
        item = {"exec": "steam steam://rungameid/2400160", "icon": "steam_icon_2400160"}
        self.assertEqual(report["inspect"]("Glyphica.desktop", item, {item["icon"]})[1], "steam_app_2400160")
        item["exec"] += "-extra"
        self.assertIsNone(report["inspect"]("Glyphica.desktop", item, set())[1])

    def test_never_replace_local_entry(self):
        item = {"exec": "/opt/incy/bin/incy", "icon": "incy"}
        self.assertEqual(len(report["inspect"]("incy.desktop", item, set())[0]), 2)
        item["startupwmclass"] = "preferred"
        self.assertIsNone(report["inspect"]("opencode.desktop", item, set())[1])

    def test_precedence_and_refresh(self):
        with tempfile.TemporaryDirectory() as tmp:
            roots = [Path(tmp) / s for s in ("local", "system")]
            a, b = [root / "applications/test.desktop" for root in roots]
            for p in (a, b):
                p.parent.mkdir(parents=True)
            data = "[Desktop Entry]\nType=Application\nName=Test\nExec=true\n"
            b.write_text(data)
            self.assertEqual(list(report["entries"](roots))[0][1], b)
            a.write_text(data + "Hidden=true\n")
            self.assertEqual(list(report["entries"](roots)), [])
            a.write_text(data + "Icon=example\n")
            self.assertEqual(list(report["entries"](roots))[0][2]["icon"], "example")
            a.unlink()
            self.assertEqual(list(report["entries"](roots))[0][1], b)


class LoginTest(unittest.TestCase):
    def test_cosmic_autologin_diagnosis_is_read_only(self):
        import os
        from unittest.mock import patch

        check = report["cosmic_login_hint"]
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            root = Path(tmp)
            file = root / "etc/greetd/cosmic-greeter.toml"
            file.parent.mkdir(parents=True)
            data = '[initial_session]\nuser="private"\ncommand="/usr/bin/start-cosmic"\n'
            file.write_text(data)
            self.assertEqual(check(root, "xfce", "sddm.service"), "")
            old = check(root, "cosmic", "cosmic-greeter.service")
            self.assertIn("initial_session", old)
            self.assertNotIn("private", old)
            self.assertEqual(file.read_text(), data)
            for cmd in ("/usr/bin/env XDG_SESSION_TYPE=wayland /usr/bin/start-cosmic", "custom"):
                file.write_text(data.replace("/usr/bin/start-cosmic", cmd))
                self.assertEqual(check(root, "cosmic", "greetd.service"), "")
            file.write_text("invalid")
            self.assertEqual(check(root, "cosmic", "greetd.service"), "")
            os.environ.update(XDG_CURRENT_DESKTOP="COSMIC", XDG_SESSION_TYPE="tty",
                              WAYLAND_DISPLAY="private")
            self.assertIn("XDG_SESSION_TYPE=tty", check(root, "unknown", "unknown"))
            self.assertNotIn("private", check(root, "unknown", "unknown"))

    def test_graphical_session_already_installed(self):
        hint = report["login_hint"]
        sessions = [("xsessions", "xfce", "available")]
        target = "graphical.target"
        self.assertIn("Console-only", hint("console", "multi-user.target", {}, []))
        self.assertIn("text mode", hint("xfce", "multi-user.target", {}, sessions))
        self.assertIn("inactive", hint("xfce", target, {"ActiveState": "inactive"}, sessions))
        self.assertIn("disabled", hint("xfce", target, {"LoadState": "not-found"}, sessions))
        self.assertIn("sddm.service", hint("xfce", target, {"ActiveState": "failed", "Id": "sddm.service"}, sessions))
        self.assertIn("does not confirm", hint("console", target, {"ActiveState": "active"}, sessions))
        self.assertIn("Could not confirm", hint("xfce", target, {}, sessions))
        self.assertIn("No desktop sessions", hint("xfce", target, {}, []))

    def test_login_does_not_run_launchers_or_print_private_fields(self):
        from contextlib import redirect_stdout
        from io import StringIO
        from unittest.mock import patch
        import sys

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = {
                "etc/furros/settings.conf": "DESKTOP=xfce\nSECRET=sensitive",
                "usr/share/xsessions/xfce.desktop": f'[Desktop Entry]\nExec="{sys.executable}" -c sensitive',
                "usr/share/xsessions/hidden.desktop": "[Desktop Entry]\nHidden=true\nExec=test",
                "usr/share/wayland-sessions/foo.desktop": "[Desktop Entry]\nExec=/no/such/file",
                "usr/share/wayland-sessions/bar.desktop": "[Desktop Entry]\nExec=\"bad",
                "proc/cmdline": "nomodeset systemd.volatile=overlay root=sensitive",
                "sys/class/drm/card1-HDMI-A-1/status": "connected",
                "sys/module/nvidia_drm/parameters/modeset": "Y",
            }
            for name, value in data.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(value)
            output = StringIO()
            patches = ["graphical.target", "Id=sddm.service\nActiveState=active\nExtra=sensitive"]
            with patch.dict(report["login"].__globals__, systemctl=lambda *args: patches.pop(0)):
                with redirect_stdout(output):
                    report["login"](root)
            text = output.getvalue()
            for item in ["selection: xfce", "xsessions/xfce: available", "foo: Exec unavailable",
                         "bar: unreadable", "Temporary snapshot", "nomodeset", "card1-HDMI-A-1 connected", "modeset: Y"]:
                self.assertIn(item, text)
            self.assertNotIn("sensitive", text)
            self.assertNotIn("hidden", text)
