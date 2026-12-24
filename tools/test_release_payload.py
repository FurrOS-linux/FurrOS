"""Regression tests for the release payload gate."""

from io import BytesIO
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from urllib.error import HTTPError

import verify_release_payload as gate

CURRENT = "1.0-beta.4.3.2.1"
LEGACY = "1.0-beta.4.3.2"
BASH = os.environ.get("FURRBOOT_TEST_BASH") or (shutil.which("bash") if os.name != "nt" else None)


class ReleasePayloadTest(unittest.TestCase):
    def test_inline_server_cannot_hide_behind_unused_mirrorlist(self):
        mirrors = "".join(f"Server = https://{n}.example/$repo/os/$arch\n" for n in range(3))
        conf = "[core]\nInclude = /etc/pacman.d/mirrorlist\n[extra]\n" + mirrors
        self.assertEqual(gate.arch_mirror_counts(conf, mirrors), {"core": 3, "extra": 3})
        with self.assertRaisesRegex(ValueError, "core"):
            gate.arch_mirror_counts(conf.replace("Include = /etc/pacman.d/mirrorlist", mirrors.splitlines()[0]), mirrors)

    def test_archiso_explicitly_sets_modes_for_live_commands(self):
        script = Path(__file__).with_name("build.sh").read_text(encoding="utf-8")
        for path in gate.LIVE_PROGRAMS:
            self.assertIn(f'["/{path}"]="0:0:755"', script)

    @unittest.skipIf(os.name == "nt", "requires POSIX modes")
    def test_live_commands_must_run_as_desktop_user(self):
        for name in gate.LIVE_PROGRAMS:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
            path.chmod(0o755)
        gate.verify_live_modes(self.root)
        for name in gate.LIVE_PROGRAMS:
            path = self.root / name
            path.chmod(0o700)
            with self.assertRaisesRegex(ValueError, "executable mode"):
                gate.verify_live_modes(self.root)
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

    def test_published_check_rejects_404_and_mismatched_mirror(self):
        for name in gate.UPDATE_INDEX:
            self.write(f"{gate.REPO}/{name}", "expected index data")
        url = f"https://furros.xyz/repo/{CURRENT}/x86_64"
        with patch.object(gate, "build_opener") as create:
            opener = create.return_value
            opener.open.side_effect = HTTPError(url + "/furros.db", 404, "Not Found", {}, None)
            with self.assertRaisesRegex(ValueError, "Published repository unavailable.*404"):
                gate.check_published(self.repo, [url])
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
