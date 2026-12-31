import importlib.util
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

path = Path(__file__).resolve().parents[1] / "src/wallpapers/furros_wallpaper_guard.py"
spec = importlib.util.spec_from_file_location("wallpaper_guard", path)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


class WallpaperGuardTest(unittest.TestCase):
    def test_lock_and_logout(self):
        self.assertTrue(guard.session_hidden("Active=yes\nLockedHint=yes"))
        self.assertTrue(guard.session_hidden("Active=no"))
        self.assertFalse(guard.session_hidden("Active=yes\nLockedHint=no"))
        self.assertIsNone(guard.session_hidden(None))

    def test_xfce_locks_without_logind_hint(self):
        with patch.dict(guard.os.environ, XDG_CURRENT_DESKTOP="XFCE"):
            with patch.object(guard, "read", side_effect=[
                "Active=yes\nLockedHint=no", "The screensaver is active\nThe screensaver is not inhibited",
                "Active=yes\nLockedHint=no", "The screensaver is inactive",
            ]):
                self.assertTrue(guard.session_visibility("c1"))
                self.assertFalse(guard.session_visibility("c1"))

    def test_screensaver_never_cancels_logind_lock(self):
        with patch.dict(guard.os.environ, XDG_CURRENT_DESKTOP="XFCE"):
            with patch.object(guard, "read", return_value="Active=no") as read:
                self.assertTrue(guard.session_visibility("c2"))
                read.assert_called_once()
            with patch.object(guard, "read", return_value=None):
                self.assertIsNone(guard.session_visibility(None))

    def test_monitors(self):
        self.assertIsNone(guard.x_monitors(None))
        self.assertEqual(guard.x_monitors("Monitors: 0\n"), ())
        self.assertTrue(guard.x_hidden("_NET_WM_STATE_FULLSCREEN"))
        self.assertFalse(guard.x_hidden("_NET_WM_STATE_MAXIMIZED_VERT"))
        self.assertTrue(guard.x_hidden("_NET_WM_STATE_MAXIMIZED_VERT, _NET_WM_STATE_MAXIMIZED_HORZ"))

    def test_disconnect(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertIsNone(guard.outputs(root))
            hdmi = root / "card1-HDMI-A-1"
            hdmi.mkdir()
            (hdmi / "status").write_text("connected")
            self.assertEqual(guard.outputs(root), (hdmi.name,))
            (hdmi / "dpms").write_text("Off")
            self.assertEqual(guard.outputs(root), ())
            (hdmi / "status").write_text("disconnected")
            self.assertEqual(guard.outputs(root), ())

    def test_failed_pause_keeps_previous_hold_until_retry(self):
        calls = []
        prev = {"session": True}
        desired = {"session": False, "display": True}

        def send(*args):
            calls.append(args)
            return len(calls) != 1

        guard.reconcile(prev, desired, send)
        self.assertEqual(prev, {"session": True})
        guard.reconcile(prev, desired, send)
        self.assertEqual(calls, [("--pause", "display"), ("--pause", "display"), ("--resume", "session")])

    def test_no_intermediate_resume_or_retry_loss(self):
        calls = []
        prev = {"session": True}

        def send(*args):
            calls.append(args)
            return True

        desired = {"session": False, "covered": True, "display": None}
        guard.reconcile(prev, desired, send)
        guard.reconcile(prev, desired, send)
        self.assertEqual(calls, [("--pause", "covered"), ("--resume", "session")])
        guard.reconcile(prev, {"covered": False}, lambda *a: False)
        self.assertTrue(prev["covered"])
