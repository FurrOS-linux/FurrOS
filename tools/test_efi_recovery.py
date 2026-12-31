"""GRUB fallback entries and installed EFI checks on disposable files."""
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SAFETY = ROOT / "src/update-center/update_safety.sh"
ENTRY = ROOT / "profile/airootfs/etc/grub.d/11_furros_safe_graphics"


class GrubTests(unittest.TestCase):
    def test_ia32_compatibility_is_optional(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            linux = root / "etc/grub.d/10_linux"
            config = root / "etc/furros/settings.conf"
            for p in (linux, config):
                p.parent.mkdir(parents=True, exist_ok=True)
            linux.write_text("""#!/bin/sh
echo "menuentry 'Linux' --id 'gnulinux-linux-fixture' {"
echo "  linux /@/boot/vmlinuz-linux rootflags=subvol=@ $GRUB_CMDLINE_LINUX_DEFAULT"
echo "  initrd /@/boot/initramfs-linux.img"
echo "}"
echo "menuentry 'Other' {"
echo "}"
""")
            linux.chmod(0o755)
            script = ENTRY.read_text().replace("/etc/", tmp + "/etc/").replace("/boot/", tmp + "/boot/")
            for prefix in ("", "boot", "boot/efi"):
                file = root / prefix / "EFI/FurrOS/grubia32.efi"
                if prefix:
                    file.parent.mkdir(parents=True)
                    file.write_bytes(b"fixture")
                for lang in ("ru", "en", "es", "de", "pl"):
                    with self.subTest(prefix=prefix, lang=lang):
                        config.write_text(f"UI_LANG={lang}\n")
                        menu = subprocess.check_output(
                            ["sh", "-ec", "export GRUB_CMDLINE_LINUX_DEFAULT='quiet zswap.enabled=0'\n" + script],
                            text=True,
                        )
                        self.assertEqual(menu.count("menuentry "), 2 if prefix else 1)
                        self.assertEqual(menu.count("furros-safe-"), 1)
                        self.assertEqual(menu.count("furros-ia32-"), int(bool(prefix)))
                        self.assertIn("loglevel=3 nomodeset", menu)
                        self.assertNotIn("Other", menu)
                        if prefix:
                            self.assertIn("quiet zswap.enabled=0 efi=noruntime", menu)
                        else:
                            self.assertNotIn("efi=noruntime", menu)
                if prefix:
                    file.unlink()

    def test_require_kernel_pair_inside_one_entry(self):
        for kernel in ("linux", "linux-zen", "linux-cachyos", "linux-lts"):
            valid = f"""menuentry 'Test' {{
    linux /@/boot/vmlinuz-{kernel} root=UUID=a quiet
    initrd /@/boot/amd-ucode.img /@/boot/initramfs-{kernel}.img
}}
"""
            for ok, text in (
                (True, valid),
                (True, valid.replace("/@/boot/", "/").replace("linux /", "linuxefi /")),
                (False, valid.replace("initrd ", "# initrd ")),
                (False, valid.replace(".img\n", ".img.old\n")),
                (False, valid.replace(" initrd ", " }\nmenuentry 'Other' {\n initrd ")),
                (False, valid.replace("vmlinuz-" + kernel, "vmlinuz-" + kernel + "-other")),
            ):
                with self.subTest(kernel=kernel, text=text):
                    p = subprocess.run(
                        ["bash", "-ec", f'source "$1"\nupdate_grub_entry {kernel}', "--", SAFETY],
                        text=True, input=text,
                    )
                    self.assertEqual(p.returncode, 0 if ok else 1)

    def test_grub_verification_is_scoped_to_native_uefi(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            platform = root / "sys/firmware/efi/fw_platform_size"
            defaults = root / "etc/default/grub"
            defaults.parent.mkdir(parents=True)
            defaults.write_text('GRUB_DISTRIBUTOR="FurrOS"\n')
            source = SAFETY.read_text().replace("/sys/firmware/", tmp + "/sys/firmware/")
            source = source.replace("/etc/default/grub", str(defaults))
            mock = r"""
findmnt() { [[ $5 == /boot/efi ]] && echo vfat; }
update_root() {
    case "$1" in
        grub-file) [[ $2 == "$kind_wanted" && $3 == "/boot/efi/EFI/FurrOS/$name" ]] ;;
        grub-script-check) [[ $2 == /boot/grub/grub.cfg ]] ;;
        cat) printf 'menuentry test {\n linux /vmlinuz-linux\n initrd /initramfs-linux.img\n}\n' ;;
        *) exit 20 ;;
    esac
}
update_arch_grub $'6.1\tlinux\tversion'
"""

            def check(ok, kind, name):
                script = source + f"\nkind_wanted={kind}\nname={name}\n" + mock
                result = subprocess.run(["bash", "-euc", script], capture_output=True, text=True)
                self.assertEqual(result.returncode, 0 if ok else 1, result.stderr)
            check(True, "bios", "skip")
            platform.parent.mkdir(parents=True)
            for width, wanted, name in (
                ("32", "--is-i386-efi", "grubia32.efi"),
                ("64", "--is-x86_64-efi", "grubx64.efi"),
            ):
                platform.write_text(width + "\n")
                check(True, wanted, name)
                check(False, "wrong", name)
            platform.write_text("invalid\n")
            check(False, "unknown", "unknown")
            defaults.write_text('GRUB_DISTRIBUTOR="Custom"\n')
            check(True, "custom", "skip")
