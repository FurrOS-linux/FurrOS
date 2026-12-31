"""FurrBoot installation regression tests with disposable EFI directories."""

from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "bootloader/furros/furrboot-install"
BASH = os.environ.get("FURRBOOT_TEST_BASH") or (shutil.which("bash") if os.name != "nt" else None)
PLACEHOLDER_ID = (
    "id() { printf '0\\n'; }; "
    "furrboot-update() { :; }; "
    'source "$@"'
)


@unittest.skipUnless(BASH, "Bash is required")
class FurrBootInstallTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.esp = self.root / "shared ESP"
        self.primary = self.esp / "efi/FurrOS/furrboot.efi"
        self.fallback = self.esp / "efi/boot/BootX64.efi"
        self.windows = self.esp / "efi/Microsoft/Boot/bootmgfw.efi"
        self.file(self.windows, b"Windows")
        self.image = self.root / "furrboot.efi"
        self.file(self.image, b"new FurrBoot")

    @staticmethod
    def file(path, data):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def install(self):
        result = subprocess.run(
            [BASH, "-c", PLACEHOLDER_ID, "test",
             str(SCRIPT.resolve().as_posix()), "--esp", self.esp.resolve().as_posix(), "--no-nvram"],
            env={**os.environ, "FURRBOOT_EFI": self.image.resolve().as_posix(),
                 "FURRBOOT_DRIVERS": self.root.resolve().as_posix() + "/no-drivers"},
            text=True, capture_output=True, timeout=30,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(self.windows.read_bytes(), b"Windows")
        self.assertEqual(self.primary.read_bytes(), b"new FurrBoot")
        self.assertFalse(list(self.esp.rglob(".furrboot.*")))

    def test_efi_requires_x64_firmware_before_modifying_any_files(self):
        firmware = self.root / "firmware"
        firmware.mkdir()
        script = self.root / "install"
        script.write_text(SCRIPT.read_text(encoding="utf-8").replace(
            "/sys/firmware/efi", '"$TEST_FIRMWARE"'), encoding="utf-8", newline="\n")
        for width in ["32", "", "unexpected", None, "64"]:
            with self.subTest(width=width):
                platform = firmware / "fw_platform_size"
                if width is None:
                    platform.unlink()
                else:
                    platform.write_text(width + "\n", encoding="ascii", newline="\n")
                result = subprocess.run(
                    [BASH, "-c", PLACEHOLDER_ID, "test",
                     script.resolve().as_posix(), "--esp", self.esp.resolve().as_posix(), "--no-nvram"],
                    env={**os.environ, "TEST_FIRMWARE": firmware.resolve().as_posix(),
                         "FURRBOOT_EFI": self.image.resolve().as_posix(),
                         "FURRBOOT_DRIVERS": self.root.resolve().as_posix() + "/no-drivers"},
                    text=True, capture_output=True, timeout=30,
                )
                self.assertEqual(self.windows.read_bytes(), b"Windows")
                if width == "64":
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(self.primary.read_bytes(), b"new FurrBoot")
                else:
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("requires 64-bit UEFI", result.stderr)
                    self.assertFalse(self.primary.exists())
                    self.assertFalse((self.esp / "efi/BOOT").exists())

    def test_create_fallback_on_an_empty_path(self):
        self.install()
        files = [p for p in (self.esp / "efi").iterdir() if p.name.lower() == "boot"]
        self.assertEqual(len(files), 1)
        self.assertEqual((files[0] / "BOOTX64.EFI").read_bytes(), b"new FurrBoot")

    def test_refresh_verified_existing_fallback(self):
        self.file(self.primary, b"old FurrBoot")
        self.file(self.fallback, b"old FurrBoot")
        self.install()
        self.assertEqual(self.fallback.read_bytes(), b"new FurrBoot")

    def test_foreign_replacement_is_preserved_despite_old_marker(self):
        self.file(self.primary, b"old FurrBoot")
        self.file(self.primary.with_name(".fallback-is-ours"), b"")
        self.file(self.fallback, b"new third-party loader")
        self.install()
        self.assertEqual(self.fallback.read_bytes(), b"new third-party loader")

    def test_existing_firmware_entry_matches_the_esp_instead_of_the_label(self):
        config = SCRIPT.read_text(encoding="utf-8").split("\nentry_matches_esp() {", 1)[1]
        helper = "entry_matches_esp() {" + config.split("\n}\n", 1)[0] + '\n}\nentry_matches_esp "$@"'
        script = self.root / "match-entry.sh"
        script.write_text(helper + "\n", encoding="utf-8", newline="\n")
        expected = "01234567-89ab-cdef-0123-456789abcdef"
        other = "bb000000-0000-0000-0000-000000000000"
        loader = r"\EFI\FurrOS\FURRBOOT.EFI"

        def line(part, identifier, image=loader, active=True):
            tag = "*" if active else " "
            return f"Boot0001{tag} FurrBoot\tPci(0x1,0x0)/HD({part},{identifier},0x800,0x1000)/File({image})"

        raw_path = f"Boot0005* FurrBoot\tHD(3,GPT,{expected},0x800,0x100000)/{loader}"
        variants = [
            ("3", expected, raw_path, True),
            ("3", other, raw_path, False),
            ("3", expected, raw_path + ".bak", False),
            ("3", expected, raw_path.replace("Boot0005*", "Boot0005 "), False),
            ("3", expected, line(3, f"GPT,{other}"), False),
            ("3", expected, line(3, f"GPT,{expected}", image=r"\EFI\Other\furrboot.efi"), False),
            ("3", expected, line(3, f"GPT,{expected}", active=False), False),
            ("3", expected, line(2, f"GPT,{expected}"), False),
            ("3", expected, line(3, f"GPT,{expected.upper()}"), True),
            ("3", "01234567-03", line(3, "MBR,0x01234567"), True),
        ]
        for part, identifier, listing, matches in variants:
            with self.subTest(listing=listing):
                result = subprocess.run([BASH, script.as_posix(), part, identifier],
                                        input=listing+"\n", text=True, capture_output=True, timeout=10)
                self.assertEqual(result.returncode, int(not matches), result.stderr)


if __name__ == "__main__":
    unittest.main()
