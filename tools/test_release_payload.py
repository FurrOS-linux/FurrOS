"""Regression tests for the release payload gate."""

from io import BytesIO
import hashlib
import os
import random
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch
from urllib.error import HTTPError, URLError

import verify_release_payload as gate

CURRENT = "1.0-beta.4.3.2.1"
LEGACY = "1.0-beta.4.3.2"
BASH = os.environ.get("FURRBOOT_TEST_BASH") or (shutil.which("bash") if os.name != "nt" else None)


class ReleasePayloadTest(unittest.TestCase):
    def test_candidate_repo_does_not_publish_to_stable_sources(self):
        version = "1.0-beta.4.7-rc2"
        urls = [f"https://{host}/repo/{version}/x86_64" for host in sorted(gate.PROJECT_HOSTS)]
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "mirrorlist"

            def write(values):
                path.write_text("".join(f"Server = {url}\n" for url in values))

            write(urls)
            self.assertEqual(gate.package_mirrors(path, version), urls)
            for mirrors in [urls[1:], [url.replace(version + "/", "") for url in urls],
                            [url.replace("-rc2", "") for url in urls],
                            [*urls, f"https://github.com/FurrOS-linux/FurrOS/releases/download/v{version}"]]:
                write(mirrors)
                with self.assertRaisesRegex(ValueError, "versioned project mirrors"):
                    gate.package_mirrors(path, version)

    def test_inline_server_cannot_hide_behind_unused_mirrorlist(self):
        mirrors = "".join(f"Server = https://{n}.example/$repo/os/$arch\n" for n in range(3))
        conf = "[core]\nInclude = /etc/pacman.d/mirrorlist\n[extra]\n" + mirrors
        self.assertEqual(gate.arch_mirror_counts(conf, mirrors), {"core": 3, "extra": 3})
        with self.assertRaisesRegex(ValueError, "core"):
            gate.arch_mirror_counts(conf.replace("Include = /etc/pacman.d/mirrorlist", mirrors.splitlines()[0]), mirrors)

    def test_archiso_explicitly_sets_modes_for_live_commands(self):
        script = Path(__file__).with_name("build.sh").read_text(encoding="utf-8")
        current = [p for p in (*gate.LIVE_PROGRAMS, *gate.SPLIT_PROGRAMS) if p not in gate.NATIVE_REPLACEMENTS]
        for path in (*current, *gate.NATIVE_TOOLS):
            self.assertIn(f'["/{path}"]="0:0:755"', script)

    @unittest.skipIf(os.name == "nt", "requires POSIX modes")
    def test_live_commands_must_run_as_desktop_user(self):
        for name in (*gate.LIVE_PROGRAMS, *gate.SPLIT_PROGRAMS):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
            path.chmod(0o755)
        gate.verify_live_modes(self.root, split=True)
        for name in (*gate.LIVE_PROGRAMS, *gate.SPLIT_PROGRAMS):
            path = self.root / name
            path.chmod(0o700)
            with self.assertRaisesRegex(ValueError, "executable mode"):
                gate.verify_live_modes(self.root, split=True)
            path.chmod(0o755)

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / gate.REPO
        self.repo.mkdir(parents=True)
        self.branding = self.repo / "furros-branding-1.0-1-any.pkg.tar.zst"
        self.mirrors = self.repo / "furros-mirrorlist-1.0-1-any.pkg.tar.zst"
        self.furrboot = self.repo / "furrboot-0.2.0-10-x86_64.pkg.tar.zst"
        self.write(gate.VERSION, CURRENT + "\n")
        self.write("etc/os-release", f'VERSION_ID="{CURRENT}"\n')
        for member in (*gate.BRANDING_FILES, *gate.LOCALES):
            self.write(member, member + "\n")

    def write(self, name, content):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8", newline="\n")

    def test_live_labels_after_pacstrap(self):
        version = "1.0-beta.4.7-rc2"
        gate.verify_live_identity(self.root, CURRENT)
        with self.assertRaises(FileNotFoundError):
            gate.verify_live_identity(self.root, version)
        for label in ("1.0-beta.4.7", version + "0", "Arch Linux", "\nFurrOS " + version):
            self.write("etc/issue", f"FurrOS {label}  \\r  (\\l)\n")
            with self.assertRaisesRegex(ValueError, "console banner"):
                gate.verify_live_identity(self.root, version)
        self.write("etc/issue", f"\\e[38;2;127;240;240m  FurrOS\\e[0m {version}  \\r  (\\l)\n")
        self.write("usr/lib/os-release", 'VERSION_ID="1.0-beta.4.7"\n')
        with self.assertRaisesRegex(ValueError, "Vendor os-release"):
            gate.verify_live_identity(self.root, version)
        self.write("usr/lib/os-release", f'VERSION_ID="{version}"\n')
        gate.verify_live_identity(self.root, version)
        self.write("etc/lsb-release", 'DISTRIB_DESCRIPTION="FurrOS 1.0-beta.4.7"\n')
        with self.assertRaisesRegex(ValueError, "LSB description"):
            gate.verify_live_identity(self.root, version)
        self.write("etc/lsb-release", f'DISTRIB_ID=Arch\nDISTRIB_DESCRIPTION="FurrOS {version}"\n')
        gate.verify_live_identity(self.root, version)

    def test_native_center_is_required_only_since_46(self):
        self.assertFalse(gate.managed_center("1.0-beta.4.5"))
        self.assertTrue(gate.managed_center("1.0-beta.4.10"))
        version = "1.0-beta.4.6"
        self.write(gate.VERSION, version + "\n")
        self.write("etc/os-release", f'VERSION_ID="{version}"\n')
        for member in gate.CENTER_FILES:
            self.write(member, member + "\n")
            (self.root / member).chmod(0o755)
        with self.assertRaises(FileNotFoundError):
            gate.inspect(self.root, version)
        self.write(gate.GERMAN, "de\n")
        with self.assertRaisesRegex(ValueError, "x86_64 Linux executable"):
            gate.inspect(self.root, version)
        (self.root / gate.CENTER_EXE).write_bytes(b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00")
        if os.name == "nt":
            # NTFS cannot model the Unix permissions on a SquashFS image.
            with self.assertRaisesRegex(ValueError, "Missing executable mode"):
                gate.inspect(self.root, version)
            return
        report = gate.inspect(self.root, version)
        self.assertTrue(set(gate.CENTER_FILES).issubset(report["live_sha256"]))
        (self.root / gate.CENTER_EXE).chmod(0o644)
        with self.assertRaisesRegex(ValueError, "Missing executable mode"):
            gate.inspect(self.root, version)

    def test_release_suffix_does_not_skip_native_or_split_checks(self):
        for suffix in ("", "-rc1", "-rc.3", "+build.2"):
            with self.subTest(suffix=suffix):
                self.assertTrue(gate.managed_center("1.0-beta.4.6" + suffix))
                self.assertFalse(gate.split_packages("1.0-beta.4.6" + suffix))
                self.assertTrue(gate.split_packages("1.0-beta.4.7" + suffix))
                self.assertTrue(gate.split_packages("1.0-beta.4.10" + suffix))
        self.assertFalse(gate.managed_center("1.0-beta.4.5-rc.7"))
        self.assertFalse(gate.split_packages("1.0-beta.4.7unknown"))

    @unittest.skipIf(os.name == "nt", "requires POSIX symlinks and permissions")
    def test_split_image_requires_recovery_helpers_and_relative_aliases(self):
        version = "1.0-beta.4.7-rc1"
        self.write(gate.VERSION, version + "\n")
        self.write("etc/os-release", f'VERSION_ID="{version}"\n')
        for member in (*gate.CENTER_FILES, gate.GERMAN, *gate.SPLIT_FILES):
            self.write(member, member + "\n")
            (self.root / member).chmod(0o755)
        (self.root / gate.CENTER_EXE).write_bytes(b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00")
        for path, target in gate.CENTER_ALIASES.items():
            (self.root / path).symlink_to(target)
        self.assertEqual(gate.inspect(self.root, version)["live_symlinks"], gate.CENTER_ALIASES)
        alias = self.root / "usr/local/bin/furros-de"
        alias.unlink()
        for value in (None, "/usr/local/bin/furros-control-center", "furros-brand"):
            if value:
                alias.symlink_to(value)
            with self.assertRaisesRegex(ValueError, "furros-de"):
                gate.inspect(self.root, version)
            alias.unlink(missing_ok=True)
        alias.symlink_to("furros-control-center")
        for name in ("usr/lib/furros/drivers/repair_x11.py", "usr/lib/furros/drivers/display_report.py",
                     "usr/local/bin/furros-session-report", "usr/local/bin/furros-clipboard"):
            (self.root / name).unlink()
            with self.assertRaises(FileNotFoundError):
                gate.inspect(self.root, version)
            self.write(name, name)

    def test_split_file_and_directory_owners_are_unambiguous(self):
        from staged_packages import manifests
        packages = manifests()
        for name in (*gate.SPLIT_FILES, *gate.CENTER_ALIASES, *gate.CENTER_FILES):
            self.assertIn(gate.payload_owner(name, packages), packages)
        self.assertEqual(gate.payload_owner("usr/lib/furros/drivers/repair_x11.py", packages), "furros-drivers")
        for name in ("usr/lib/furros/deepin_lock.py", "usr/share/libalpm/hooks/62-furros-deepin-lock.hook"):
            self.assertIn(name, gate.SPLIT_SOURCES)
            self.assertEqual(gate.payload_owner(name, packages), "furros-core")
        self.assertEqual(gate.payload_owner("usr/lib/furros/academy/refresh_tray.py", packages), "furros-control-center")
        with self.assertRaisesRegex(ValueError, "one staged owner"):
            gate.payload_owner("usr/lib/furros/academy/missing.py", packages)
        packages["other"] = SimpleNamespace(name="other", paths=["usr/lib/furros/drivers/repair_x11.py"])
        with self.assertRaisesRegex(ValueError, "one staged owner"):
            gate.payload_owner("usr/lib/furros/drivers/repair_x11.py", packages)

    def test_split_helpers_must_match_checkout(self):
        for member in gate.SPLIT_SOURCES:
            with self.subTest(member=member), self.assertRaisesRegex(ValueError, "Live helper"):
                gate.verify_checkout({member: b"old copy"}, gate.CHECKOUT)

    @unittest.skipUnless(os.name != "nt" and shutil.which("bsdtar"), "requires bsdtar and symlinks")
    def test_package_alias_is_not_a_copied_file_or_another_command(self):
        name = "usr/local/bin/furros-de"
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        for link in ("furros-control-center", "furros-about", None):
            if link:
                path.symlink_to(link)
            else:
                path.write_bytes(b"furros-control-center")
            subprocess.run(["bsdtar", "-cf", "pkg.tar", name], check=True, cwd=self.root)
            self.assertEqual(gate.package_link_matches(self.root / "pkg.tar", name, "furros-control-center"),
                             link == "furros-control-center")
            path.unlink()

    @unittest.skipUnless(shutil.which("mksquashfs") and shutil.which("unsquashfs"), "requires squashfs-tools")
    def test_entire_image_is_read_even_outside_selected_paths(self):
        root = self.root / "outside"
        root.mkdir()
        rng = random.Random(47)
        (root / "data").write_bytes(b"".join(rng.randbytes(1024) * 8 for _ in range(64)))
        sfs = self.root / "test.sfs"
        subprocess.run(["mksquashfs", str(root), str(sfs), "-comp", "xz", "-noappend", "-processors", "1",
                        "-no-progress"], check=True, stdout=subprocess.DEVNULL)
        gate.verify_squashfs_data(sfs)
        data = bytearray(sfs.read_bytes())
        data[len(data) // 2] ^= 0x80
        sfs.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "Cannot read complete SquashFS"):
            gate.verify_squashfs_data(sfs)

    @unittest.skipUnless(all(shutil.which(x) for x in ("mksquashfs", "unsquashfs", "xorriso")),
                         "requires squashfs-tools and xorriso")
    def test_extract_from_real_iso(self):
        source = self.root / "source"
        image_dir = self.root / "media/arch/x86_64"
        image_dir.mkdir(parents=True)
        sfs = image_dir / "airootfs.sfs"
        iso = self.root / "test.iso"
        self.write(f"source/{gate.VERSION}", LEGACY + "\n")
        self.write("source/unused", "other data\n")
        subprocess.run(["mksquashfs", str(source), str(sfs), "-noappend", "-processors", "1",
                        "-no-progress", "-quiet"], check=True)
        self.write("media/arch/x86_64/airootfs.sha512", gate.digest(sfs, "sha512") + "  " + sfs.name + "\n")
        subprocess.run(["xorriso", "-as", "mkisofs", "-quiet", "-r", "-o", str(iso), str(self.root / "media")],
                       check=True, stderr=subprocess.PIPE)
        temporary = self.root / "extract"
        temporary.mkdir()
        extracted = gate.extract_iso(iso, temporary)
        self.assertEqual((extracted / gate.VERSION).read_text().strip(), LEGACY)
        self.assertFalse((extracted / "unused").exists())
        if os.environ.get("FURROS_TEST_EXTRACTOR"):
            direct = self.root / "direct"
            direct.mkdir()
            tool = Path(os.environ["FURROS_TEST_EXTRACTOR"])
            result = gate.extract_iso(iso, direct, tool)
            self.assertEqual((result / gate.VERSION).read_bytes(), (extracted / gate.VERSION).read_bytes())
            self.assertFalse((result / "unused").exists())
            self.assertFalse((direct / sfs.name).exists())

    @unittest.skipUnless(os.environ.get("FURROS_TEST_EXTRACTOR"), "set FURROS_TEST_EXTRACTOR to extract_live_root")
    def test_native_extractor_checks_unselected_data(self):
        tool = Path(os.environ["FURROS_TEST_EXTRACTOR"])
        source = self.root / "source"
        media = self.root / "media/arch/x86_64"
        media.mkdir(parents=True)
        sfs = media / "airootfs.sfs"
        self.write(f"source/{gate.VERSION}", LEGACY + "\n")
        rng = random.Random(47)
        (source / "unused").write_bytes(b"".join(rng.randbytes(1024) * 8 for _ in range(64)))
        subprocess.run(["mksquashfs", str(source), str(sfs), "-comp", "xz", "-noappend", "-processors", "1",
                        "-no-progress", "-quiet"], check=True)
        original = gate.digest(sfs, "sha512")
        data = bytearray(sfs.read_bytes())
        data[len(data) // 2] ^= 0x80
        sfs.write_bytes(data)
        for tag, sha, failure in (("checksum", original, "SHA-512"),
                                  ("compressed", gate.digest(sfs, "sha512"), "Cannot read complete SquashFS")):
            with self.subTest(tag=tag):
                image = self.root / (tag + ".iso")
                dest = self.root / tag
                dest.mkdir()
                self.write("media/arch/x86_64/airootfs.sha512", sha + " *airootfs.sfs\n")
                subprocess.run(["xorriso", "-as", "mkisofs", "-quiet", "-r", "-o", str(image), str(self.root / "media")],
                               check=True, stderr=subprocess.PIPE)
                result = subprocess.run([str(tool), str(image), str(dest), gate.VERSION], text=True,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(failure, result.stderr)
                self.assertFalse((dest / "root").exists())

    def inspect_signed(self, *, packaged_version=CURRENT, stale=None, mirrors="https://furros.xyz/repo/x86_64",
                       furrboot=None, fingerprint=b"A" * 40, **options):
        with patch.object(gate, "read_nonempty", wraps=gate.read_nonempty) as read:
            def fixture(path):
                if path == self.repo / "furros.fingerprint":
                    return fingerprint
                if path.parent == self.repo:
                    return b"in-memory repository metadata"
                return path.read_bytes()
            read.side_effect = fixture
            for name in (self.branding.name, self.mirrors.name):
                self.write(f"{gate.REPO}/{name}", "in-memory package IO")
            arches = {"furros-branding": self.branding, "furros-mirrorlist": self.mirrors,
                      "furrboot": furrboot}

            def member(archive, name, optional=False):
                if archive == self.mirrors:
                    return (f"Server = {mirrors}\n" if mirrors else "# Offline repository\n").encode()
                if name == gate.VERSION:
                    return (packaged_version + "\n").encode()
                if name == stale:
                    return b"old content"
                return (self.root / name).read_bytes()

            with patch.object(gate, "package", side_effect=lambda repo, name, optional=False: arches[name]), \
                    patch.object(gate, "package_file", side_effect=member), \
                    patch.object(gate, "describe_index", return_value=({}, set())), \
                    patch.object(gate, "check_index_package"):
                return gate.inspect(self.root, CURRENT, **options)

    def test_source_image_and_signed_requirement(self):
        self.assertEqual(gate.inspect(self.root, CURRENT, repository="source")["repository"], "source")
        with self.assertRaisesRegex(ValueError, "does not embed a signed"):
            gate.inspect(self.root, CURRENT, repository="signed")

    @unittest.skipIf(os.name == "nt", "Arch temporary directories")
    def test_small_tmpfs_does_not_override_explicit_workspace(self):
        image = self.root / "example.iso"
        image.touch()
        def usage(folder):
            return SimpleNamespace(free=(32 if folder == Path("/tmp") else 2048) << 20)

        with patch.object(gate.tempfile, "gettempdir", return_value="/tmp"), \
                patch.object(gate.shutil, "disk_usage", side_effect=usage), \
                patch.object(os, "access", return_value=True), patch.object(Path, "is_dir", return_value=True), \
                patch.dict(os.environ, {"TMPDIR": "", "TMP": "", "TEMP": ""}):
            self.assertEqual(gate.iso_workspace(image), Path("/var/tmp"))
            os.environ["TMPDIR"] = "/tmp"
            self.assertEqual(gate.iso_workspace(image), Path("/tmp"))

    def test_finished_iso_rejects_missing_repository_by_default(self):
        argv = ["verify_release_payload.py", "--iso", "local.iso", "--version", CURRENT]
        with patch.object(sys, "argv", argv), patch.object(gate, "extract_iso", return_value=self.root):
            with self.assertRaisesRegex(SystemExit, "does not embed a signed"):
                gate.main()

    def test_packed_media_preserves_the_preverified_key_and_packages(self):
        self.write(gate.BACKEND, "installer")
        self.write(f"{gate.SHARE}/revoked-signers", "retired key")
        for name in gate.REPO_METADATA:
            self.write(f"{gate.REPO}/{name}", name)
        signature = Path(gate.REPO) / "furros-keyring-1-1-any.pkg.tar.zst.sig"
        self.write(signature, "signature")
        with tempfile.TemporaryDirectory() as output:
            packed = shutil.copytree(self.root, Path(output) / "extracted")
            gate.compare_staged_repository(packed, self.root)
            (packed / signature).unlink()
            with self.assertRaisesRegex(ValueError, "signatures differ"):
                gate.compare_staged_repository(packed, self.root)
            (packed / gate.REPO / "furros.fingerprint").write_bytes(b"B" * 40)
            with self.assertRaisesRegex(ValueError, "furros.fingerprint"):
                gate.compare_staged_repository(packed, self.root)

    def test_signed_payload_requires_a_complete_pin(self):
        self.assertEqual(self.inspect_signed(fingerprint=b"b" * 40 + b"\n")["repository_signer"], "B" * 40)
        for bad in (b"", b"F" * 16, b"g" * 40, b"A" * 40 + b"\n" + b"B" * 40):
            with self.subTest(pin=bad), self.assertRaisesRegex(ValueError, "fingerprint"):
                self.inspect_signed(fingerprint=bad)

    @unittest.skipUnless(BASH, "Bash is required")
    def test_partial_release_settings_never_select_a_disposable_signer(self):
        output = self.root / "iso"
        settings = {"FURROS_REPO_PUBLIC_KEY": "public.gpg", "FURROS_SIGNED_REPO_DIR": "packages",
                    "FURROS_REPO_SIGNING_HOME": "keyring", "FURROS_REPO_URL": "https://furros.xyz",
                    "FURROS_ISO_SIGNER": "A" * 40, "FURROS_REPO_OFFLINE": "0"}
        clean = {k: v for k, v in os.environ.items() if not k.startswith("FURROS_")}
        for key, value in settings.items():
            with self.subTest(setting=key):
                result = subprocess.run(
                    [BASH, (gate.CHECKOUT / "tools/build.sh").as_posix(), gate.CHECKOUT.as_posix(), output.as_posix()],
                    env={**clean, key: value}, text=True, capture_output=True, timeout=15,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("FURROS_REPO_SIGNER", result.stderr)
                self.assertFalse(output.exists())

    def test_pin_must_be_explicit_and_never_qualifies_for_publication(self):
        self.write(gate.REPOSITORY_VERSION, LEGACY + "\n")
        with self.assertRaisesRegex(ValueError, "Repository pin"):
            gate.inspect(self.root, CURRENT)
        self.assertEqual(gate.inspect(self.root, CURRENT, LEGACY)["repository_version"], LEGACY)
        with self.assertRaisesRegex(ValueError, "older repository version"):
            self.inspect_signed(packaged_version=LEGACY, repository_version=LEGACY, published=True)

    @unittest.skipUnless(BASH, "Bash is required")
    def test_build_rejects_legacy_pin_without_signed_input(self):
        output = self.root / "iso"
        process = subprocess.run(
            [BASH, (gate.CHECKOUT / "tools/build.sh").as_posix(), gate.CHECKOUT.as_posix(), output.as_posix()],
            env={**os.environ, "FURROS_BUILD_VERSION": CURRENT, "FURROS_REPOSITORY_VERSION": LEGACY,
                 "FURROS_ISO_EDITION": "lite", "FURROS_SIGNED_REPO_DIR": "", "FURROS_REPO_SIGNER": "",
                 "FURROS_REPO_PUBLIC_KEY": "", "FURROS_FURRBOOT_EFI": ""},
            text=True, capture_output=True, timeout=15,
        )
        self.assertNotEqual(process.returncode, 0)
        self.assertIn("only when reusing an existing signed repository", process.stderr)
        self.assertFalse(output.exists())

    def test_old_branding_version_and_stale_updater_are_detected(self):
        with self.assertRaisesRegex(ValueError, "Stale branding package installs"):
            self.inspect_signed(packaged_version=LEGACY)
        with self.assertRaisesRegex(ValueError, "Live payload and furros-branding differ.*furros-update"):
            self.inspect_signed(stale="usr/local/bin/furros-update")
        self.write(gate.REPOSITORY_VERSION, LEGACY + "\n")
        report = self.inspect_signed(packaged_version=LEGACY, repository_version=LEGACY,
                                     stale="usr/local/bin/furros-update")
        self.assertEqual(report["compatibility_differences"], ["usr/local/bin/furros-update"])

    def test_new_release_rejects_an_explicit_old_mirror_path(self):
        with self.assertRaisesRegex(ValueError, "does not match repository version"):
            self.inspect_signed(mirrors=f"https://furros.online/repo/{LEGACY}/x86_64")
        report = self.inspect_signed()
        self.assertEqual(report["update_mirrors"], [f"https://furros.xyz/repo/{CURRENT}/x86_64"])

    def test_the_downloader_must_recognize_the_packaged_furrboot(self):
        efi = b"MZ FurrBoot verified fixture"
        approved = hashlib.sha256(efi).hexdigest()
        pins = self.root / "src/downloader/assets/furrboot.sha256"
        pins.parent.mkdir(parents=True, exist_ok=True)
        with patch.object(gate, "pkginfo", side_effect=["0.2.0-20", "x86_64"] * 4), \
                patch.object(gate, "expected_furrboot_version", return_value="0.2.0-20"), \
                patch.object(gate, "FURRBOOT_FILES", {}), patch.object(gate, "package_file", return_value=efi):
            for bad in ["0" * 64, approved + "\n" + approved, approved + "\n" + "bad"]:
                pins.write_text(bad + "\n", encoding="ascii")
                with self.assertRaisesRegex(ValueError, "Windows repair list"):
                    gate.inspect_furrboot(self.furrboot, self.root, None)
            pins.write_text(approved + "\n", encoding="ascii")
            self.assertEqual(gate.inspect_furrboot(self.furrboot, self.root, None)["efi_sha256"], approved)

    def test_furrboot_must_match_tested_binary(self):
        wanted = self.root / "tested.efi"
        wanted.write_bytes(b"MZ exact build")
        with patch.object(gate, "pkginfo", side_effect=["0.2.0-10", "x86_64"]), \
                patch.object(gate, "expected_furrboot_version", return_value="0.2.0-10"), \
                patch.object(gate, "FURRBOOT_FILES", {}), \
                patch.object(gate, "package_file", return_value=b"MZ outdated build"):
            with self.assertRaisesRegex(ValueError, "different EFI file"):
                gate.inspect_furrboot(self.furrboot, self.root, wanted)
        with self.assertRaisesRegex(ValueError, "does not contain FurrBoot"):
            self.inspect_signed(require_furrboot=True)

    def test_lite_and_offline_use_one_published_repository(self):
        manifest = self.repo.parent / "inputs.json"
        manifest.write_text("{}", encoding="utf-8")
        release = {}
        for edition in ("lite", "offline"):
            files = {}
            for name in gate.REPO_METADATA:
                data = (edition + name).encode()
                files[name] = hashlib.sha256(data).hexdigest()
                if edition == "lite":
                    self.write(f"{gate.REPO}/{name}", data.decode())
            release[edition] = {"files": files}
        with patch("arch_release.validate", return_value=release):
            pins = gate.published_index_pins(self.repo, manifest)
            self.write(f"{gate.REPO}/furros.db.sig", "offlinefurros.db.sig")
            with self.assertRaisesRegex(ValueError, "metadata differs"):
                gate.published_index_pins(self.repo, manifest)
        url = "https://furros.xyz/repo/1.0-beta.4.7/x86_64"
        with patch.object(gate, "build_opener") as create:
            create.return_value.open.side_effect = [BytesIO(("offline" + name).encode()) for name in gate.UPDATE_INDEX]
            gate.check_published(self.repo, [url], pins=pins)
            headers = dict(create.return_value.addheaders)
            self.assertTrue(headers["User-Agent"].startswith("FurrOS/"))
            self.assertEqual(headers["Accept-Encoding"], "identity")
            create.return_value.open.side_effect = [BytesIO(b"litefurros.db")]
            with self.assertRaisesRegex(ValueError, "differs from the signed index"):
                gate.check_published(self.repo, [url], pins=pins)

    def test_rc_keeps_stable_urls_unchanged(self):
        files = {key: key.encode() for key in gate.UPDATE_INDEX}
        release = {"offline": {"files": {k: hashlib.sha256(v).hexdigest() for k, v in files.items()}}}
        with patch("target_47.archived_inputs", return_value=release), patch.object(gate, "published_bytes") as load:
            load.side_effect = lambda _, url: files[url.rsplit("/", 1)[1]]
            mirrors = gate.check_stable_mirrors()
            self.assertEqual(len(set(mirrors)), 6)
            self.assertEqual(load.call_count, 12)
            for host in ("furros.ru", "furros.xyz", "furros.online"):
                self.assertIn(f"https://{host}/repo/x86_64", mirrors)
                self.assertIn(f"https://{host}/repo/1.0-beta.4.7/x86_64", mirrors)
            for changed in mirrors:
                load.side_effect = lambda _, url: b"rc" if url.startswith(changed + "/") else files[url.rsplit("/", 1)[1]]
                with self.subTest(changed=changed), self.assertRaisesRegex(ValueError, "signed index"):
                    gate.check_stable_mirrors()

    def test_published_check_only_retries_transient_failures(self):
        url = "https://furros.ru/repo/1.0-beta.4.7/x86_64/furros.db.sig"
        with patch.object(gate, "build_opener") as create:
            opener = create.return_value
            opener.open.side_effect = [URLError(ssl.SSLEOFError()), ConnectionResetError(), BytesIO(b"sig")]
            self.assertEqual(gate.published_bytes(opener, url), b"sig")
            self.assertEqual(opener.open.call_count, 3)
            self.assertTrue(all(call.args == (url,) for call in opener.open.call_args_list))
            opener.open.reset_mock()
            opener.open.side_effect = URLError(ssl.SSLCertVerificationError())
            with self.assertRaisesRegex(ValueError, "unavailable"):
                gate.published_bytes(opener, url)
            self.assertEqual(opener.open.call_count, 1)

    def test_published_check_rejects_404_and_mismatched_mirror(self):
        for name in gate.UPDATE_INDEX:
            self.write(f"{gate.REPO}/{name}", "expected index data")
        url = f"https://furros.xyz/repo/{CURRENT}/x86_64"
        with patch.object(gate, "build_opener") as create:
            opener = create.return_value
            opener.open.side_effect = HTTPError(url + "/furros.db", 404, "Not Found", {}, None)
            with self.assertRaisesRegex(ValueError, "Published repository unavailable.*404"):
                gate.check_published(self.repo, [url])
            self.assertTrue(opener.open.side_effect.closed)
            opener.open.side_effect = None
            opener.open.return_value = BytesIO(b"wrong index data")
            with self.assertRaisesRegex(ValueError, "differs from the signed index"):
                gate.check_published(self.repo, [url])
            opener.open.side_effect = [BytesIO(b"expected index data") for _ in gate.UPDATE_INDEX]
            gate.check_published(self.repo, [url])
        with self.assertRaisesRegex(ValueError, "no published HTTPS repositories"):
            gate.check_published(self.repo, [])


if __name__ == "__main__":
    unittest.main()
