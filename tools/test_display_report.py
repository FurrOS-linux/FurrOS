import unittest

import display_report as report


class DisplayReportTest(unittest.TestCase):
    def test_private_details_are_not_included(self):
        raw = "Output: 1 DP-1 SecretMonitor42\n  Modes: 1:1920x1080@60 2:2560x1440@144*!\n  Vrr: Automatic\n"
        self.assertEqual(list(report.outputs(raw)), ["output", "mode 2560x1440@144", "Vrr Automatic"])
        self.assertEqual(list(report.events("NVRM: Xid secret\nnvrm: xid /home/name\n")), [("NVRM: Xid", 2)])

    def test_packages(self):
        raw = "nvidia-open-dkms 590.1-1\nlinux-zen-headers 7.3.8-1\nunrelated 1\nkitty 1.2"
        self.assertEqual(dict(report.packages(raw)), {"nvidia-open-dkms": "590.1-1",
                         "linux-zen-headers": "7.3.8-1", "kitty": "1.2"})

    def test_missing_utilities_and_invalid_values(self):
        self.assertEqual(report.run("missing-furros-sample-command"), "")
        self.assertEqual(report.token("/home/private"), "?")
        self.assertEqual(report.token("a\nb"), "?")
        self.assertEqual(list(report.outputs("")), [])
