import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import center


class FurrBootSettingsTests(unittest.TestCase):
    def setUp(self):
        self.vars = Path(self.enterContext(tempfile.TemporaryDirectory()))

    def publish(self, name, value):
        (self.vars / f"{name}-{center.LOADER_GUID}").write_bytes(
            b"\x06\0\0\0" + (value + "\0").encode("utf-16-le")
        )

    def test_only_a_running_furrboot_makes_settings_available(self):
        self.assertIsNone(center.furrboot_choices(self.vars))
        self.publish("LoaderInfo", "systemd-boot 258")
        self.publish("LoaderEntries", "furros.conf\0auto-windows")
        self.assertIsNone(center.furrboot_choices(self.vars))
        self.publish("LoaderInfo", "FurrBoot 1.0")
        self.assertEqual(center.furrboot_choices(self.vars),
                         {"": "boot_reset", "furros.conf": "FurrOS", "auto-windows": "Windows"})

    def test_default_and_timeout_only_use_supported_values(self):
        self.publish("LoaderInfo", "FurrBoot 1.0")
        self.publish("LoaderEntries", "furros.conf\0rescue.conf")
        self.assertEqual(center.furrboot_command("default", "furros.conf", self.vars),
                         [center.BOOTCTL, "set-default", "furros.conf"])
        self.assertEqual(center.furrboot_command("timeout", "20", self.vars),
                         [center.BOOTCTL, "set-timeout", "20"])
        self.assertEqual(center.furrboot_command("timeout", "", self.vars),
                         [center.BOOTCTL, "set-timeout", ""])
        for field, value in (("default", "auto-windows"), ("default", "rescue.conf"),
                             ("default", "*"), ("timeout", "0"), ("install", "")):
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                center.furrboot_command(field, value, self.vars)


class ReadinessTests(unittest.TestCase):
    def setUp(self):
        self.release = {"ID": "furros", "ID_LIKE": "arch", "VERSION_ID": "1.0-beta.4.5"}
        self.fingerprint = "a" * 40
        self.local = {
            "/proc/cmdline": "quiet",
            "/usr/share/pacman/keyrings/furros-trusted": f"{self.fingerprint}:4:\n",
            "/usr/share/furros/revoked-signers": "b" * 40 + "\n",
        }
        self.responses = {
            ("--repo-list",): "core\nextra\nfurros",
            ("--repo", "furros", "Server"): "https://furros.xyz/repo/1.0-beta.4.5/x86_64",
            ("--repo", "furros", "SigLevel"): (
                "PackageRequired\nPackageTrustedOnly\nDatabaseRequired\nDatabaseTrustedOnly"
            ),
        }
        self.getuid = self.enterContext(patch.object(center.os, "geteuid", return_value=1000, create=True))
        self.enterContext(patch.object(center.os, "access", return_value=True))
        self.enterContext(patch.object(center.platform, "freedesktop_os_release", return_value=self.release))
        self.command = self.enterContext(patch.object(
            center, "run", side_effect=lambda program, *args: self.responses[args]
        ))
        self.paths = self.enterContext(patch.object(center, "Path"))
        self.paths.side_effect = self.path

    def path(self, name):
        return Mock(
            is_dir=Mock(return_value=name == "/run/archiso" and name in self.local),
            is_file=Mock(return_value=name in self.local),
            read_text=Mock(side_effect=lambda: self.local[name])
        )

    def test_temporary_boot_detected_before_package_operations(self):
        self.local["/proc/cmdline"] = "quiet systemd.volatile=overlay splash"
        self.assertEqual(center.readiness(), "snapshot")
        self.command.assert_not_called()

    def test_arch_current_signed_channel(self):
        self.assertEqual(center.readiness(), "arch")

    def test_r4_stable_channel(self):
        self.release["VERSION_ID"] = "1.0-beta.4.3.2.1"
        self.responses["--repo", "furros", "Server"] = "https://furros.xyz/repo/x86_64"
        self.assertEqual(center.readiness(), "arch")

    def test_ubuntu_does_not_consult_pacman(self):
        self.release.update(ID_LIKE="ubuntu debian", VERSION_ID="26.04")
        self.assertEqual(center.readiness(), "ubuntu")
        self.command.assert_not_called()

    def test_live_refused_before_package_operations(self):
        for marker in ("/run/archiso", "/usr/share/furros/ubuntu-live"):
            with self.subTest(marker=marker):
                self.local[marker] = ""
                self.assertEqual(center.readiness(), "live")
                del self.local[marker]
        self.command.assert_not_called()

    def test_root_refused_before_package_operations(self):
        self.getuid.return_value = 0
        self.assertEqual(center.readiness(), "root")
        self.command.assert_not_called()

    def test_legacy_and_revoked_configuration_requires_migration_review(self):
        for version in ("1.0-beta.3", "1.0-beta.4.2", "1.0-beta.4.3", "1.0-beta.4.3.2"):
            with self.subTest(version=version):
                self.release["VERSION_ID"] = version
                self.assertEqual(center.readiness(), "migration")
        self.release["VERSION_ID"] = "1.0-beta.4.3.2.1"
        self.local["/usr/share/furros/revoked-signers"] = self.fingerprint.upper() + "\n"
        self.assertEqual(center.readiness(), "migration")

    def test_known_stale_mirror_requires_migration_review(self):
        self.responses["--repo", "furros", "Server"] = (
            "https://furros.ru/repo/1.0-beta.4.3/x86_64\n"
            "https://furros.xyz/repo/x86_64"
        )
        self.assertEqual(center.readiness(), "migration")

    def test_missing_repository_and_optional_signatures_refused(self):
        self.responses["--repo-list",] = "core\nextra"
        self.assertEqual(center.readiness(), "no_repo")
        self.responses["--repo-list",] += "\nfurros"
        self.responses["--repo", "furros", "SigLevel"] = "PackageRequired\nDatabaseOptional"
        self.assertEqual(center.readiness(), "signatures")

    def test_unreadable_configuration_refused(self):
        self.command.side_effect = OSError
        self.assertEqual(center.readiness(), "unknown")


