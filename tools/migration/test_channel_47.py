#!/usr/bin/env python3
"""Bootstrapping tests, no network and no privileged operations."""
import contextlib
import hashlib
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import channel_47 as migration


def index(version=migration.channel.SPLIT_FLOOR):
    return {name: {"%NAME%": name, "%ARCH%": "any", "%VERSION%": version,
                   "%FILENAME%": f"{name}-{version}-any.pkg.tar.zst", "%SHA256SUM%": "b" * 64}
            for name in migration.channel.SPLIT_PACKAGES}


class Routing(unittest.TestCase):
    def test_package_inventory_tracks_nvidia_legacy(self):
        rows = ["furros-core 2", "nvidia-580xx-utils 580.196.11-1", "bash 5",
                "nvidia-580xx-utils-backup 1", "nvidia-580xx-utils", "nvidia-utils 600"]
        with patch.object(migration.old, "lines", return_value=rows):
            self.assertEqual(migration.local_packages(), {
                "furros-core": "2", "nvidia-580xx-utils": "580.196.11-1",
            })

    def test_snapshot_refused_before_lock_or_changes(self):
        with patch.object(Path, "read_text", return_value="quiet systemd.volatile=overlay private"), \
                patch.object(migration, "migrate") as migrate:
            for args in ([], ["--check"]):
                with self.assertRaisesRegex((ValueError, RuntimeError), "Временный снимок"):
                    migration.main(args)
            migrate.assert_not_called()

    def arch(self, version, journal=False, done=False):
        return migration.route(f"ID=furros\nID_LIKE=arch\nVERSION_ID=1.0-beta.{version}", journal, done)

    def test_all_early_releases(self):
        with patch.object(migration.old, "early_native", return_value=False):
            for version in ("1", "1.1", "2", "3", "4", "4.1", "4.2"):
                with self.subTest(version=version):
                    self.assertEqual(self.arch(version), "legacy")
            self.assertEqual(migration.route("ID=arch", True, False), "legacy")

    def test_managed_releases_skip_retired_r4(self):
        with patch.object(migration.old, "early_native", return_value=True):
            for version in ("4.2", "4.3", "4.3.2", "4.3.2.1", "4.5", "4.6"):
                with self.subTest(version=version):
                    self.assertEqual(self.arch(version), "arch")
            self.assertEqual(self.arch("4.3", True, False), "legacy")
            self.assertEqual(self.arch("4.3", True, True), "arch")
            self.assertEqual(self.arch("4.7"), "current")

    def test_unmanaged_and_unknown(self):
        with patch.object(migration.old, "early_native", return_value=False):
            with self.assertRaises(RuntimeError):
                self.arch("4.3.2")
        with self.assertRaises(SystemExit):
            self.arch("4.8")
        with self.assertRaises(ValueError):
            migration.route("ID=furros\nID_LIKE=ubuntu\nVERSION_ID=26.04", False, False)

    def test_no_live_or_unknown_argument(self):
        with self.assertRaises(RuntimeError):
            migration.main(["--force"])


