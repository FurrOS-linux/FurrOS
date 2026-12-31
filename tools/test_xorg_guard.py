import contextlib
import importlib.util
import io
import unittest
from pathlib import Path
from unittest.mock import patch, Mock

src = Path(__file__).resolve().parents[1] / "src/update-center/xorg_guard.py"
spec = importlib.util.spec_from_file_location("xorg_guard", src)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


class XorgGuardTests(unittest.TestCase):
    def setUp(self):
        self.current = {
            guard.SERVER: ("21.1.26-1", "25.2"),
            guard.DRIVER: ("580.196.11-1", None),
        }
        self.selected = {**self.current, guard.SERVER: ("26.1.0-4", "28.0")}
        self.queries = []
        mock = patch.object(guard, "query", self.pacman)
        mock.start()
        self.addCleanup(mock.stop)

    def pacman(self, *args):
        self.queries.append(args)
        if args == ("-Qq",):
            return "\n".join(self.current)
        mode, name = args[0], args[-1]
        self.assertIn(mode, ("-Qi", "-Sp"))
        version, major = (self.current if mode == "-Qi" else self.selected)[name]
        provides = f"X-ABI-VIDEODRV_VERSION={major} X-ABI-XINPUT_VERSION=26.0" if major else ""
        if mode == "-Sp":
            return f"other 1.0-1\n{name} {version} {provides}\n"
        return f"Name            : {name}\nVersion         : {version}\nProvides        : {provides}\n"

    def test_xorg_only_upgrade_stops_without_partial_upgrade(self):
        with self.assertRaisesRegex(ValueError, "26.1.0-4.*ABI 28.*580.196.11-1"):
            guard.check([guard.SERVER])

    def test_existing_x11_session_checks_installed_pair_without_sync(self):
        guard.main(["--check-x11"])
        self.current[guard.SERVER] = self.selected[guard.SERVER]
        with self.assertRaisesRegex(ValueError, "furros-drivers --display-report"):
            guard.main(["--check-x11"])
        del self.current[guard.DRIVER]
        guard.main(["--check-x11"])
        self.assertNotIn("-Sp", [args[0] for args in self.queries])

    def test_legacy_install_not_yet_in_local_db(self):
        self.current = {guard.SERVER: self.selected[guard.SERVER]}
        with self.assertRaisesRegex(ValueError, "incompatible"):
            guard.check([guard.DRIVER])
        self.current.clear()
        with self.assertRaisesRegex(ValueError, "incompatible"):
            guard.check([guard.DRIVER, guard.SERVER])

    def test_actual_transaction_not_sync_database_decides(self):
        guard.check([guard.DRIVER])
        self.assertNotIn(("-Sp", "--print-format", "%n %v %P", "--noconfirm", guard.SERVER), self.queries)
        self.selected[guard.DRIVER] = ("580.196.12-2", None)
        with self.assertRaisesRegex(ValueError, "not been verified"):
            guard.check([guard.SERVER, guard.DRIVER])
        with self.assertRaisesRegex(ValueError, "incompatible"):
            guard.check([guard.SERVER])

    def test_other_drivers_and_xwayland(self):
        guard.check(["xorg-server-common", "xorg-xwayland", "xf86-input-libinput"])
        self.assertEqual(self.queries, [])
        del self.current[guard.DRIVER]
        guard.check([guard.SERVER])
        self.current.clear()
        guard.check([guard.DRIVER])

    def test_existing_mismatch_warns_but_does_not_prevent_repairs(self):
        self.current = dict(self.selected)
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            guard.check([guard.SERVER])
        self.assertIn("incompatible", stderr.getvalue())
        self.selected[guard.SERVER] = ("21.1.26-1", "25.2")
        guard.check([guard.SERVER])

    def test_missing_abi_and_malformed_versions(self):
        self.selected[guard.SERVER] = ("26.1.0-4", None)
        with self.assertRaisesRegex(ValueError, "ABI"):
            guard.check([guard.SERVER])
        with self.assertRaises(ValueError):
            guard.affected("unknown", 28)
        self.assertTrue(guard.affected("1:580.196.11-1.1", 28))
        self.assertFalse(guard.affected("580.196.11-1", 25))

    def test_no_assumption_about_future_driver_patches(self):
        self.selected[guard.DRIVER] = ("580.200-1", None)
        self.current = dict(self.selected)
        with self.assertRaisesRegex(ValueError, "not been verified"):
            guard.main(["--check-x11"])
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            guard.check([guard.SERVER])
        self.assertIn("not been verified", stderr.getvalue())
        self.selected[guard.DRIVER] = ("580.196.11-1", None)
        with self.assertRaisesRegex(ValueError, "incompatible"):
            guard.check([guard.DRIVER])
        self.selected[guard.SERVER] = ("21.1.26-1", "25.2")
        guard.check([guard.SERVER])

    def test_ambiguous_or_malformed_video_abi(self):
        for value in ("0", "25.", "25.2.0", "25.x", "25.2 X-ABI-VIDEODRV_VERSION=28"):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "ABI"):
                guard.abi("X-ABI-VIDEODRV_VERSION=" + value)

    def test_pacman_default_and_custom_hook_dirs(self):
        for dirs, expect_default in [("/etc/pacman.d/hooks/\n", True), ("/srv/custom\n", False)]:
            out = io.StringIO()
            with patch.object(guard.subprocess, "run", return_value=Mock(stdout=dirs)), contextlib.redirect_stdout(out):
                guard.main(["--hook-dirs"])
            lines = out.getvalue().splitlines()
            self.assertEqual("--hookdir=/etc/pacman.d/hooks" in lines, expect_default)
            self.assertEqual(lines[-1], f"--hookdir={src.parent.resolve()}")

    def test_unversioned_aur_build_is_not_offered_on_abi_28(self):
        with self.assertRaisesRegex(ValueError, "AUR"):
            guard.main(["--aur"])
        self.selected = dict(self.current)
        guard.main(["--aur"])
