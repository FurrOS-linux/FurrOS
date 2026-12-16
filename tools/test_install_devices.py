"""Cross-platform device plan checks. Rust identity and shrink tests exercise the write guards."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/furros_data"))
import installer_cli as planner


@unittest.skipUnless(planner.BINARY.is_file(), "build the Rust backend first")
class DevicePlans(unittest.TestCase):
    def test_shrink_is_bound_to_the_source_and_esp(self):
        plan = dict(mode="alongside", desktop="xfce", disk="/dev/sda", esp="/dev/sda1",
                    shrink=dict(part="/dev/sda3", bytes=500 << 30))
        self.assertEqual(planner.validate(plan, True)["targets"], ["/dev/sda", "/dev/sda1", "/dev/sda3"])
        for invalid in [plan["disk"], plan["esp"], "/dev/../etc"]:
            with self.assertRaises(planner.PlanningError):
                planner.validate(dict(plan, shrink=dict(part=invalid, bytes=500 << 30)), True)

    def test_manual_boot_device_is_part_of_confirmation(self):
        plan = dict(mode="manual", desktop="xfce", disk="/dev/vda", encrypt=True,
                    root_part="/dev/vda3", boot_part="/dev/vda2", esp="/dev/vda1",
                    manual_luks_format=["/dev/vda3", "/dev/vda2"])
        self.assertEqual(planner.validate(plan, True)["targets"], ["/dev/vda3", "/dev/vda2", "/dev/vda1"])
        with self.assertRaises(planner.PlanningError):
            planner.validate(dict(plan, boot_part="/dev/vda4"), True)

    def test_live_limit_is_independent_of_online_limit(self):
        size = 1024086507520
        self.assertEqual((size - 976320835584) >> 30, 44)
        result = planner.call("--shrink", dict(size=size, bytes=500 << 30, min=300 << 30))
        self.assertEqual(result["new"], (size - (500 << 30)) // (1 << 20) * (1 << 20))
        for give, minimum in [(500, 450), (500, 0), (680, 274), (19, 300)]:
            with self.assertRaises(planner.PlanningError):
                planner.call("--shrink", dict(size=size, bytes=give << 30, min=minimum << 30))
