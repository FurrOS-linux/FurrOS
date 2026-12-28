import contextlib
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import display_report as report


class DisplayReportTest(unittest.TestCase):
    def test_nvidia_xorg_abi_is_not_a_dkms_failure(self):
        errors = report.xorg_errors(
            '[2026-12-26 21:24:36] (EE) NVIDIA: Use the -ignoreABI option to override this check.\n'
            '(EE) Failed to load module "nvidia" (module requirement mismatch, 0)\n'
            '(EE) Failed to load module "nouveau" (module does not exist, 0)\n'
            '(EE) AddScreen/ScreenInit failed for driver 0\n'
        )
        self.assertEqual(errors, {"nvidia-xorg-abi": 2, "nvidia-module": 1, "driver-abi": 1, "screen-init": 1})
        self.assertNotIn("nvidia-xorg-abi", report.xorg_errors(
            '(EE) Failed to load module "dummy" (module requirement mismatch, 0)'))
        packages = ("xorg-server 26.1.0-4\nxorg-server-common 26.1.0-4\n"
                    "xf86-input-libinput 1.5.0-3\nnvidia-580xx-utils 580.196.11-1")
        pkgs = dict(report.packages(packages))
        self.assertEqual(len(pkgs), 4)
        self.assertIn("--repair-x11 --check", report.recovery_hint(pkgs, []))
        hint = report.recovery_hint(pkgs, ["systemd.volatile=overlay", "root=sensitive"])
        self.assertIn("Temporary snapshot", hint)
        self.assertNotIn("--repair", hint)
        self.assertNotIn("sensitive", hint)
        for key in pkgs:
            self.assertFalse(report.recovery_hint({**pkgs, key: "unknown"}, []))

    def test_private_details_are_not_included(self):
        raw = "Output: 1 DP-1 SecretMonitor42\n  Modes: 1:1920x1080@60 2:2560x1440@144*!\n  Vrr: Automatic\n"
        self.assertEqual(list(report.outputs(raw)), ["output", "mode 2560x1440@144", "Vrr Automatic"])
        self.assertEqual(list(report.events("NVRM: Xid secret\nnvrm: xid /home/name\n")), [("NVRM: Xid", 2)])

    @unittest.skipUnless(os.name == "posix", "uses Linux file types")
    def test_xorg_finds_errors_without_echoing_log_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory / "Xorg.0.log").write_text(
                '(WW) warning, (EE) error, (NI) not implemented\n'
                '(II) no screens found\n'
                '(EE) NVIDIA: Failed to initialize the NVIDIA kernel module. /home/private\n'
                '(EE) Failed to load module "nvidia" (module does not exist, 0)\n'
                '(EE) no screens found(EE)\n'
            )
            old = directory / "Xorg.1.log"
            old.write_text("(EE) API mismatch\n")
            os.utime(old, (10, 10))
            (directory / "Xorg.0.log.old").write_text("(EE) Permission denied\n")
            (directory / "Xorg.2.log").symlink_to(directory / "Xorg.0.log")
            os.mkfifo(directory / "Xorg.3.log")
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                report.xorg_logs([("system", directory)], 100)
            text = out.getvalue()
            for item in ["nvidia-init 1", "nvidia-module 1", "no-screens 1", "readable logs since boot 1"]:
                self.assertIn(item, text)
            for item in ["nvidia-version", "server-permission", "/home", "private", tmp, "kernel module"]:
                self.assertNotIn(item, text)

    def test_distinct_graphics_failures(self):
        errors = report.xorg_errors(
            "(EE) open /dev/dri/card0: Permission denied\n"
            "(EE) module ABI major version does not match\n"
            "(EE) Parse error on line 73 of /etc/example\n"
            "(EE) Caught signal 11\n"
        )
        self.assertEqual(errors, {"server-permission": 1, "configuration": 1, "driver-abi": 1, "server-crash": 1})

    def test_packages(self):
        raw = "nvidia-open-dkms 590.1-1\nlinux-zen-headers 7.3.8-1\nunrelated 1\nkitty 1.2"
        self.assertEqual(dict(report.packages(raw)), {"nvidia-open-dkms": "590.1-1",
                         "linux-zen-headers": "7.3.8-1", "kitty": "1.2"})

    def test_all_kernel_packages_and_headers(self):
        names = [name + suffix for name in ("linux", "linux-zen", "linux-lts", "linux-cachyos", "linux-furros")
                 for suffix in ("", "-headers")]
        raw = "\n".join(f"{name} 7.3.10-3" for name in names + ["linux-cachyos-extra", "linux-firmware"])
        self.assertEqual(dict(report.packages(raw)), dict.fromkeys(names, "7.3.10-3"))

    def test_missing_utilities_and_invalid_values(self):
        self.assertEqual(report.run("missing-furros-sample-command"), "")
        self.assertEqual(report.token("/home/private"), "?")
        self.assertEqual(report.token("a\nb"), "?")
        self.assertEqual(list(report.outputs("")), [])

    def test_previous_boot_never_mixes_in_current_state(self):
        def command(*args):
            self.assertEqual(args[0], "journalctl")
            self.assertEqual(args[args.index("-b") + 1], "-1")
            if "-k" in args:
                return ("nvidia: module verification failed: key missing - tainting kernel\n"
                        "[drm] Initialized nvidia-drm 0.0.0 for 0000:01:00.0 on minor 1\n")
            if "sddm.service" in args:
                return "Failed to read display number from pipe /home/secret/session"
            return ""

        out = io.StringIO()
        with patch.object(report, "run", side_effect=command), contextlib.redirect_stdout(out):
            report.main(["--previous"])
        text = out.getvalue()
        self.assertIn("previous -1", text)
        self.assertIn("nvidia-signature-warning 1", text)
        self.assertIn("nvidia-drm-ready 1", text)
        self.assertIn("xorg-failed 1", text)
        self.assertNotIn("kernel-rejected-key", text)
        for value in ("0000:", "secret", "nvidia loaded", "default target"):
            self.assertNotIn(value, text)

    def test_current_boot_and_missing_journals(self):
        out = io.StringIO()
        with patch.object(report, "run", return_value="") as call, contextlib.redirect_stdout(out):
            report.journal(False)
        for c in call.call_args_list:
            self.assertEqual(c.args[c.args.index("-b") + 1], "0")
        self.assertIn("display-manager no readable entries", out.getvalue())
        self.assertNotIn("journal available", out.getvalue())

    def test_manager_ignores_paths_and_unknown_properties(self):
        out = io.StringIO()
        fields = "Id=sddm.service\nActiveState=failed\nResult=exit-code\nUser=secret\nSubState=/home/name"
        with patch.object(report, "run", side_effect=["graphical.target", fields]), contextlib.redirect_stdout(out):
            report.manager()
        text = out.getvalue()
        for value in ("graphical.target", "sddm.service", "failed", "exit-code", "SubState ?"):
            self.assertIn(value, text)
        self.assertNotIn("secret", text)
        self.assertNotIn("/home", text)

    def test_disconnected_hdmi_and_connected_displayport(self):
        out = io.StringIO()
        with tempfile.TemporaryDirectory() as tmp, contextlib.redirect_stdout(out):
            for name, state in (("HDMI-A-1", "disconnected"), ("DP-1", "connected")):
                connector = Path(tmp) / ("card1-" + name)
                connector.mkdir()
                (connector / "status").write_text(state)
                (connector / "edid").write_text("private")
            report.connections(Path(tmp))
        self.assertIn("card1-HDMI-A-1 disconnected ?", out.getvalue())
        self.assertIn("card1-DP-1 connected ?", out.getvalue())
        self.assertNotIn("private", out.getvalue())