class Repository(unittest.TestCase):
    def test_complete(self):
        data = index()
        assets = {entry["%FILENAME%"] + ext for entry in data.values() for ext in ("", ".sig")}
        self.assertEqual(migration.channel.require_split(data, assets), data["furros-core"])
        assets.remove(data["furros-report"]["%FILENAME%"] + ".sig")
        with self.assertRaises(ValueError):
            migration.channel.require_split(data, assets)

    def test_missing_package(self):
        for name in index():
            data = index()
            del data[name]
            with self.subTest(name=name), self.assertRaises(ValueError):
                migration.channel.require_split(data)

    def test_no_unsafe_path_or_unsigned_metadata(self):
        for field, value in (("%SHA256SUM%", ""), ("%ARCH%", "aarch64"), ("%FILENAME%", "../x.pkg.tar.zst")):
            data = index()
            data["furros-core"][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                migration.channel.require_split(data)

    def test_duplicate_description(self):
        text = "%FILENAME%\nf\n\n%NAME%\nfurros-core\n\n"
        for duplicate in (text + text, text + "%NAME%\nfurros-core\n\n"):
            with self.assertRaises(ValueError):
                migration.channel.index_descriptions(duplicate)

    def test_invalid_signature_stops_before_archive(self):
        with tempfile.TemporaryDirectory() as work, patch.object(migration.old, "fetch") as fetch, \
                patch.object(migration.old, "verify", side_effect=RuntimeError("signature")):
            with self.assertRaisesRegex(RuntimeError, "signature"):
                migration.verify_target(migration.URLS[0], Path(work), {})
            self.assertEqual(fetch.call_count, 2)

    def test_real_signed_index_and_core_required(self):
        data = index()
        content = b"core"
        data["furros-core"]["%SHA256SUM%"] = hashlib.sha256(content).hexdigest()

        def fetch(url, dest, **_):
            dest.write_bytes(content)

        with tempfile.TemporaryDirectory() as work, patch.object(migration.old, "fetch", fetch), \
                patch.object(migration.old, "verify") as verify, patch.object(subprocess, "check_output"), \
                patch.object(migration.channel, "index_descriptions", return_value=data), \
                patch.object(migration.old, "lines", return_value=[migration.TARGET]) as lines:
            target = Path(work)
            migration.verify_target(migration.URLS[0], target, {})
            self.assertEqual(verify.call_count, 2)
            lines.return_value = ["1.0-beta.4.6"]
            with self.assertRaisesRegex(RuntimeError, "другая версия"):
                migration.verify_target(migration.URLS[0], target, {})
            data["furros-core"]["%SHA256SUM%"] = "0" * 64
            with self.assertRaisesRegex(RuntimeError, "Хеш"):
                migration.verify_target(migration.URLS[0], target, {})

    def test_backup_is_retained_and_repeatable(self):
        with tempfile.TemporaryDirectory() as work, patch.object(migration.channel, "activate"), \
                patch.object(migration.old, "expire"), \
                patch.object(migration.old, "ARCH_LIST", Path(work) / "list"), \
                patch.object(migration.channel, "source_data", return_value={Path(work)/"list": b"new"}):
            path = Path(work) / "list"
            backup = Path(work) / "list.before-47"
            before = {path: b"original"}
            after = migration.connect(before, migration.URLS[0])
            self.assertEqual(backup.read_bytes(), before[path])
            migration.connect(after, migration.URLS[0])
            self.assertEqual(backup.read_bytes(), before[path])
            with self.assertRaises(RuntimeError):
                migration.connect({path: b"custom"}, migration.URLS[0])


class Transaction(unittest.TestCase):
    def test_completed_install_requires_effective_pacman_trust(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            brand, trust, cert, updater = [folder / p for p in ("brand", "trust", "cert", "updater")]
            brand.write_text(migration.TARGET)
            trust.write_text(f"{migration.old.SIGNER}:4:\n")
            cert.write_text("test")
            updater.write_text("test")
            updater.chmod(0o755)
            with patch.object(migration.old, "BRAND", brand), patch.object(migration.old, "ARCH_TRUST", trust), \
                    patch.object(migration.old, "ARCH_KEY", cert), patch.object(migration, "UPDATER", updater), \
                    patch.object(migration, "OWNERS", {updater: "furros-update"}), \
                    patch.object(migration.old, "lines", return_value=["furros-update"]), \
                    patch.object(migration.subprocess, "run") as verify:
                verify.return_value.returncode = 1
                with self.assertRaisesRegex(RuntimeError, "verify-keys"):
                    migration.verified_install(migration.TARGET, {"furros-update": "1"})
                verify.assert_called_once_with(["/usr/bin/python3", "-I", str(migration.HERE / "update_keys.py")])
                verify.return_value.returncode = 0
                migration.verified_install(migration.TARGET, {"furros-update": "1"})

    def test_failed_post_install_check_does_not_finish_transition(self):
        with tempfile.TemporaryDirectory() as work, patch.object(migration, "STATE", Path(work)), \
                patch.object(migration, "PENDING", Path(work) / "pending"), \
                patch.object(migration, "sources", return_value=([], "before")), \
                patch.object(migration, "local_packages", return_value={}), \
                patch.object(migration.old, "installed", return_value="4.6"), \
                patch.object(migration.old, "package_state", side_effect=[["old"], ["new"]]), \
                patch.object(migration.old, "release", return_value={"VERSION_ID": migration.TARGET}), \
                patch.object(migration.old, "OS_RELEASE", Path(__file__)), \
                patch.object(migration, "connect", return_value="after"), \
                patch.object(migration.channel, "managed_arch", return_value=([], "after")), \
                patch.object(migration.channel, "activate") as restore, patch.object(migration, "run_updater"), \
                patch.object(migration, "verified_install", side_effect=RuntimeError("keyring")), \
                contextlib.redirect_stderr(io.StringIO()), contextlib.redirect_stdout(io.StringIO()) as output:
            with self.assertRaisesRegex(RuntimeError, "keyring"):
                migration.apply_locked("before", "4.6", {}, migration.URLS[0], 5)
            self.assertTrue(migration.PENDING.is_file())
            self.assertNotIn("Установлена", output.getvalue())
            restore.assert_not_called()

    def test_only_restore_when_package_set_unchanged(self):
        for changed in (False, True):
            with self.subTest(changed=changed), tempfile.TemporaryDirectory() as work, \
                    patch.object(migration, "STATE", Path(work)), patch.object(migration, "PENDING", Path(work)/"flag"), \
                    patch.object(migration, "sources", return_value=([], "before")), \
                    patch.object(migration, "local_packages", return_value={}), \
                    patch.object(migration.old, "installed", return_value="4.6"), \
                    patch.object(migration.old, "package_state", side_effect=[["old"], ["new" if changed else "old"]]), \
                    patch.object(migration, "connect", return_value="after"), \
                    patch.object(migration.channel, "managed_arch", return_value=([], "after")), \
                    patch.object(migration.channel, "activate") as restore, \
                    patch.object(migration, "run_updater", side_effect=RuntimeError("stop")), \
                    contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaisesRegex(RuntimeError, "stop"):
                    migration.apply_locked("before", "4.6", {}, migration.URLS[0], 5)
                self.assertEqual(migration.PENDING.exists(), changed)
                self.assertEqual(restore.called, not changed)


if __name__ == "__main__":
    unittest.main()
