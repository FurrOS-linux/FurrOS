"""Exercise the guarded Windows installation with a fake disk and EFI tree."""
import copy
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import ModuleType
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
if os.name == "nt":
    with patch.dict(sys.modules, {"fcntl": ModuleType("fcntl")}):
        import backend
else:
    import backend

planner = backend.planner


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
        {"node": ESP, "start": 2048, "size": 1048576, "type": backend.ESP_GUID, "uuid": "fake-esp"},
        {"node": CAP["source"], "start": 1050624, "size": 2097152, "type": WINDOWS_TYPE,
         "uuid": CAP["partuuid"]},
    ],
}
GAP = (4194304, 4194304 + 30 * (1 << 30) // 512 - 1, 512)


@unittest.skipUnless(planner.BINARY.is_file(), "build the Rust installer planner first")
class ProtectedWindowsTests(unittest.TestCase):
    def test_worker_accepts_only_guarded_free_space_when_booted_from_windows(self):
        with (patch.object(backend, "DRY", False),
              patch.object(backend, "is_uefi", return_value=True),
              patch.object(backend, "windows_installation_source", return_value=CAP),
              patch.object(backend, "is_live_medium", return_value=False),
              patch.object(backend, "device_info", return_value={"type": "disk", "ro": False})):
            plan = dict(BASE_PLAN)
            backend.validate_plan(plan)
            self.assertEqual(plan["_keep_windows"], CAP)
            for changed in (
                {"mode": "whole"}, {"mode": "manual"}, {"disk": "/dev/vdb"}, {"esp": CAP["source"]},
                {"shrink": {"part": CAP["source"], "bytes": 25 << 30}}, {"_keep_windows": None},
            ):
                with self.subTest(changed=changed), self.assertRaises(backend.InstallError):
                    backend.validate_plan(dict(BASE_PLAN, **changed))

    def test_worker_without_boot_parameter_uses_ordinary_modes(self):
        with (patch.object(backend, "DRY", False),
              patch.object(backend, "is_uefi", return_value=True),
              patch.object(backend, "windows_installation_source", return_value=None),
              patch.object(backend, "is_live_medium", return_value=False),
              patch.object(backend, "device_info", return_value={"type": "disk", "ro": False, "size": 100 << 30})):
            whole = dict(BASE_PLAN, mode="whole")
            backend.validate_plan(whole)
            self.assertNotIn("_keep_windows", whole)
            shrink = dict(BASE_PLAN, shrink={"part": CAP["source"], "bytes": 28 << 30})
            backend.validate_plan(shrink)
            self.assertEqual(shrink["shrink"]["bytes"], 28 << 30)

    def test_preserves_windows_and_efi_geometry_before_creating_filesystems(self):
        for changed in (False, True):
            with self.subTest(changed=changed):
                after = copy.deepcopy(UEFI_TABLE)
                first, last, _ = GAP
                after["partitions"].append({"node": "/dev/vda4", "start": first,
                                            "size": last - first + 1, "type": ROOT_TYPE, "uuid": "fake-root"})
                if changed:
                    after["partitions"][1]["size"] -= 1
                plan = dict(BASE_PLAN, _keep_windows=CAP)
                with (patch.object(backend, "DRY", False), patch.object(backend, "is_uefi", return_value=True),
                      patch.object(backend, "largest_free", return_value=GAP),
                      patch.object(backend, "disk_layout", side_effect=[UEFI_TABLE, after]),
                      patch.object(backend, "windows_installation_source", return_value=CAP),
                      patch.object(backend, "verify_installation_devices"),
                      patch.object(backend, "require_unused_device"),
                      patch.object(backend, "check_shared_esp"),
                      patch.object(backend, "check_windows_shut_down") as shutdown,
                      patch.object(backend, "device_info", return_value={"type": "part", "pkname": "vda", "ro": False}),
                      patch.object(backend, "make_filesystems") as create,
                      patch.object(backend, "run") as run):
                    if changed:
                        with self.assertRaisesRegex(planner.PlanningError, "existing GPT partition changed"):
                            backend.partition(plan)
                        create.assert_not_called()
                    else:
                        backend.partition(plan)
                        create.assert_called_once_with(plan, None, "/dev/vda4", ESP)
                    shutdown.assert_called_once_with(CAP["disk"], skip=CAP["source"])
                    self.assertEqual([call.args[0][0] for call in run.call_args_list],
                                     ["sgdisk", "partprobe", "udevadm"])

    def test_changed_source_refuses_to_write_partition_table(self):
        with (patch.object(backend, "DRY", False), patch.object(backend, "is_uefi", return_value=True),
              patch.object(backend, "windows_installation_source", return_value=dict(CAP, size=1)),
              patch.object(backend, "verify_installation_devices"), patch.object(backend, "run") as run):
            with self.assertRaisesRegex(backend.InstallError, "Windows ISO partition changed"):
                backend.partition(dict(BASE_PLAN, _keep_windows=CAP))
            run.assert_not_called()

    def test_ntfs_mountability_check_skips_only_protected_source(self):
        with (patch.object(backend, "DRY", False),
              patch.object(backend, "run", return_value="/dev/vda3 ntfs\n/dev/vda6 ntfs\n"),
              patch.object(backend.shutil, "which", return_value="/usr/bin/ntfs-3g.probe"),
              patch.object(backend.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)) as probe):
            backend.check_windows_shut_down(CAP["disk"], skip=CAP["source"])
            probe.assert_called_once_with(["ntfs-3g.probe", "--readwrite", "/dev/vda6"], capture_output=True)

    def test_grub_preserves_microsoft_and_fallback_files(self):
        sentinel = b"fixture EFI data"
        for has_windows_loader in (False, True):
            with self.subTest(has_windows_loader=has_windows_loader), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                efi = root / "boot/efi/EFI"
                fallback = efi / "BOOT/BOOTX64.EFI"
                marker = efi / "Microsoft/Boot/marker"
                loader = efi / "Microsoft/Boot/bootmgfw.efi"
                samples = [fallback, marker] + ([loader] if has_windows_loader else [])
                for target in samples:
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(sentinel)
                plan = dict(BASE_PLAN, _keep_windows=CAP, _target="/dev/vda4")
                commands = []

                def run(cmd, **kwargs):
                    commands.append(cmd)
                    if cmd[0] == "findmnt":
                        return "252:1\n"
                    if cmd[0] == "blkid":
                        return ("DEAD-BEEF" if cmd[-1] == ESP else "8a83f920-dfb3-41c9-b8a0-c5cccf80f64b")

                with (patch.object(backend, "DRY", False), patch.object(backend, "MNT", root),
                      patch.object(backend, "is_uefi", return_value=True),
                      patch.object(backend, "verify_installation_devices"),
                      patch.object(backend, "windows_installation_source", return_value=CAP),
                      patch.object(backend, "device_info", return_value={"maj:min": "252:1"}),
                      patch.object(backend, "run", side_effect=run),
                      patch.object(backend, "furrboot") as furr):
                    backend.bootloader(plan)
                grub = [c for c in commands if c[0] == "grub-install"]
                self.assertEqual(grub, [["grub-install", "--target=x86_64-efi", "--efi-directory=/boot/efi",
                                         "--bootloader-id=FurrOS"]])
                furr.assert_not_called()
                self.assertTrue(all(path.read_bytes() == sentinel for path in samples))
                self.assertIn("GRUB_DISABLE_OS_PROBER=true", (root / "etc/default/grub").read_text())
                menu = root / "etc/grub.d/30_furros_windows"
                self.assertEqual(menu.is_file(), has_windows_loader)
                if has_windows_loader:
                    self.assertIn("--fs-uuid --set=root DEAD-BEEF", menu.read_text())


if __name__ == "__main__":
    unittest.main()
