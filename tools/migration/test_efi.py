import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "src/installer"))
import migrate


class FirmwareBootRecordsTests(unittest.TestCase):
    @patch.object(migrate.Path, "is_dir", return_value=False)
    @patch.object(migrate, "run")
    def test_missing_efi_interface_stops_before_reading_records(self, run, is_dir):
        with self.assertRaisesRegex(migrate.MigrationError, "does not expose UEFI firmware"):
            migrate.firmware_boot_records()
        run.assert_not_called()

    @patch.object(migrate.Path, "is_dir", return_value=True)
    @patch.object(migrate, "run", return_value="BootCurrent: 0001\n")
    def test_direct_firmware_query_is_preferred(self, run, is_dir):
        self.assertEqual(migrate.firmware_boot_records(), "BootCurrent: 0001\n")
        run.assert_called_once_with("efibootmgr", "-v")

    @patch.object(migrate.Path, "is_dir", side_effect=[True, False])
    @patch.object(migrate, "run", side_effect=migrate.MigrationError("no efivars"))
    def test_missing_efivarfs_has_its_own_error(self, run, is_dir):
        with self.assertRaisesRegex(migrate.MigrationError, "kernel did not expose efivarfs"):
            migrate.firmware_boot_records()
        run.assert_called_once_with("efibootmgr", "-v")

    @patch.object(migrate.Path, "is_dir", return_value=True)
    @patch.object(migrate.Path, "is_mount", return_value=False)
    @patch.object(migrate, "run", side_effect=[migrate.MigrationError("unmounted"), "BootCurrent: 0001\n"])
    def test_unmounted_efivarfs_is_read_in_a_private_namespace(self, run, is_mount, is_dir):
        self.assertEqual(migrate.firmware_boot_records(), "BootCurrent: 0001\n")
        recover = run.call_args.args
        self.assertEqual(recover[:6], ("unshare", "--mount", "--propagation", "private", "--", "/bin/sh"))
        self.assertIn("mount -t efivarfs -o ro,", recover[7])
        self.assertIn("exec efibootmgr -v", recover[7])
        self.assertEqual(recover[-1], "/sys/firmware/efi/efivars")

    @patch.object(migrate.Path, "is_dir", return_value=True)
    @patch.object(migrate.Path, "is_mount", return_value=True)
    @patch.object(migrate, "run", side_effect=migrate.MigrationError("unreadable"))
    def test_mounted_but_unreadable_efivarfs_is_not_remounted(self, run, is_mount, is_dir):
        with self.assertRaisesRegex(migrate.MigrationError, "could not read its variables"):
            migrate.firmware_boot_records()
        run.assert_called_once_with("efibootmgr", "-v")

    @patch.object(migrate, "firmware_boot_records", return_value="BootOrder: 0001\n")
    @patch.object(migrate, "run")
    def test_absent_boot_current_stops_before_esp_access(self, run, records):
        with self.assertRaisesRegex(migrate.MigrationError, "did not report BootCurrent"):
            migrate.legacy_esp()
        run.assert_not_called()

    @patch.object(migrate, "firmware_boot_records",
                  return_value="BootCurrent: 0001\nBoot0001* GRUB File(\\EFI\\Arch\\grubx64.efi)\n")
    @patch.object(migrate, "run")
    def test_other_bootloader_stops_before_esp_access(self, run, records):
        with self.assertRaisesRegex(migrate.MigrationError, "existing FurrBoot entry"):
            migrate.legacy_esp()
        run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
