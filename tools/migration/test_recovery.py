import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools/furros_data"))
import migrate


PARTUUID = "58022bbf-f2fe-40ec-83fe-56cf23c35cc9"
BOOT_ID = "46d91f89-b52e-4660-b2fa-3e2844f77c11"
CORE_PLAN = {"linux": ("core", "7.4.0-1"), "pacman": ("core", "7.1.0-2")}
FINGERPRINT = "A" * 40


def release(version, rolling=False):
    return f'ID=furros\nVERSION_ID="{version}"\n' + ("BUILD_ID=rolling\n" if rolling else "")


class SourceVersionTests(unittest.TestCase):
    def test_known_old_releases_and_previous_rolling_identity(self):
        for version in ("1.0-beta.3.9", "1.0-beta.4.1", "1.0-beta.4.2", "1.0-beta.4.2.9"):
            with self.subTest(version=version):
                migrate.check_source_version(release(version), version)
        migrate.check_source_version(release("1.0", rolling=True))

    def test_modern_releases_and_conflicting_branding_stop_before_migration(self):
        for version in ("1.0-beta.4.3", "1.0-beta.4.3.2", "1.0-beta.4.3.2.1",
                        "1.0-beta.4.4", "1.1", "2.0"):
            with self.subTest(version=version), self.assertRaisesRegex(migrate.MigrationError, "furros-update"):
                migrate.check_source_version(release(version))
        for version in ("1.0-beta.4.3.2", "1.0-beta.4.3.2.1", "1.0-beta.4.4", "2.0"):
            with self.subTest(version=version), self.assertRaisesRegex(migrate.MigrationError, "furros-update"):
                migrate.check_source_version(release("1.0-beta.4.2"), version, allow_target=True)

    def test_only_exact_target_can_continue_with_a_pending_release_journal(self):
        migrate.check_source_version(release("1.0-beta.4.3"), "1.0-beta.4.3", allow_target=True)
        with self.assertRaisesRegex(migrate.MigrationError, "Unrecognized"):
            migrate.check_source_version(release("unknown"), allow_target=True)


