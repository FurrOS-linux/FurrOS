import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/furros_data"))
import migrate

STOCK = "7.3.8-arch1-1"
ORPHAN = "7.3.5-arch1-1"
FILES = f"/usr/lib/modules/{STOCK}/pkgbase\n/usr/lib/modules/{STOCK}/vmlinuz\n"


class StockMenuTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.esp = Path(temp.name)
        self.entries = self.esp / "loader/entries"
        self.entries.mkdir(parents=True)
        self.modules = self.esp / "modules"
        self.enterContext(patch.object(migrate, "MODULES", self.modules))
        self.enterContext(patch.object(migrate, "BOOT_FILES", self.esp))
        self.enterContext(patch.object(migrate, "GUIDED", False))
        for release in (ORPHAN, STOCK):
            folder = self.modules / release
            folder.mkdir(parents=True)
            (folder / "pkgbase").write_text("linux\n", encoding="utf-8")
            (folder / "vmlinuz").write_bytes(release.encode())
        (self.esp / "vmlinuz-linux").write_bytes(STOCK.encode())
        (self.esp / "initramfs-linux.img").write_bytes(b"initrd")

    def entry(self, name, kind, kernel, initrd, title="FurrOS"):
        (self.entries / name).write_text(
            f"title {title}\nlinux {kernel}\ninitrd {initrd}\nfurrboot-kind {kind}\n", encoding="utf-8"
        )

    def test_bios_grub_can_prepare_a_stock_kernel_with_cachyos_installed(self):
        config = self.esp / "grub/grub.cfg"
        module = config.parent / "i386-pc/normal.mod"
        module.parent.mkdir(parents=True)
        module.touch()
        config.write_text("# original menu\n", encoding="utf-8")
        installed = {"grub": "2.14-1", "linux-cachyos": "7.3.8-1"}
        self.assertEqual(migrate.migration_profile(installed, [], False), "legacy")
        generated = "menuentry 'Arch Linux' {\n linux /boot/vmlinuz-linux root=UUID=test\n"
        generated += " initrd /boot/amd-ucode.img /boot/initramfs-linux.img\n}\n"

        def commands(*args, **kwargs):
            if args[0] == "grub-mkconfig":
                Path(args[2]).write_text(menu, encoding="utf-8")
            elif args[:2] == ("pacman", "-Qql"):
                return FILES

        with patch.object(migrate, "EFI", self.esp / "no-efi"), \
                patch.object(migrate.shutil, "which", return_value="/usr/bin/grub-mkconfig"), \
                patch.object(migrate, "run", side_effect=commands), \
                patch.object(migrate, "sync_directory"):
            self.assertEqual(migrate.legacy_boot_partition(installed), (None, "grub"))
            menu = generated.replace("vmlinuz-linux", "vmlinuz-linux-cachyos")
            with self.assertRaisesRegex(migrate.MigrationError, "no entry"):
                migrate.update_bios_grub()
            self.assertEqual(config.read_text(encoding="utf-8"), "# original menu\n")
            menu = generated
            self.assertEqual(migrate.update_bios_grub(), "grub")
            self.assertEqual(config.read_text(encoding="utf-8"), generated)

    def test_bios_limine_checks_the_menu_used_for_the_next_boot(self):
        menu = self.esp / "limine/limine.conf"
        menu.parent.mkdir()
        (menu.parent / "limine-bios.sys").touch()
        menu.write_text("/FurrOS\n    path: boot():/vmlinuz-linux-cachyos\n", encoding="utf-8")
        self.entry("kernel-linux.conf", "kernel", "/vmlinuz-linux", "/initramfs-linux.img")
        mount = {"target": str(self.esp), "fstype": "vfat", "options": "rw"}
        with patch.object(migrate, "EFI", self.esp / "no-efi"), \
                patch.object(migrate.shutil, "which", return_value="/usr/bin/furrboot-update"), \
                patch.object(migrate, "mounted_filesystem", return_value=mount), \
                patch.object(migrate, "run", return_value=FILES), \
                patch.object(migrate, "legacy_esp") as efi:
            self.assertEqual(migrate.legacy_boot_partition({"limine": "12-1"}), (self.esp, "limine"))
            with self.assertRaisesRegex(migrate.MigrationError, "Generated Limine"):
                migrate.update_furrboot(self.esp, bios_kind="limine")
            with menu.open("a", encoding="utf-8") as file:
                file.write("/Other kernels\n//Standard kernel (linux)\n"
                           "    path: boot():/vmlinuz-linux\n    module_path: boot():/initramfs-linux.img\n")
            self.assertEqual(migrate.update_furrboot(self.esp, bios_kind="limine"), "limine")
            with patch.object(migrate.os, "uname", return_value=SimpleNamespace(release=ORPHAN), create=True):
                with self.assertRaisesRegex(migrate.MigrationError, "from Limine"):
                    migrate.verify_stock_boot("limine")
            efi.assert_not_called()

    def test_two_furros_labels_and_zen(self):
        self.entry("furros+3.conf", "main", "/@/boot/vmlinuz-linux", "/@/boot/initramfs-linux.img")
        titles = {"linux-furros": "FurrOS", "linux-cachyos": "Linux CachyOS", "linux-zen": "Linux Zen"}
        for pkg, title in titles.items():
            self.entry(f"kernel-{pkg}.conf", "kernel", f"/vmlinuz-{pkg}", f"/initramfs-{pkg}.img", title)
        self.assertEqual(migrate.stock_entry(self.esp), "main")
        with patch.object(migrate, "GUIDED", True), patch.object(migrate, "legacy_esp", return_value=self.esp), \
                patch.object(migrate.os, "uname", return_value=SimpleNamespace(release="7.3.1-4-furros"), create=True), \
                patch.object(migrate, "run", return_value=FILES) as run:
            with self.assertRaisesRegex(migrate.MigrationError, "7.3.1-4-furros.*главном экране"):
                migrate.verify_stock_boot()
            run.assert_called_once_with("pacman", "-Qql", "linux")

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

    def test_old_unowned_pkgbase_is_not_the_running_stock_kernel(self):
        self.entry("stock.conf", "main", "/vmlinuz-linux", "/initramfs-linux.img")
        with patch.object(migrate.os, "uname", return_value=SimpleNamespace(release=ORPHAN), create=True) as uname, \
                patch.object(migrate, "legacy_esp", return_value=self.esp), \
                patch.object(migrate, "run", return_value=FILES):
            with self.assertRaisesRegex(migrate.MigrationError, f"{ORPHAN}.*{STOCK}.*Reboot"):
                migrate.verify_stock_boot()
            uname.return_value = SimpleNamespace(release=STOCK)
            migrate.verify_stock_boot()

    def test_nvidia_checks_only_the_package_kernel_and_leaves_orphan_untouched(self):
        with patch.object(migrate, "run", side_effect=[FILES, STOCK + " SMP"]) as run:
            self.assertFalse(migrate.verify_nvidia_kernel({"nvidia-open"}, rebuild=True))
            self.assertEqual(run.call_args_list, [
                call("pacman", "-Qql", "linux"), call("modinfo", "-k", STOCK, "-F", "vermagic", "nvidia"),
            ])
        self.assertEqual((self.modules / ORPHAN / "pkgbase").read_bytes().strip(), b"linux")

    def test_kernel_release_comes_from_the_installed_file_list_for_old_and_new_versions(self):
        for release in ("5.15.167-1", "6.12.1-arch1-1", "7.3.9-arch1-1", "7.3.10-arch1-12",
                        "7.4.0-rc3-arch1-2", "8.10.0+build.2"):
            folder = self.modules / release
            folder.mkdir()
            (folder / "pkgbase").write_bytes(b"linux\n")
            (folder / "vmlinuz").write_bytes(release.encode())
            with self.subTest(release=release), patch.object(migrate, "run", return_value=FILES.replace(STOCK, release)):
                self.assertEqual(migrate.stock_kernel(), release)

    def test_resume_reuses_only_complete_headers_and_compatible_dkms_module(self):
        version = "7.3.8.arch1-1"
        installed = {"linux": version, "linux-headers": version, "nvidia-open-dkms": "620.85.02-1",
                     "nvidia-utils": "620.85.02-1", "lib32-nvidia-utils": "620.85.02-2"}
        headers = self.modules / STOCK / "build"
        headers.mkdir()
        (headers / "Makefile").write_text("all:", encoding="ascii")
        with patch.object(migrate, "run", side_effect=["", FILES, STOCK + " SMP", "620.85.02"]) as run:
            self.assertEqual(migrate.dkms_header_targets(installed, resume=True), [])
            self.assertEqual(run.call_args_list[0], call("pacman", "-Qk", "linux-headers"))
            self.assertEqual(run.call_args_list[-1], call("modinfo", "-k", STOCK, "-F", "version", "nvidia"))
        with patch.object(migrate, "run") as run:
            self.assertEqual(migrate.dkms_header_targets(installed, resume=False), ["linux-headers"])
            old = installed | {"linux-headers": "7.3.5.arch1-1"}
            self.assertEqual(migrate.dkms_header_targets(old, resume=True), ["linux-headers"])
            self.assertEqual(migrate.dkms_header_targets({"nvidia-utils": "620.85.02-1"}, resume=True), [])
            run.assert_not_called()
        for replies in ([migrate.MigrationError("missing header")], ["", FILES, ORPHAN + " SMP"],
                        ["", FILES, STOCK + " SMP", "570.0"]):
            with patch.object(migrate, "run", side_effect=replies):
                self.assertEqual(migrate.dkms_header_targets(installed, resume=True), ["linux-headers"])

    def test_new_kernel_needs_matching_headers_even_if_previous_module_was_good(self):
        old, new = "7.3.8.arch1-1", "7.3.10.arch1-1"
        installed = {"linux": old, "linux-headers": old, "nvidia-580xx-dkms": "580.196.11-1"}
        kernel = {"linux": ("core", new)}
        headers = {"linux-headers": ("core", new)}
        with patch.object(migrate, "run", return_value="1"):
            migrate.verify_dkms_plan(installed, kernel | headers)
            migrate.verify_dkms_plan(installed, {"furros-branding": ("furros", "1.0-1")})
            with self.assertRaisesRegex(migrate.MigrationError, "missing from the plan"):
                migrate.verify_dkms_plan(installed, {}, require_headers=True)
            migrate.verify_dkms_plan({"linux": old}, kernel)
            for plan in (kernel, headers, kernel | {"linux-headers": ("core", old)}):
                with self.assertRaisesRegex(migrate.MigrationError, "matching linux"):
                    migrate.verify_dkms_plan(installed, plan)
        with patch.object(migrate, "run", return_value="0") as compare:
            migrate.verify_dkms_plan(installed, kernel | {"linux-headers": ("core", "0:" + new)})
            compare.assert_called_once_with("vercmp", new, "0:" + new)

    def test_nvidia_library_or_tool_does_not_require_a_kernel_driver(self):
        tools = {"nvidia-utils", "lib32-nvidia-580xx-utils", "nvidia-settings", "nvidia-container-toolkit",
                 "nvidia-prime", "nvidia-modprobe", "nvidia-xrun", "nvidia-cg-toolkit"}
        with patch.object(migrate, "run") as run:
            self.assertFalse(migrate.verify_nvidia_kernel(tools, rebuild=True))
            run.assert_not_called()
        for package in ("nvidia", "nvidia-open", "nvidia-lts", "nvidia-open-lts", "nvidia-580xx",
                        "nvidia-580xx-dkms", "nvidia-dkms", "nvidia-open-dkms"):
            self.assertEqual(migrate.nvidia_kernel_packages(tools | {package}), {package})

    def test_nvidia_checks_upstream_driver_without_pacman_epoch_or_revision(self):
        installed = {"nvidia-open": "620.85.02-10", "lib32-nvidia-utils": "620.85.02-2",
                     "nvidia-utils": "2:620.85.02-3"}
        with patch.object(migrate, "run", side_effect=[FILES, STOCK + " SMP", "620.85.02\n"]):
            self.assertFalse(migrate.verify_nvidia_kernel(installed))
        with patch.object(migrate, "run", side_effect=[FILES, STOCK + " SMP", "620.80.01\n"]):
            with self.assertRaisesRegex(migrate.MigrationError, "no matching module"):
                migrate.verify_nvidia_kernel(installed)
        installed["lib32-nvidia-utils"] = "619.0.0-2"
        with patch.object(migrate, "run", side_effect=[FILES, STOCK + " SMP", "620.85.02\n"]):
            with self.assertRaisesRegex(migrate.MigrationError, "no matching module"):
                migrate.verify_nvidia_kernel(installed)

    def test_dkms_rebuilds_for_the_installed_kernel_only_and_rechecks_vermagic(self):
        (self.modules / STOCK / "build").mkdir()
        (self.modules / STOCK / "build/Makefile").touch()
        for version in (STOCK, ORPHAN):
            with self.subTest(version=version), patch.object(migrate, "run", side_effect=[
                    FILES, ORPHAN + " SMP", "", version + " SMP"]) as run:
                if version == STOCK:
                    self.assertTrue(migrate.verify_nvidia_kernel({"nvidia-580xx-dkms"}, rebuild=True))
                else:
                    with self.assertRaisesRegex(migrate.MigrationError, "DKMS did not produce"):
                        migrate.verify_nvidia_kernel({"nvidia-open-dkms"}, rebuild=True)
                self.assertEqual(run.call_args_list[2], call("dkms", "autoinstall", "-k", STOCK, capture=False))

    def test_missing_or_ambiguous_package_ownership_cannot_be_substituted_by_a_local_file(self):
        for listing in ("", FILES + FILES.replace(STOCK, ORPHAN), FILES.splitlines()[0],
                        FILES.replace(STOCK, "../linux"), FILES.replace("vmlinuz", "vmlinuz.bak")):
            with self.subTest(listing=listing), patch.object(migrate, "run", return_value=listing):
                with self.assertRaisesRegex(migrate.MigrationError, "pacman -Qk linux"):
                    migrate.stock_kernel()
        with patch.object(migrate, "run", side_effect=migrate.MigrationError("db unavailable")):
            with self.assertRaisesRegex(migrate.MigrationError, "Do not reboot"):
                migrate.stock_kernel()

    def test_wrong_pkgbase_missing_or_truncated_image_stop_before_dkms(self):
        folder = self.modules / STOCK
        with patch.object(migrate, "run", return_value=FILES):
            (folder / "pkgbase").write_bytes(b"linux-zen")
            with self.assertRaises(migrate.MigrationError):
                migrate.verify_nvidia_kernel({"nvidia-open-dkms"}, rebuild=True)
            (folder / "pkgbase").write_bytes(b"linux")
            (folder / "vmlinuz").write_bytes(b"")
            with self.assertRaises(migrate.MigrationError):
                migrate.stock_kernel()
            (folder / "vmlinuz").unlink()
            with self.assertRaises(migrate.MigrationError):
                migrate.stock_kernel()

    def test_reboot_not_suggested_for_a_stale_kernel_copy_on_the_esp(self):
        self.entry("kernel.conf", "kernel", "/furrboot/kernels/linux/vmlinuz",
                   "/furrboot/kernels/linux/initramfs.img")
        folder = self.esp / "furrboot/kernels/linux"
        folder.mkdir(parents=True)
        (folder / "vmlinuz").write_bytes(ORPHAN.encode())
        (folder / "initramfs.img").write_bytes(b"initrd")
        with self.assertRaisesRegex(migrate.MigrationError, "no matching normal stock"):
            migrate.stock_entry(self.esp, installed_kernel=STOCK)
        (folder / "vmlinuz").write_bytes(STOCK.encode())
        os.utime(folder / "vmlinuz", (1, 1))
        self.assertEqual(migrate.stock_entry(self.esp, installed_kernel=STOCK), "kernel")
        (folder / "initramfs.img").unlink()
        with self.assertRaises(migrate.MigrationError):
            migrate.stock_entry(self.esp, installed_kernel=STOCK)
