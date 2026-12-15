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
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src/installer"))
if os.name == "nt":
    sys.modules.setdefault("fcntl", Mock())
import backend  # noqa: E402
import verify_repository_index  # noqa: E402


class BundledFurrBootTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        (self.repo / "furros.fingerprint").write_text("A" * 40, encoding="utf-8")
        (self.repo / "furros.gpg").write_bytes(b"fixture certificate")
        (self.root / "revoked-signers").write_text("", encoding="utf-8")
        self.base = ["furros-keyring", *backend.FURROS_PACKAGES]
        for name in self.base:
            self.archive(name)
        self.plan = {"desktop": "xfce", "_work": self.root}

    def archive(self, name, version="1.0-1", signature=True):
        arch = "x86_64" if name == "furrboot" else "any"
        archive = self.repo / f"{name}-{version}-{arch}.pkg.tar.zst"
        archive.write_bytes(b"fixture archive")
        if signature:
            archive.with_name(archive.name + ".sig").write_bytes(b"fixture signature")
        return archive

    def test_old_repo_lists_the_original_packages(self):
        self.assertEqual(backend.required_furros_packages(self.repo), self.base)
        with patch.object(backend, "SHARE", self.root), \
                patch.object(backend, "RepositoryVerifier") as verifier, \
                patch.object(backend, "signed_dependencies", return_value=[]) as dependencies:
            self.assertEqual(backend.check_additional_packages(self.plan, ["linux"], Mock()), ["linux"])
        self.assertEqual(verifier.return_value.verify.call_count, len(self.base) + 1)
        self.assertFalse(any(path.name.startswith("furrboot-")
                             for path in dependencies.call_args.args[0]))

    def test_preflight_checks_signature_before_reading_dependencies(self):
        archive = self.archive("furrboot", "0.2.0-10")
        order = []

        def verify(path, signature):
            order.append((path, signature))

        def dependencies(archives):
            self.assertIn(archive, archives)
            self.assertIn((archive, archive.with_name(archive.name + ".sig")), order)
            return ["diffutils"]

        with patch.object(backend, "SHARE", self.root), \
                patch.object(backend, "RepositoryVerifier") as verifier, \
                patch.object(backend, "signed_dependencies", side_effect=dependencies):
            verifier.return_value.verify.side_effect = verify
            targets = backend.check_additional_packages(self.plan, ["linux"], Mock())
        self.assertEqual(targets, ["linux", "diffutils"])
        self.assertEqual(order[0][0], self.repo / "furros.db")

    def test_invalid_furrboot_signature_stops_preflight(self):
        archive = self.archive("furrboot")

        def verify(path, signature):
            if path == archive:
                raise ValueError("invalid signature")

        with patch.object(backend, "SHARE", self.root), \
                patch.object(backend, "RepositoryVerifier") as verifier, \
                patch.object(backend, "signed_dependencies") as dependencies:
            verifier.return_value.verify.side_effect = verify
            with self.assertRaises(backend.InstallError):
                backend.check_additional_packages(self.plan, ["linux"], Mock())
        dependencies.assert_not_called()

    def test_incomplete_or_duplicate_furrboot_package_fails_before_install(self):
        for state in ("missing-signature", "missing-archive", "duplicates"):
            with self.subTest(state=state):
                old = self.archive("furrboot", signature=state != "missing-signature")
                if state == "missing-archive":
                    old.unlink()
                if state == "duplicates":
                    self.archive("furrboot", "0.2.0-10")
                with patch.object(backend, "SHARE", self.root), \
                        patch.object(backend, "RepositoryVerifier"), \
                        patch.object(backend, "signed_dependencies") as dependencies:
                    with self.assertRaises(backend.InstallError):
                        backend.check_additional_packages(self.plan, ["linux"], Mock())
                dependencies.assert_not_called()
                for path in self.repo.glob("furrboot-*"):
                    path.unlink()

    def test_offline_build_caches_furrboot_dependencies(self):
        with patch.object(backend, "packages_for", return_value=["linux"]), \
                patch.object(backend, "signed_dependencies", return_value=["diffutils"]) as dependencies:
            previous = backend.offline_package_targets(self.repo)
            self.assertNotIn("diffutils", previous)
            dependencies.assert_not_called()
            archive = self.archive("furrboot", "0.2.0-10")
            new = backend.offline_package_targets(self.repo)
        dependencies.assert_called_once_with([archive])
        self.assertIn("diffutils", new)
        self.assertIn("limine", new)
        self.assertNotIn("furrboot", new)
        self.assertNotIn("linux-headers", new)

    def test_furrboot_goes_through_the_signed_package_transaction(self):
        archive = self.archive("furrboot", "0.2.0-10")
        mnt = self.root / "target"
        (mnt / "var/tmp").mkdir(parents=True)
        (mnt / "etc").mkdir()
        (mnt / "etc/pacman.conf").write_text("[options]\n", encoding="utf-8")

        def planner(command, request):
            if command == "--repo-key":
                return request["fingerprint"]
            self.assertEqual(command, "--local-signatures")
            return "[options]\nLocalFileSigLevel = Required\n"

        def run(command, **kwargs):
            if command[:2] == ["pacman", "-U"]:
                location = mnt / command[-1].lstrip("/")
                self.assertEqual(location.name, archive.name)
                self.assertEqual(location.read_bytes(), archive.read_bytes())
                self.assertEqual(location.with_name(location.name + ".sig").read_bytes(),
                                 b"fixture signature")
                conf = mnt / command[command.index("--config") + 1].lstrip("/")
                self.assertIn("LocalFileSigLevel = Required", conf.read_text(encoding="utf-8"))
            return ""

        with patch.object(backend, "SHARE", self.root), patch.object(backend, "MNT", mnt), \
                patch.object(backend.planner, "call", side_effect=planner), \
                patch.object(backend, "run", side_effect=run) as commands, \
                patch.object(backend, "verify_installed") as verify_installed:
            backend.install_furros_repo(self.repo, None)
        self.assertTrue(any(call.args[0][:2] == ["pacman", "-U"] for call in commands.call_args_list))
        verify_installed.assert_called_once_with([*self.base, "furrboot"])

    def test_bios_uses_limine_only_when_the_target_has_furrboot(self):
        mnt = self.root / "target"
        loader = mnt / "usr/bin/furrboot-install"
        loader.parent.mkdir(parents=True)
        for installed in (False, True):
            with self.subTest(installed=installed):
                if installed:
                    loader.touch()
                plan = {"mode": "whole", "filesystem": "ext4", "_target": "/dev/vda2", "disk": "/dev/vda"}
                with patch.object(backend, "MNT", mnt), patch.object(backend, "is_uefi", return_value=False), \
                        patch.object(backend, "DRY", False), patch.object(backend, "write"), \
                        patch.object(backend, "snapshots_on", return_value=False), \
                        patch.object(backend, "step"), patch.object(backend, "progress"), \
                        patch.object(backend.planner, "call",
                                     return_value={"efi": [], "defaults": "", "cmdline": "", "directory": "/boot"}), \
                        patch.object(backend, "run", return_value="fixture") as run:
                    backend.bootloader(plan)
                self.assertEqual(plan["_grub"], not installed)
                invoked = [event.args[0] for event in run.call_args_list]
                self.assertEqual(
                    ["furrboot-install", "--bios", "/dev/vda", "--esp", "/boot"] in invoked,
                    installed,
                )
                self.assertEqual(["grub-install", "--target=i386-pc", "/dev/vda"] in invoked, not installed)

    def test_uefi_keeps_grub_for_unsupported_dual_boot_layouts(self):
        mnt = self.root / "target"
        loader = mnt / "usr/bin/furrboot-install"
        loader.parent.mkdir(parents=True)
        loader.touch()
        plans = [
            {"mode": "alongside", "filesystem": "btrfs", "encrypt": True},
            {"mode": "alongside", "filesystem": "ext4"},
            {"mode": "manual", "filesystem": "btrfs", "root_part": "/dev/vda3", "esp": "/dev/vdb1"},
        ]
        for plan in plans:
            with self.subTest(plan=plan), patch.object(backend, "MNT", mnt), \
                    patch.object(backend, "DRY", False), patch.object(backend, "out"), \
                    patch.object(backend, "run") as run, \
                    patch.object(backend, "device_info", side_effect=[{"pkname": "vda"}, {"pkname": "vdb"}]):
                backend.furrboot(plan)
                run.assert_not_called()


BASH = os.environ.get("FURRBOOT_TEST_BASH") or (shutil.which("bash") if os.name != "nt" else None)


@unittest.skipUnless(shutil.which("bsdtar"), "bsdtar is required")
class FurrBootRepositoryIndexTest(unittest.TestCase):
    def test_both_indexes_must_list_the_optional_package(self):
        names = ["furros-keyring", *backend.FURROS_PACKAGES, "furrboot"]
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
