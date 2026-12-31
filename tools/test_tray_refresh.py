import os
from pathlib import Path
import socket
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/academy"))
try:
    import refresh_tray as tray
finally:
    sys.path.pop(0)


class TrayRefresh(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.hidden = self.root / "furros-lapa-hidden"
        self.enterContext(patch.dict(os.environ, XDG_CONFIG_HOME=tmp.name, DISPLAY=":97", XDG_SESSION_ID=""))
        manager = socket.socket(socket.AF_UNIX)
        self.addCleanup(manager.close)
        (self.root / "systemd").mkdir()
        manager.bind(str(self.root / "systemd/private"))
        self.run_cmd = self.enterContext(patch.object(tray.subprocess, "run"))
        self.run_cmd.return_value.returncode = 0
        self.existing = self.enterContext(patch.object(tray, "existing", return_value=[]))
        self.stop = self.enterContext(patch.object(tray.signal, "pidfd_send_signal"))
        self.enterContext(patch.object(tray.time, "sleep"))

    def test_missing_and_stale(self):
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as old:
            old.bind(str(self.root / "furros-lapa-ready"))
        self.assertEqual(tray.start(self.root, "refresh"), 0)
        cmd = self.run_cmd.call_args.args[0]
        self.assertIn("--property=Restart=on-failure", cmd)
        self.assertIn("--setenv=DISPLAY", cmd)
        self.assertIn("--unit=furros-lapa-center", cmd)

    def test_hidden_and_manual_show(self):
        self.hidden.touch()
        tray.start(self.root, "refresh")
        self.run_cmd.assert_not_called()
        tray.start(self.root, "show")
        self.assertFalse(self.hidden.exists())
        self.run_cmd.assert_called_once()

    def test_disabled_autostart(self):
        (self.root / "autostart").mkdir()
        override = self.root / "autostart/furros-lapa.desktop"
        override.write_text("[Desktop Entry]\nHidden=true\n")
        tray.start(self.root, "refresh")
        self.run_cmd.assert_not_called()
        self.assertIn("Hidden=true", override.read_text())

    def test_next_login(self):
        self.hidden.touch()
        tray.start(self.root, "login")
        self.assertFalse(self.hidden.exists())
        self.run_cmd.assert_called_once()

    def test_sessions_are_isolated(self):
        for sid in ("c1", "25"):
            with patch.dict(os.environ, XDG_SESSION_ID=sid):
                run = tray.session_dir(self.root)
                run.mkdir()
                self.assertEqual(run.name, "furros-session-" + sid)
                self.assertFalse(tray.same_display({"DISPLAY": ":97", "XDG_SESSION_ID": "17"}))
                self.assertTrue(tray.same_display({"XDG_SESSION_ID": sid}))
                tray.start(run, "login")
                args = self.run_cmd.call_args.args[0]
                self.assertIn("--unit=furros-lapa-center-" + sid, args)
                self.assertEqual(args[-2:], [tray.CENTER, "--tray"])
        with patch.dict(os.environ, XDG_SESSION_ID="../escape"):
            self.assertEqual(tray.session_dir(self.root), self.root)

    def test_only_local_active_graphical_sessions(self):
        from types import SimpleNamespace
        def result(text):
            return SimpleNamespace(stdout=text, returncode=0)
        self.run_cmd.side_effect = [
            result("2 1000 alex\n3 1000 alex\n4 1001 dan\n5 1001 dan\n"),
            result("User=1000\nType=x11\nClass=user\nActive=yes\nRemote=no"),
            result("User=1000\nType=tty\nClass=user\nActive=yes\nRemote=no"),
            result("User=1001\nType=x11\nClass=user\nActive=no\nRemote=no"),
            result("User=1001\nType=wayland\nClass=user\nActive=yes\nRemote=no"),
        ]
        self.assertEqual(list(tray.active_sessions()), [("1000", "2"), ("1001", "5")])

    def test_duplicate_refresh_does_not_reuse_transient_units(self):
        with patch.object(tray.sys, "argv", ["refresh_tray.py"]), patch.object(tray.os, "getuid", return_value=0), \
                patch.object(tray.os, "access", return_value=True), patch.object(tray, "active_sessions", return_value=[("1000", "7")]), \
                patch.object(tray.Path, "is_socket", return_value=True), patch.object(tray.Path, "exists", return_value=False), \
                patch.object(tray.Path, "is_dir", return_value=True), patch.object(tray.Path, "is_file", return_value=True):
            for _ in range(2):
                tray.main()
            self.assertEqual(self.run_cmd.call_count, 2)
            for call in self.run_cmd.call_args_list:
                args = call.args[0]
                self.assertEqual(args[-2:], ["--refresh-session", "7"])
                self.assertIn("--machine=1000@.host", args)
                self.assertFalse(any(arg.startswith("--unit=") for arg in args))

    def test_existing_or_starting(self):
        for state in (b"ready", b"waiting", b"unknown"):
            with patch.object(tray, "probe", return_value=state):
                tray.start(self.root, "refresh")
        self.run_cmd.assert_not_called()

    def test_legacy_waits_for_confirmed_tray(self):
        self.existing.return_value = [99]
        with patch.object(tray, "probe", return_value=b"waiting"):
            self.assertEqual(tray.start(self.root, "refresh"), 1)
        self.stop.assert_not_called()
        with patch.object(tray, "probe", return_value=b"ready"):
            self.assertEqual(tray.start(self.root, "refresh"), 0)
        self.stop.assert_not_called()
        self.run_cmd.assert_not_called()
        with patch.object(tray, "probe", side_effect=[b"absent", b"waiting", b"ready"]):
            self.assertEqual(tray.start(self.root, "refresh"), 0)
        self.stop.assert_called_once_with(99, tray.signal.SIGTERM)

    def test_failed_launch_preserves_legacy(self):
        self.existing.return_value = [99]
        self.run_cmd.return_value.returncode = 1
        self.assertEqual(tray.start(self.root, "refresh"), 1)
        self.stop.assert_not_called()