class TerminalTests(unittest.TestCase):
    def test_terminal_rechecks_and_blocks_stale_configuration(self):
        with patch.object(center.sys.stdin, "isatty", return_value=True), patch.object(
            center, "readiness", return_value="migration"
        ), patch("builtins.input"), patch("builtins.print"), patch.object(
            center.subprocess, "run"
        ) as updater:
            self.assertEqual(center.terminal_update(), 1)
            updater.assert_not_called()

    def test_uses_fixed_program_and_command(self):
        with patch.dict(os.environ, {"TERMINAL": "sh -c"}), patch.object(
            center.os, "access", side_effect=lambda path, _: path == "/usr/bin/konsole"
        ):
            self.assertEqual(
                center.terminal_command(), ["/usr/bin/konsole", "-e", center.CENTER, "--terminal"]
            )


class SnapshotTests(unittest.TestCase):
    def test_prefers_installed_desktop_entry(self):
        with patch.object(center.os, "access", return_value=True), patch.object(
            center, "Path"
        ) as path:
            path.return_value.is_file.return_value = True
            self.assertEqual(center.snapshot_command(), (
                "snapshot_manager", ["/usr/bin/gio", "launch", center.BTRFS_ASSISTANT]
            ))

    def test_falls_back_to_snapper_list(self):
        with (
            patch.object(center.os, "access", side_effect=lambda path, _: path == center.SNAPPER),
            patch.object(center, "terminal_command", return_value=["terminal", "--snapshots"]) as terminal,
        ):
            self.assertEqual(center.snapshot_command(), ("list_snapshots", ["terminal", "--snapshots"]))
            terminal.assert_called_once_with("--snapshots")

    def test_absence_returns_no_action(self):
        with patch.object(center.os, "access", return_value=False):
            self.assertIsNone(center.snapshot_command())


if __name__ == "__main__":
    unittest.main()
