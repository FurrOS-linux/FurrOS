"""Check the Python-to-Rust configuration handoff without mounting disks."""
import json
import os
from pathlib import Path
import sys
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


@unittest.skipUnless(planner.BINARY.is_file(), "build the Rust installer planner first")
class ConfigureHandoffTests(unittest.TestCase):
    def configured(self, **changes):
        plan = dict(mode="alongside", desktop="xfce", hostname="furros-test",
                    filesystem="btrfs", kernel="linux", locale="ja_JP.UTF-8",
                    layouts=["us", "jp"], timezone="Asia/Tokyo", swap="file", swap_size_mb=1024,
                    apps=["snapshots"], _mounted_target="/dev/mapper/cryptroot",
                    _boot_device="/dev/vda4", encrypt=True,
                    _gpu={"early_kms": ["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"],
                          "drop_kms": True, "modprobe": {"20-furros-amdgpu.conf": "fixture"}})
        plan.update(changes)
        with (patch.object(backend, "DRY", False), patch.object(backend, "run") as run,
              patch.object(backend, "windows_on_any_disk", return_value=False)):
            backend.configure(plan)
        items = []
        for call in run.call_args_list:
            self.assertEqual(call.args[0][0], str(planner.BINARY))
            opts = json.loads(call.kwargs["input"])
            self.assertFalse(opts["dry_run"])
            opts["dry_run"] = True
            items.append((call.args[0][1], opts))
        return items

    def test_worker_passes_fixed_configuration_requests(self):
        (boot_mode, system), (init_mode, initramfs) = self.configured()
        self.assertEqual((boot_mode, init_mode), ("--configure-system", "--build-initramfs"))
        self.assertEqual(system["system"]["timezone"], "Asia/Tokyo")
        self.assertEqual(system["system"]["engine"], "anthy")
        self.assertEqual(system["system"]["layouts"], ["us", "jp"])
        self.assertTrue(system["system"]["rtc_local"])
        self.assertTrue(system["system"]["shared"])
        result = planner.call(boot_mode, system)
        self.assertIn("etc/vconsole.conf", result["files"])
        self.assertEqual(result["swap"], "/swap/swapfile none swap defaults 0 0\n")

        self.assertEqual(initramfs["target"], "/dev/mapper/cryptroot")
        self.assertEqual(initramfs["boot"], "/dev/vda4")
        self.assertTrue(all(initramfs[key] for key in
                            ("encrypt", "drop_kms", "snapshots", "early_nvidia", "legacy_amdgpu")))
        self.assertIn("etc/initcpio/install/sd-volatile", planner.call(init_mode, initramfs))

    def test_usb_whole_disk_keeps_default_clock_and_zram(self):
        (mode, system), (_, initramfs) = self.configured(
            mode="whole", locale="unsupported", apps=[], swap="zram",
            encrypt=False, _boot_device=None, _gpu={})
        self.assertFalse(system["system"]["rtc_local"])
        self.assertFalse(system["system"]["shared"])
        self.assertIsNone(system["system"]["engine"])
        self.assertEqual(system["system"]["locale"], "en_US.UTF-8")
        self.assertIn("etc/systemd/zram-generator.conf", planner.call(mode, system)["files"])
        self.assertIsNone(initramfs["boot"])
        self.assertFalse(initramfs["snapshots"])

    def test_filesystem_execution_records_expected_boot_device(self):
        for mode, fs, encrypted, boot, esp, expected in (
            ("whole", "btrfs", False, "/dev/vda1", None, None),
            ("whole", "ext4", False, "/dev/vda1", None, "/dev/vda1"),
            ("alongside", "btrfs", False, None, "/dev/vda1", None),
            ("alongside", "btrfs", True, "/dev/vda4", "/dev/vda1", "/dev/vda4"),
            ("manual", "ext4", False, None, "/dev/vda1", None),
        ):
            with self.subTest(mode=mode, filesystem=fs, encrypted=encrypted):
                plan = dict(mode=mode, filesystem=fs, encrypt=encrypted, encrypt_password="fixture")
                with (patch.object(backend, "DRY", False), patch.object(backend, "run"),
                      patch.object(backend, "require_unused_device")):
                    backend.make_filesystems(plan, boot, "/dev/vda6", esp)
                self.assertEqual(plan["_boot_device"], expected)


if __name__ == "__main__":
    unittest.main()
