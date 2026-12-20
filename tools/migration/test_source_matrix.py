"""Exercise source-version gates for the documented Arch migration chain."""

import os
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import migrate
import migrate_r4


class LegacySourceTests(unittest.TestCase):
    def test_legacy_sources_enter_the_4_3_migration(self):
        for version in ("1.0-beta.1", "1.0-beta.2", "1.0-beta.3", "1.0-beta.4",
                        "1.0-beta.1.0", "1.0-beta.2.0", "1.0-beta.3.0",
                        "1.0-beta.4.0", "1.0-beta.4.1", "1.0-beta.4.2"):
            with self.subTest(version=version):
                migrate.check_source_version(f'ID=furros\nVERSION_ID="{version}"\n', version)

    def test_reject_unknown_newer_and_conflicting_sources(self):
        for version in ("unknown", "1.0-beta.0.0", "1.0-beta.4.3", "1.0-beta.4.5", "1.0-beta.4.6"):
            with self.subTest(version=version), self.assertRaises(migrate.MigrationError):
                migrate.check_source_version("VERSION_ID=1.0-beta.4.2", version)


class R4SourceTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(
            migrate_r4, "Path", side_effect=lambda path: self.root / path.lstrip("/")
        ))
        self.os_release = self.root / "etc/os-release"
        self.build_version = self.root / "usr/share/furros/build-version"
        for file in (self.os_release, self.build_version):
            file.parent.mkdir(parents=True)
        self.package_version = "1.0.r202612010000-1"
        self.newer_package = ""
        self.check_output = self.enterContext(
            patch.object(migrate_r4.subprocess, "check_output", side_effect=self.package_query)
        )

    def package_query(self, command, **kwargs):
        if command == ["pacman", "-Q", *migrate_r4.BASE]:
            return "\n".join(
                f"{name} {self.package_version if name != self.newer_package else 'newer'}"
                for name in migrate_r4.BASE
            )
        self.assertEqual(command[0], "vercmp")
        self.assertEqual(command[2], migrate_r4.VERSION)
        return "1" if command[1] == "newer" else "0"

    def identify(self, version, *, distribution="furros", branded=None):
        self.os_release.write_text(f'ID={distribution}\nVERSION_ID="{version}"\n', encoding="utf-8")
        self.build_version.write_text(branded or version, encoding="utf-8")

    def test_supported_versions_and_idempotent_target(self):
        for version in ("1.0-beta.4.3", "1.0-beta.4.3.2", "1.0-beta.4.3.2.1"):
            with self.subTest(version=version):
                self.identify(version)
                self.assertEqual(migrate_r4.current(),
                                 (version, dict.fromkeys(migrate_r4.BASE, self.package_version)))

        self.package_version = migrate_r4.VERSION
        with patch.object(migrate_r4.os, "geteuid", return_value=0, create=True), \
                patch.dict(os.environ), patch("sys.argv", ["migrate_r4", "--check"]), \
                patch.object(migrate_r4, "fetch") as fetch, \
                patch.object(migrate_r4, "refresh_mirrors") as refresh:
            migrate_r4.main()
            fetch.assert_not_called()
            refresh.assert_called_once_with(migrate_r4.MIRRORLIST, True)

    def test_check_verifies_archive_for_each_source_without_installing(self):
        for version in ("1.0-beta.4.3", "1.0-beta.4.3.2"):
            with self.subTest(version=version):
                self.identify(version)
                with patch.object(migrate_r4.os, "geteuid", return_value=0, create=True), \
                        patch.dict(os.environ), patch("sys.argv", ["migrate_r4", "--check"]), \
                        patch.object(migrate_r4.shutil, "disk_usage",
                                     return_value=SimpleNamespace(free=3 * 1024**3)), \
                        patch.object(migrate_r4.tempfile, "TemporaryDirectory",
                                     return_value=tempfile.TemporaryDirectory(dir=self.root)), \
                        patch.object(migrate_r4, "fetch") as fetch, \
                        patch.object(migrate_r4, "prepare") as prepare, \
                        patch.object(migrate_r4, "refresh_mirrors") as refresh, \
                        patch.object(migrate_r4.subprocess, "run") as run:
                    migrate_r4.main()
                archive = fetch.call_args.args[0]
                self.assertEqual(archive.name, migrate_r4.ARCHIVE)
                prepare.assert_called_once_with(archive, archive.parent)
                refresh.assert_called_once_with(migrate_r4.MIRRORLIST, True)
                run.assert_not_called()

    def test_rejects_wrong_release_and_edition_before_querying_packages(self):
        for version, distribution, branded in (
            ("1.0-beta.4.2", "furros", None),
            ("1.0-beta.4.5", "furros", None),
            ("1.0-beta.4.3.2", "ubuntu", None),
            ("1.0-beta.4.3.2", "furros", "1.0-beta.4.3"),
        ):
            with self.subTest(version=version, distribution=distribution, branded=branded):
                self.identify(version, distribution=distribution, branded=branded)
                with self.assertRaises(RuntimeError):
                    migrate_r4.current()
        self.check_output.assert_not_called()

    def test_requires_completed_legacy_transition_and_refuses_downgrade(self):
        self.identify("1.0-beta.4.3")
        state = self.root / "var/lib/furros-migration/4.3"
        state.mkdir(parents=True)
        with self.assertRaisesRegex(RuntimeError, "перезагрузитесь"):
            migrate_r4.current()
        self.check_output.assert_not_called()

        (state / "guided-complete").touch()
        self.newer_package = "furros-branding"
        with self.assertRaisesRegex(RuntimeError, "furros-branding"):
            migrate_r4.current()