class RecoveryTests(unittest.TestCase):
    def setUp(self):
        self.state = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(migrate, "STATE", self.state))
        self.enterContext(patch.object(migrate, "LOCAL_DB", self.state / "local"))
        self.marker = self.state / "legacy-boot"

    def test_silent_download_shows_elapsed_time_and_preserves_output(self):
        stream = io.BytesIO(b"package bytes\n")
        with patch.object(migrate.select, "select", side_effect=[([], [], []), ([stream], [], []),
                                                                 ([stream], [], [])]), \
                patch.object(migrate.time, "monotonic", side_effect=[1.0, 76.0, 77.0, 77.1]), \
                patch("builtins.print") as output:
            self.assertEqual(list(migrate.output_chunks(stream, True)), [b"package bytes\n"])
            self.assertEqual(output.call_count, 1)
            self.assertIn("1:15", output.call_args.args[0])
            self.assertNotIn("100%", output.call_args.args[0])
        self.assertEqual(list(migrate.output_chunks(io.BytesIO(b"unchanged"), False)), [b"unchanged"])

    def test_long_install_is_not_described_as_a_download(self):
        stream = io.BytesIO(b"post-transaction\n")
        with patch.object(migrate.select, "select", side_effect=[([], [], []), ([stream], [], []),
                                                                 ([stream], [], [])]), \
                patch.object(migrate.time, "monotonic", side_effect=[1.0, 76.0, 77.0, 77.1]), \
                patch("builtins.print") as output:
            self.assertEqual(list(migrate.output_chunks(stream, True, action="Сборка модулей ядра")),
                             [b"post-transaction\n"])
        output.assert_called_once()
        self.assertIn("Сборка модулей ядра · 1:15", output.call_args.args[0])
        self.assertNotIn("ещё не началась", output.call_args.args[0])

    def test_interruption_after_packages_does_not_repeat_application(self):
        packages = {key: ver for key, (_, ver) in CORE_PLAN.items()}
        before = {"linux": "7.3.0-1", "pacman": "7.1.0-2"}
        journal_stamps = {key: [1, 2, 3, 4] for key in before}
        with patch.object(migrate, "package_stamp", side_effect=lambda n, _: journal_stamps[n]):
            migrate.record_transaction("arch", CORE_PLAN, before, config="[options]\n[core]\n")
            pending = migrate.read_transaction("arch")
            self.assertFalse(migrate.transaction_applied(pending, before))
            self.assertFalse(migrate.transaction_applied(pending, packages))
            journal_stamps["linux"] = [5, 6, 7, 8]
            self.assertFalse(migrate.transaction_applied(pending, packages))
            journal_stamps["pacman"] = [9, 10, 11, 12]
            self.assertTrue(migrate.transaction_applied(pending, packages))
            migrate.mark_applied(pending, packages)
        finished = migrate.read_transaction("arch")
        self.assertTrue(migrate.transaction_applied(finished, packages))
        self.assertFalse(migrate.transaction_applied(finished, before))

    def test_corrupt_migration_marker_cannot_skip_phase_one(self):
        real_read = Path.read_text
        self.marker.write_text("invalid\n", encoding="utf-8")

        def read(path, *args, **kwargs):
            return BOOT_ID if path.name == "boot_id" else real_read(path, *args, **kwargs)

        with patch.object(Path, "stat", return_value=type("Private", (), {"st_uid": 0, "st_mode": 0o40700})()), \
                patch.object(Path, "is_symlink", return_value=False), \
                patch.object(Path, "read_text", read), patch.object(migrate, "verify_stock_boot") as stock:
            with self.assertRaisesRegex(migrate.MigrationError, "Invalid legacy"):
                migrate.legacy_resume()
            stock.assert_not_called()

    def test_bios_resume_requires_a_new_boot_and_the_stock_kernel(self):
        self.marker.write_text(BOOT_ID + "\n", encoding="utf-8")
        real_read = Path.read_text
        current_boot = BOOT_ID

        def read(path, *args, **kwargs):
            return current_boot if path.name == "boot_id" else real_read(path, *args, **kwargs)

        private = type("Private", (), {"st_uid": 0, "st_mode": 0o40700})()
        with patch.object(Path, "stat", return_value=private), \
                patch.object(Path, "is_symlink", return_value=False), patch.object(Path, "read_text", read), \
                patch.object(migrate, "legacy_esp") as efi, patch.object(migrate, "verify_stock_boot") as stock:
            with self.assertRaisesRegex(migrate.MigrationError, "from GRUB"):
                migrate.legacy_resume(bios_kind="grub")
            stock.assert_not_called()
            current_boot = "f81092e0-9ddb-4efb-9257-ba87b907d468"
            stock.side_effect = migrate.MigrationError("old kernel")
            with self.assertRaisesRegex(migrate.MigrationError, "old kernel"):
                migrate.legacy_resume(bios_kind="grub")
            stock.side_effect = None
            self.assertEqual(migrate.legacy_resume(bios_kind="grub"), (self.marker, current_boot, True))
            self.assertEqual(stock.call_args_list, [call("grub"), call("grub")])
            efi.assert_not_called()

    def test_invalid_journal_is_a_hard_stop(self):
        (self.state / "release-transaction.json").write_text('{"format": 99}', encoding="utf-8")
        with self.assertRaisesRegex(migrate.MigrationError, "Invalid migration journal"):
            migrate.read_transaction("release")

    def test_completed_release_finishes_without_contacting_the_repo(self):
        installed = {"furros-branding": "1.0-1"}
        plan = {"furros-branding": ("furros", "1.0-1")}
        record = migrate.record_transaction("release", plan, {}, legacy=False, preferences=[], mirrors=[])
        migrate.mark_applied(record, installed)
        with patch.object(migrate, "validate_state"), \
                patch.object(migrate, "machine", return_value=(installed, False)), \
                patch.object(migrate, "grub_esp", return_value=None), patch.object(migrate, "verify_boot_scope"), \
                patch.object(migrate, "release_bundle") as fetch, patch.object(migrate, "finish_release") as finish:
            migrate.migrate(self.state, True)
            finish.assert_not_called()
            migrate.migrate(self.state, False)
            finish.assert_called_once()
            fetch.assert_not_called()

    def test_arch_apply_replays_only_unfinished_boot_preparation(self):
        installed = {key: ver for key, (_, ver) in CORE_PLAN.items()}
        saved = "[options]\n[core]\n"
        record = migrate.record_transaction("arch", CORE_PLAN, {}, config=saved)
        migrate.mark_applied(record, installed)
        esp = self.state / "esp"
        with patch.object(migrate, "validate_state"), \
                patch.object(migrate, "machine", return_value=(installed, True)), \
                patch.object(migrate, "legacy_boot_partition", return_value=(esp, None)), \
                patch.object(migrate, "legacy_resume", return_value=(self.marker, BOOT_ID, "arch-installing")), \
                patch.object(migrate, "stock_kernel", return_value="7.4.0-arch1-1"), \
                patch.object(migrate, "verify_boot_scope"), \
                patch.object(migrate, "release_bundle") as fetch, patch.object(migrate, "finish_arch_phase") as finish:
            migrate.migrate(self.state, True)
            self.assertFalse(self.marker.exists())
            migrate.migrate(self.state, False)
            self.assertEqual(self.marker.read_text(encoding="utf-8"), "arch-installed\n")
            finish.assert_called_once_with(esp, self.marker, BOOT_ID, installed, saved)
            fetch.assert_not_called()

    def test_arch_installed_with_leftover_kernel_resumes_boot_only(self):
        installed = {key: ver for key, (_, ver) in CORE_PLAN.items()}
        saved = "[options]\n[core]\n"
        record = migrate.record_transaction("arch", CORE_PLAN, {}, config=saved)
        migrate.mark_applied(record, installed)
        self.marker.write_text("arch-installed\n")
        esp = self.state / "esp"
        with patch.object(migrate, "validate_state"), \
                patch.object(migrate, "machine", return_value=(installed, True)), \
                patch.object(migrate, "legacy_boot_partition", return_value=(esp, None)), \
                patch.object(migrate, "legacy_resume", return_value=(self.marker, BOOT_ID, "arch-installed")), \
                patch.object(migrate, "verify_boot_scope"), patch.object(migrate, "stock_kernel") as stock, \
                patch.object(migrate, "release_bundle") as fetch, patch.object(migrate, "apply_packages") as apply, \
                patch.object(migrate, "finish_arch_phase") as finish:
            stock.side_effect = migrate.MigrationError("missing installed kernel")
            with self.assertRaisesRegex(migrate.MigrationError, "missing installed kernel"):
                migrate.migrate(self.state, False)
            self.assertEqual(self.marker.read_text(), "arch-installed\n")
            stock.side_effect = None
            stock.return_value = "7.4.0-arch1-1"
            migrate.migrate(self.state, True)
            finish.assert_not_called()
            migrate.migrate(self.state, False)
            finish.assert_called_once_with(esp, self.marker, BOOT_ID, installed, saved)
            installed["linux"] = "7.4.1-1"
            with patch.object(migrate, "run", side_effect=["1\n", "", ""]) as run:
                migrate.migrate(self.state, False)
            self.assertEqual(run.call_args_list, [
                call("vercmp", "7.4.1-1", "7.4.0-1"), call("pacman", "-Dk"), call("pacman", "-Qk", "--", "linux")
            ])
            self.assertEqual(finish.call_count, 2)
            fetch.assert_not_called()
            apply.assert_not_called()

    def test_confirmed_arch_uses_native_comparison_and_never_waives_integrity(self):
        installed = {key: ver for key, (_, ver) in CORE_PLAN.items()}
        record = migrate.record_transaction("arch", CORE_PLAN, {}, config="")
        newer = {"linux": "1:6.19.arch1-12", "pacman": "7.1.0-11"}
        with patch.object(migrate, "run") as run:
            with self.assertRaisesRegex(migrate.MigrationError, "Unconfirmed"):
                migrate.validate_completed_arch(record, newer)
            run.assert_not_called()
        migrate.mark_applied(record, installed)
        with patch.object(migrate, "run", side_effect=["1", "1", "", ""]) as run:
            migrate.validate_completed_arch(record, newer)
        self.assertEqual(run.call_args_list[-1], call("pacman", "-Qk", "--", "linux", "pacman"))
        for value in (None, "7.3.9-10", "invalid version"):
            with self.subTest(value=value), patch.object(migrate, "run", return_value="-1"):
                with self.assertRaisesRegex(migrate.MigrationError, "linux"):
                    migrate.validate_completed_arch(record, {**installed, "linux": value})
        for failure in (["1", "1"], ["1", "1", ""]):
            with patch.object(migrate, "run", side_effect=[*failure, migrate.MigrationError("corrupt")]):
                with self.assertRaisesRegex(migrate.MigrationError, "corrupt"):
                    migrate.validate_completed_arch(record, newer)
        self.assertEqual(migrate.read_transaction("arch"), record)

    def test_furrboot_not_made_default_if_menu_generation_failed(self):
        settings = self.state / "settings.conf"
        settings.write_text("KERNEL=linux-zen\n", encoding="utf-8")
        with patch.object(migrate, "FURROS_SETTINGS", settings), \
                patch.object(migrate, "run", side_effect=migrate.MigrationError("updater failed")):
            with self.assertRaisesRegex(migrate.MigrationError, "updater failed"):
                migrate.update_furrboot(self.state, make_default=True)
        self.assertEqual(settings.read_text(encoding="utf-8"), "KERNEL=linux-zen\n")

    def test_backup_cannot_be_reused_after_efi_archive_is_damaged(self):
        boot = self.state / "boot-recovery"
        boot.mkdir()
        (boot / "ready").write_text("complete\n", encoding="utf-8")
        for item in ("boot", "esp"):
            (boot / f"{item}.tar").write_bytes(b"fixture")
            (boot / f"{item}.sha256").write_text("a" * 64 + "  archive\n", encoding="utf-8")
        with patch.object(migrate, "run", return_value="a" * 64 + "  archive\n") as sha:
            migrate.verify_boot_backup(Path("/efi"))
            self.assertEqual(sha.call_count, 2)
            sha.side_effect = ["a" * 64 + "  archive\n", "b" * 64 + "  archive\n"]
            with self.assertRaisesRegex(migrate.MigrationError, "esp recovery archive checksum"):
                migrate.verify_boot_backup(Path("/efi"))

    def test_interrupted_branding_uses_backup_only_on_the_same_root(self):
        identity = self.state / "os-release.before"
        identity.write_text(release("1.0-beta.4.2"), encoding="utf-8")
        root = {"target": "/", "source": "/dev/vda2[/@]", "fstype": "btrfs", "uuid": "root-id", "partuuid": "part-id"}
        (self.state / "boot-scope.json").write_text(json.dumps({"root": migrate.filesystem_identity(root)}),
                                                   encoding="utf-8")
        read = Path.read_text

        def file_text(path, *args, **kwargs):
            return "ID=arch\n" if path.name == "os-release" else read(path, *args, **kwargs)

        with patch.object(Path, "read_text", file_text), patch.object(migrate, "mounted_filesystem", return_value=root):
            self.assertEqual(migrate.migration_identity(True), release("1.0-beta.4.2"))
            self.assertEqual(migrate.migration_identity(False), "ID=arch\n")
            root["uuid"] = "different-root"
            self.assertEqual(migrate.migration_identity(True), "ID=arch\n")


