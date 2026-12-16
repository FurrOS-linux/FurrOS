import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/furros_data"))
import migrate


class StockMenuTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.esp = Path(temp.name)
        self.entries = self.esp / "loader/entries"
        self.entries.mkdir(parents=True)

    def entry(self, name, kind, kernel, initrd, title="FurrOS"):
        (self.entries / name).write_text(
            f"title {title}\nlinux {kernel}\ninitrd {initrd}\nfurrboot-kind {kind}\n", encoding="utf-8"
        )

    def test_two_furros_labels_and_zen(self):
        self.entry("furros+3.conf", "main", "/@/boot/vmlinuz-linux", "/@/boot/initramfs-linux.img")
        for pkg in ("linux-furros", "linux-zen"):
            self.entry(f"kernel-{pkg}.conf", "kernel", f"/vmlinuz-{pkg}", f"/initramfs-{pkg}.img",
                       "FurrOS" if pkg == "linux-furros" else "Linux Zen")
        self.assertEqual(migrate.stock_entry(self.esp), "main")
        with patch.object(migrate, "GUIDED", True), patch.object(migrate, "legacy_esp", return_value=self.esp), \
                patch.object(migrate.os, "uname", return_value=SimpleNamespace(release="7.3.1-4-furros"), create=True), \
                patch.object(migrate, "run") as run:
            with self.assertRaisesRegex(migrate.MigrationError, "7.3.1-4-furros.*главном экране"):
                migrate.verify_stock_boot()
            run.assert_not_called()

    def test_spare_stock_is_not_main(self):
        self.entry("kernel-linux.conf", "kernel", "/furrboot/kernels/linux/vmlinuz",
                   "/furrboot/kernels/linux/initramfs.img", "Standard kernel")
        self.assertEqual(migrate.stock_entry(self.esp), "kernel")
        self.assertIn("kernel list", migrate.reboot_hint("kernel"))
        with self.assertRaises(migrate.MigrationError):
            migrate.stock_entry(self.esp, main_only=True)

    def test_no_normal_entry(self):
        for kind in ("safe", "snapshot"):
            self.entry(f"{kind}.conf", kind, "/vmlinuz-linux", "/initramfs-linux.img")
        self.entry("furros+0-3.conf", "main", "/vmlinuz-linux", "/initramfs-linux.img")
        self.entry("mixed.conf", "kernel", "/boot/vmlinuz-linux", "/initramfs-linux.img")
        self.entry("zen.conf", "kernel", "/vmlinuz-linux-zen", "/initramfs-linux-zen.img")
        with self.assertRaises(migrate.MigrationError):
            migrate.stock_entry(self.esp)

    def test_stock_ownership_still_required(self):
        with patch.object(migrate.Path, "is_file", return_value=True), \
                patch.object(migrate.Path, "read_text", return_value="linux\n"), \
                patch.object(migrate.os, "uname", return_value=SimpleNamespace(release="7.3.1-arch"), create=True), \
                patch.object(migrate, "run", return_value="linux-zen") as run:
            with self.assertRaisesRegex(migrate.MigrationError, "do not belong"):
                migrate.verify_stock_boot()
            run.return_value = "linux"
            migrate.verify_stock_boot()
