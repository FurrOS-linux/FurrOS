import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/furros_data"))
import migrate


class FirmwareBootRecordsTests(unittest.TestCase):
    part = "58022bbf-f2fe-40ec-83fe-56cf23c35cc9"
    hd = f"HD(1,GPT,{part},0x800,0x200000)/"
    fallback = "BootCurrent: 000D\nBootOrder: 000D,0002\nBoot000D* UEFI OS\t" + hd + r"\EFI\BOOT\BOOTX64.EFI0000424f"
    entry = "\nBoot0002* FurrBoot\t" + hd + r"\EFI\FURROS\FURRBOOT.EFI"

    def test_fallback_requires_confirmed_direct_boot(self):
        records = self.fallback + self.entry
        with (patch.object(migrate, "firmware_boot_records", return_value=records),
              patch.object(migrate, "run", side_effect=["/boot", f"vfat {self.part} rw"]),
              patch.object(migrate.Path, "is_file", return_value=True),
              patch.object(migrate.Path, "is_dir", return_value=True),
              patch.object(migrate.Path, "is_symlink", return_value=False),
              patch.object(migrate.shutil, "which", return_value="/usr/bin/furrboot-update"),
              patch.object(migrate, "verify_boot_scope") as scope,
              self.assertRaises(migrate.BootSelection) as ex):
            migrate.legacy_esp()
        scope.assert_called_once_with(Path("/boot"))
        self.assertEqual(ex.exception.number, "0002")

    def test_ambiguous_disabled_and_wrong_disk(self):
        for entry in ("", self.entry.replace("*", ""), self.entry.replace(self.part, "0"*36),
                      self.entry + self.entry.replace("0002", "0003"), self.entry + ".bak"):
            self.assertIsNone(migrate.direct_furrboot(self.fallback + entry, self.part))

    def test_return_to_direct_entry_for_stock_kernel(self):
        records = self.fallback.replace("Current: 000D", "Current: 0002") + self.entry
        with (patch.object(migrate, "firmware_boot_records", return_value=records) as firmware,
              patch.object(migrate, "run", return_value=self.part),
              patch.object(migrate, "offer_boot_once") as offer):
            migrate.next_kernel_boot(Path("/boot"))
            self.assertEqual(offer.call_args.args[0].number, "0002")
            firmware.return_value = records.replace("000D,0002", "0002,000D")
            migrate.next_kernel_boot(Path("/boot"))
            self.assertEqual(offer.call_count, 1)

    @patch.object(migrate.sys.stdin, "isatty", return_value=True)
    @patch.object(migrate, "run")
    def test_bootnext_is_opt_in(self, run, tty):
        records = self.fallback + self.entry
        selection = migrate.BootSelection("0002", records)
        with patch("builtins.input", return_value="") as prompt:
            migrate.offer_boot_once(selection, False)
            migrate.offer_boot_once(migrate.BootSelection("0002", "BootNext: 0001\n" + records), True)
            prompt.assert_not_called()
            migrate.offer_boot_once(selection, True)
        run.assert_not_called()
        with (patch("builtins.input", return_value="да"),
              patch.object(migrate, "firmware_boot_records", side_effect=[
                  records + "\nBootNext: 0001", records, "BootNext: 0002\n" + records])):
            with self.assertRaises(migrate.MigrationError):
                migrate.offer_boot_once(selection, True)
            run.assert_not_called()
            migrate.offer_boot_once(selection, True)
            run.assert_called_once_with("efibootmgr", "-n", "0002")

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
        self.assertEqual(Path(recover[-1]).as_posix(), "/sys/firmware/efi/efivars")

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

    def test_device_path_in_file_wrapper_and_raw_qemu_format(self):
        part = "58022bbf-f2fe-40ec-83fe-56cf23c35cc9"
        head = f"BootCurrent: 0001\nBoot0001* FurrBoot HD(1,GPT,{part},0x800,0x200000)/"
        for path in (r"\EFI\FurrOS\furrboot.efi", r"File(\EFI\FurrOS\furrboot.efi)"):
            with self.subTest(path=path), \
                    patch.object(migrate, "firmware_boot_records", return_value=head + path + "\n"), \
                    patch.object(migrate, "run", side_effect=["/boot\n", f"vfat {part} rw,relatime\n"]), \
                    patch.object(migrate.Path, "is_file", return_value=True), \
                    patch.object(migrate.Path, "is_dir", return_value=True), \
                    patch.object(migrate.Path, "is_symlink", return_value=False), \
                    patch.object(migrate.shutil, "which", return_value="/usr/local/bin/furrboot-update"):
                self.assertEqual(migrate.legacy_esp(), Path("/boot"))

    def test_furrboot_must_match_mounted_esp_and_cannot_be_only_in_the_title(self):
        part = "58022bbf-f2fe-40ec-83fe-56cf23c35cc9"
        head = f"BootCurrent: 0001\nBoot0001* FurrBoot HD(1,GPT,{part},0x800,0x200000)/"
        with patch.object(migrate, "firmware_boot_records", return_value=head + r"\EFI\FurrOS\furrboot.efi" + "\n"), \
                patch.object(migrate, "run", side_effect=["/boot\n", "vfat wrong-partuuid rw\n"]):
            with self.assertRaisesRegex(migrate.MigrationError, "must match BootCurrent"):
                migrate.legacy_esp()
        wrong = head.replace("FurrBoot ", r"File(\EFI\FurrOS\furrboot.efi) ") + r"\EFI\other.efi"
        with patch.object(migrate, "firmware_boot_records", return_value=wrong + "\n"), \
                patch.object(migrate, "run") as run:
            with self.assertRaisesRegex(migrate.MigrationError, "existing FurrBoot"):
                migrate.legacy_esp()
            run.assert_not_called()

    def test_secure_boot_enabled_with_the_real_variable_layout_blocks_migration(self):
        with tempfile.TemporaryDirectory() as directory:
            efi = Path(directory)
            variables = efi / "efivars"
            variables.mkdir()
            secure_boot = variables / migrate.SECURE_BOOT_VARIABLE
            with patch.object(migrate, "EFI", efi):
                migrate.check_secure_boot()
                secure_boot.write_bytes(b"\x07\x00\x00\x00\x00")
                migrate.check_secure_boot()
                secure_boot.write_bytes(b"\x07\x00\x00\x00\x01")
                with self.assertRaisesRegex(migrate.MigrationError, "does not support a Secure Boot"):
                    migrate.check_secure_boot()


if __name__ == "__main__":
    unittest.main()
