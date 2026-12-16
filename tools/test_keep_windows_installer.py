"""Exercise the actual Rust Windows guard and GPT recipe without writing devices."""
import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/furros_data"))
import installer_cli as planner

CAP = {
    "disk": "/dev/vda", "source": "/dev/vda3", "device": "252:3", "size": 1 << 30,
    "partuuid": "f99bbc7e-aaf6-4d28-9a9d-b65b7bf901d1",
}
ESP = "/dev/vda1"
BASE_PLAN = {
    "mode": "alongside", "disk": CAP["disk"], "esp": ESP, "desktop": "xfce",
    "filesystem": "btrfs", "kernel": "linux", "offline": True,
    "username": "tester", "password": "fixture-password",
}
WINDOWS_TYPE = "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"
ROOT_TYPE = "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709"
UEFI_TABLE = {
    "label": "gpt", "id": "150304AB-86BA-40CF-994D-3AB261D02E21", "device": CAP["disk"],
    "sectorsize": 512,
    "partitions": [
        {"node": ESP, "start": 2048, "size": 1048576, "type": "C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "uuid": "fake-esp"},
        {"node": CAP["source"], "start": 1050624, "size": 2097152, "type": WINDOWS_TYPE,
         "uuid": CAP["partuuid"]},
    ],
}
GAP = (4194304, 4194304 + 30 * (1 << 30) // 512 - 1, 512)


@unittest.skipUnless(planner.BINARY.is_file(), "build the Rust installer planner first")
class ProtectedWindowsTests(unittest.TestCase):
    def test_guarded_plans_require_free_space_on_the_source_disk(self):
        plan = planner.validate(BASE_PLAN, True, CAP)
        self.assertEqual(plan["targets"], [CAP["disk"], ESP])
        for changed in (
            {"mode": "whole"}, {"mode": "manual"}, {"disk": "/dev/vdb"}, {"esp": CAP["source"]},
            {"shrink": {"part": CAP["source"], "bytes": 25 << 30}},
        ):
            with self.subTest(changed=changed), self.assertRaises(planner.PlanningError):
                planner.validate(dict(BASE_PLAN, **changed), True, CAP)
        with self.assertRaises(planner.PlanningError):
            planner.call("--preflight", dict(BASE_PLAN, _keep_windows=None))

    def test_without_boot_parameter_uses_ordinary_modes(self):
        self.assertEqual(planner.validate(dict(BASE_PLAN, mode="whole"), True)["targets"], [CAP["disk"]])
        shrink = dict(BASE_PLAN, shrink={"part": CAP["source"], "bytes": 28 << 30})
        self.assertEqual(planner.validate(shrink, True)["targets"], [CAP["disk"], ESP, CAP["source"]])

    def test_preserves_windows_and_efi_geometry_before_creating_filesystems(self):
        first, last, unit = GAP
        request = dict(disk=CAP["disk"], esp=ESP, first=first, last=last, unit=unit,
                       inside=True, windows_node=CAP["source"], windows_uuid=CAP["partuuid"],
                       preserve=UEFI_TABLE)
        recipe = planner.call("--alongside", request)
        self.assertEqual(recipe["cmd"][0], "sgdisk")
        self.assertNotIn(CAP["source"], recipe["cmd"])
        after = copy.deepcopy(UEFI_TABLE)
        after["partitions"].append({"node": "/dev/vda4", "start": first,
                                    "size": last - first + 1, "type": ROOT_TYPE, "uuid": "fake-root"})
        self.assertEqual(planner.call("--alongside", dict(request, table=after))["devices"], ["/dev/vda4"])
        for index in range(3):
            changed = copy.deepcopy(after)
            changed["partitions"][index]["size"] -= 1
            with self.subTest(index=index), self.assertRaises(planner.PlanningError):
                planner.call("--alongside", dict(request, table=changed))
        with self.assertRaises(planner.PlanningError):
            planner.call("--alongside", dict(request, windows_uuid="not-the-original"))

    def test_grub_preserves_microsoft_and_fallback_files(self):
        for windows in (None, "DEAD-BEEF"):
            result = planner.call("--boot", dict(uuid="DRYRUN", kernel="linux", encrypt=False, uefi=True,
                                 shared=True, keep_windows=True, fallback_exists=True, windows_efi_uuid=windows))
            self.assertEqual(result["efi"], [["grub-install", "--target=x86_64-efi",
                             "--efi-directory=/boot/efi", "--bootloader-id=FurrOS"]])
            self.assertIn("GRUB_DISABLE_OS_PROBER=true", result["defaults"])
            if windows:
                self.assertIn("--fs-uuid --set=root DEAD-BEEF", result["windows_menu"])
            else:
                self.assertIsNone(result["windows_menu"])