class PreflightTests(unittest.TestCase):
    def test_plan_rejects_empty_duplicate_and_unapproved_package_sources(self):
        self.assertEqual(migrate.parse_transaction("core/linux 7.4.0-1\ncore/pacman 7.1.0-2\n", {"core"}), CORE_PLAN)
        for text in ("", "cachyos/linux 7.4.0\n", "core/linux 7.4.0-1\nextra/linux 7.4.0-1", "malformed"):
            with self.subTest(text=text), self.assertRaises(migrate.MigrationError):
                migrate.parse_transaction(text, {"core", "extra"})

    def test_frozen_transaction_only_reads_pinned_databases_and_local_package_cache(self):
        with tempfile.TemporaryDirectory() as path:
            stage = Path(path)
            database = stage / "database"
            sync = database / "sync"
            sync.mkdir(parents=True)
            (sync / "core.db").write_bytes(b"checked-db")
            (sync / "core.db.sig").write_bytes(b"checked-signature")
            source = stage / "source.conf"
            config = "[options]\nArchitecture = auto\n[core]\nServer = https://official.invalid/$repo/os/$arch\n"
            source.write_text(config, encoding="utf-8")
            uri = (stage / "checked-sync/core").as_uri()

            def run(*cmd, **kwargs):
                if cmd[-1] == "SigLevel":
                    return "PackageRequired PackageTrustedOnly DatabaseOptional\n"
                if cmd[-1] == "Usage":
                    return "Sync Search Install Upgrade\n"
                if cmd[-1] == "--repo-list":
                    return "core\n"
                if cmd[-1] == "Server":
                    return uri + "\n"
                if cmd[-1] == "CacheServer":
                    return ""
                raise AssertionError(cmd)

            mask = os.umask(0o077)
            try:
                with patch.object(migrate, "run", side_effect=run):
                    pinned = migrate.frozen_transaction_config(config, source, database, stage, ["core"])
            finally:
                os.umask(mask)
            if os.name == "posix":
                for directory in (stage / "checked-sync", stage / "checked-sync/core"):
                    self.assertEqual(directory.stat().st_mode & 0o777, 0o711)
                self.assertEqual((stage / "checked-sync/core/core.db").stat().st_mode & 0o777, 0o644)
            content = pinned.read_text(encoding="utf-8")
            self.assertIn(f"Server = {uri}\n", content)
            self.assertNotIn("https:", content)
            self.assertEqual((stage / "checked-sync/core/core.db").read_bytes(), b"checked-db")
            self.assertEqual((stage / "checked-sync/core/core.db.sig").read_bytes(), b"checked-signature")
            with patch.object(migrate, "run") as executed:
                migrate.cache_transaction(source, database, stage, "-Suu", ["linux"])
                migrate.apply_packages(pinned, "-Syyuu", "linux", keyring=stage)
            prefetched, applied = [call.args for call in executed.call_args_list]
            self.assertIn("--downloadonly", prefetched)
            self.assertIn(str(database), prefetched)
            self.assertNotIn("--dbpath", applied)
            self.assertIn("--gpgdir", applied)
            self.assertIn(str(migrate.PACKAGE_CACHE), prefetched)
            self.assertIn(str(migrate.PACKAGE_CACHE), applied)

    def test_fstab_boot_mount_and_backup_identity_are_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            state = Path(directory)
            fstab = {"filesystems": [{"target": "/boot", "source": "/dev/vda2"}]}
            mounted = {"filesystems": [{"target": "/", "source": "/dev/vda3", "fstype": "btrfs",
                                        "uuid": "root-id", "partuuid": None, "options": "rw,relatime"}]}

            def run(*cmd):
                if "--fstab" in cmd:
                    return json.dumps(fstab)
                if "--target" in cmd:
                    return json.dumps(mounted)
                raise AssertionError(cmd)

            with patch.object(migrate, "STATE", state), patch.object(migrate, "run", side_effect=run):
                with self.assertRaisesRegex(migrate.MigrationError, "filesystem from /etc/fstab"):
                    migrate.verify_boot_scope(None)
                mounted["filesystems"][0].update(target="/boot", source="/dev/vda2", uuid="boot-id")
                migrate.verify_boot_scope(None, save=True)
                migrate.verify_boot_scope(None)
                mounted["filesystems"][0]["uuid"] = "different-id"
                with self.assertRaisesRegex(migrate.MigrationError, "changed since"):
                    migrate.verify_boot_scope(None)

    def test_signature_requires_a_trusted_fingerprint_and_no_failure_records(self):
        suffix = "2026-12-15 1765767840 0 4 0 22 8 00"
        signed = f"[GNUPG:] VALIDSIG {'B' * 40} {suffix} {FINGERPRINT}\n"
        with patch.object(migrate, "run", return_value=signed) as verify:
            migrate.verify(Path("keys"), FINGERPRINT, Path("furros.db"))
            self.assertIn("--assert-signer", verify.call_args.args)
            for status in (signed.replace(FINGERPRINT, "C" * 40), signed + "[GNUPG:] REVKEYSIG deadbeef\n", "[GNUPG:] "):
                verify.return_value = status
                with self.assertRaisesRegex(migrate.MigrationError, "invalid signature"):
                    migrate.verify(Path("keys"), FINGERPRINT, Path("furros.db"))


if __name__ == "__main__":
    unittest.main()
