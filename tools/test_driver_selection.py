"""Driver requests must match actual hardware and report incomplete setup."""
import contextlib
import io
from pathlib import Path
import runpy
import subprocess
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
ARCH = runpy.run_path(str(ROOT / "src/drivers/furros_hw.py"))
UBUNTU = runpy.run_path(str(ROOT / "ubuntu/overlay/usr/lib/furros/drivers/furros_hw.py"))
PASCAL = {"name": "GP107", "vendor": "10de", "device": "1c81"}
RTX = {"name": "GA106", "vendor": "10de", "device": "2503"}


class DriverCommands(unittest.TestCase):
    def setUp(self):
        for stream in (contextlib.redirect_stderr, contextlib.redirect_stdout):
            self.enterContext(stream(io.StringIO()))

    def test_require_legacy_device_before_any_package_request(self):
        for module in (ARCH, UBUNTU):
            legacy = module["legacy_nvidia"]
            with patch.object(subprocess, "run") as call:
                for cards in ([], [{"vendor": "1002"}], [{"vendor": "8086"}], [RTX]):
                    with self.subTest(cards=cards), patch.dict(legacy.__globals__, gpus=lambda: cards):
                        self.assertNotEqual(legacy(["--nvidia-legacy"]), 0)
                        call.assert_not_called()

    def test_arch_mixed_branches_do_not_change_packages(self):
        legacy = ARCH["legacy_nvidia"]
        with patch.dict(legacy.__globals__, gpus=lambda: [PASCAL, RTX]), patch.object(subprocess, "run") as call:
            self.assertNotEqual(legacy(["--nvidia-legacy"]), 0)
            call.assert_not_called()

    def test_apt_policy_is_locale_independent(self):
        def policy(args, **kw):
            self.assertEqual(kw["env"]["LC_ALL"], "C")
            candidate = "535.0" if args[-1] == "nvidia-driver-535" else "(none)"
            return subprocess.CompletedProcess(args, 0, stdout=f"Candidate: {candidate}\n")

        with patch.object(subprocess, "run", policy):
            self.assertEqual(UBUNTU["_pick_nvidia_pkg"]("legacy"), "nvidia-driver-535")
            self.assertIsNone(UBUNTU["_pick_nvidia_pkg"]("open"))

    def test_missing_candidate_never_names_an_unavailable_driver(self):
        plan = UBUNTU["plan"]
        with patch.dict(plan.__globals__, fingerprint_reader=lambda: False, broadcom_wl_wifi=lambda: [],
                        _apt_has=lambda pkg: False):
            result = plan([PASCAL], laptop=False, vm="")
        self.assertTrue(result["missing_driver"])
        self.assertFalse(result["early_kms"])
        self.assertFalse(any(pkg.startswith("nvidia") for pkg in result["packages"]))

    def test_failed_apt_update_stops_before_install(self):
        legacy = UBUNTU["legacy_nvidia"]
        with patch.dict(legacy.__globals__, gpus=lambda: [PASCAL]), \
                patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 100)) as call:
            self.assertEqual(legacy(["--nvidia-legacy"]), 100)
            self.assertIn("update", call.call_args.args[0])
            self.assertEqual(call.call_count, 1)
            call.reset_mock()
            self.assertEqual(UBUNTU["main"](["--install"]), 100)
            self.assertEqual(call.call_count, 1)

    def test_ubuntu_rebuild_errors_propagate(self):
        def run(args, **kw):
            if "update-initramfs" in args:
                self.assertEqual(args[-3:], ["-u", "-k", "all"])
                return subprocess.CompletedProcess(args, 27)
            return subprocess.CompletedProcess(args, 0)

        legacy = UBUNTU["legacy_nvidia"]
        stubs = dict(gpus=lambda: [PASCAL], _apt_has=lambda pkg: True, installed_kernels=lambda: ["linux-generic"],
                     plan=lambda **kw: {"nvidia": None, "notes": [], "packages": [], "early_kms": []},
                     multilib_enabled=lambda: False)
        with patch.dict(legacy.__globals__, stubs), patch.object(subprocess, "run", run):
            self.assertEqual(legacy(["--nvidia-legacy"]), 27)
            self.assertEqual(UBUNTU["main"](["--install"]), 27)
