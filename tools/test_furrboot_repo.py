"""Tests for preparing and installing the optional FurrBoot package."""

import base64
from contextlib import chdir
import hashlib
from io import BytesIO
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
import verify_repository_index  # noqa: E402


BASH = os.environ.get("FURRBOOT_TEST_BASH") or (shutil.which("bash") if os.name != "nt" else None)


@unittest.skipUnless(shutil.which("bsdtar"), "bsdtar is required")
class FurrBootRepositoryIndexTest(unittest.TestCase):
    def test_both_indexes_must_list_the_optional_package(self):
        names = ["furros-keyring", "furros-mirrorlist", "furros-branding", "furros-wallpapers",
                 "furros-staya", "furros-academy", "furros-drivers", "furrboot"]
        descriptors = {}
        with tempfile.TemporaryDirectory() as temporary, chdir(temporary):
            for name in names:
                package = f"{name}-1.0-1-x86_64.pkg.tar.zst"
                blob = name.encode()
                signature = b"fixture " + blob
                Path(package).write_bytes(blob)
                Path(package + ".sig").write_bytes(signature)
                descriptors[name] = (package, (
                    f"%FILENAME%\n{package}\n\n%NAME%\n{name}\n\n"
                    f"%SHA256SUM%\n{hashlib.sha256(blob).hexdigest()}\n\n"
                    f"%PGPSIG%\n{base64.b64encode(signature).decode()}\n\n"
                ).encode())

            def index(filename, packages):
                with tarfile.open(filename, "w") as archive:
                    for name in packages:
                        payload = descriptors[name][1]
                        member = tarfile.TarInfo(f"{name}-1.0-1/desc")
                        member.size = len(payload)
                        archive.addfile(member, BytesIO(payload))

            archives = [descriptors[name][0] for name in names]
            index("furros.db", names)
            index("furros.files", names)
            verify_repository_index.main(archives)
            index("furros.files", names[:-1])
            with self.assertRaisesRegex(ValueError, "index package set"):
                verify_repository_index.main(archives)


@unittest.skipUnless(BASH, "Bash is required")
class FurrBootPackagePreparationTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.efi = self.root / "furrboot.efi"
        data = bytearray(1024)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 60, 64)
        data[64:68] = b"PE\0\0"
        struct.pack_into("<HHIIIHH", data, 68, 0x8664, 1, 0, 0, 0, 0xF0, 0x22)
        struct.pack_into("<H", data, 88, 0x20B)
        struct.pack_into("<H", data, 156, 10)
        self.efi.write_bytes(data)
        script = (ROOT / "tools/build_repo.sh").read_text(encoding="utf-8")
        stage = "stage_furrboot() {" + script.split("\nstage_furrboot() {", 1)[1].split("\n}\n", 1)[0] + "\n}\n"
        self.script = self.root / "stage.sh"
        self.script.write_text(r"""#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
export OUT
absolute() {
    if command -v cygpath >/dev/null; then
        cygpath -ua -- "$1"
    else
        realpath -e -- "$1"
    fi
}
input=$(absolute "$1")
source=$(absolute "$2")
root=$(absolute "$3")
OUT=$root/out
mkdir -- "$OUT"
for tool in file bsdtar cmp tar; do command -v "$tool" >/dev/null || exit 77; done
build_package() {
    local d=$1
    test -f "$d/PKGBUILD"
    test -f "$d/96-furrboot-limine.hook"
    mkdir -p "$d/usr/lib/furrboot"
    cp "$d/furrboot.efi" "$d/usr/lib/furrboot/furrboot.efi"
    tar -cf "$d/furrboot-0.2.0-10-x86_64.pkg.tar.zst" -C "$d" usr/lib/furrboot/furrboot.efi
}
pacman() { test "$1" = -Qqp && printf 'furrboot\n'; }
""" + stage + 'stage_furrboot "$input" "$source" "$root/build"\n', encoding="utf-8", newline="\n")

    def stage(self):
        result = subprocess.run([BASH, self.script.as_posix(), self.efi.as_posix(),
                                 (ROOT / "bootloader/furros").as_posix(), self.root.as_posix()],
                                text=True, capture_output=True, timeout=30)
        if result.returncode == 77:
            self.skipTest("file, tar, bsdtar and cmp are required")
        return result

    def test_efi_reaches_new_unsigned_package(self):
        result = self.stage()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual([p.name for p in (self.root / "out").iterdir()],
                         ["furrboot-0.2.0-10-x86_64.pkg.tar.zst"])

    def test_rejects_non_efi_file(self):
        self.efi.write_bytes(b"not an EFI application")
        result = self.stage()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("x86-64 UEFI application", result.stderr)
        self.assertFalse(list((self.root / "out").iterdir()))

    def test_iso_staging_cannot_replace_the_signed_furrboot(self):
        output = self.root / "iso-build"
        signed = self.root / "signed"
        signed.mkdir()
        archive = signed / "furrboot-0.2.0-10-x86_64.pkg.tar.zst"
        archive.write_bytes(b"fixture signed release package")
        result = subprocess.run(
            [BASH, (ROOT / "tools/build.sh").as_posix(), ROOT.as_posix(), output.as_posix()],
            env={**os.environ, "FURROS_FURRBOOT_EFI": self.efi.as_posix(),
                 "FURROS_BUILD_VERSION": "1.0", "FURROS_ISO_EDITION": "lite",
                 "FURROS_SIGNED_REPO_DIR": signed.as_posix(), "FURROS_REPO_PUBLIC_KEY": "",
                 "FURROS_REPO_SIGNER": "A" * 40},
            capture_output=True, text=True, timeout=30,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Use FURROS_FURRBOOT_EFI when building a package repository", result.stderr)
        self.assertFalse(output.exists())
        self.assertEqual(archive.read_bytes(), b"fixture signed release package")


if __name__ == "__main__":
    unittest.main()
