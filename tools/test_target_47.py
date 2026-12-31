"""Prevent accidental mixing of the published 4.7 and the candidate inputs."""
import copy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import arch_build_inputs as arch
import arch_release as repository
import candidate_47 as candidate
import downloader_bundle as downloader
import target_47 as channel


class CandidateChannel(unittest.TestCase):
    def test_isolated_version_and_required_pins(self):
        self.assertEqual(candidate.VERSION, "1.0-beta5")
        self.assertEqual(repository.TAG, "v1.0-beta5")
        self.assertEqual(repository.MANIFEST.name, "arch-inputs-1.0-beta5.json")
        self.assertEqual(downloader.names(candidate.VERSION), list(candidate.IMAGES))
        for bad in ["4.7", "1.0-beta.4.7-rc2", "1.0-beta.5", "1.0-beta50", "1.0-beta.4.7-rc02", "1.0-beta5-local", "../beta5"]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                channel.label(bad)
        with tempfile.TemporaryDirectory() as work, patch.object(repository, "MANIFEST", Path(work) / "missing"):
            with patch.object(arch, "fetch") as fetch, self.assertRaises(FileNotFoundError):
                arch.prepare_47("lite", Path(work) / "out")
            fetch.assert_not_called()

    def test_reject_renamed_stable_repository(self):
        stable = channel.archived_inputs()
        self.assertEqual(stable["tag"], "v1.0-beta.4.7")
        with self.assertRaises(ValueError):
            repository.validate(stable)
        with self.assertRaisesRegex(ValueError, "revision"):
            repository.validate(dict(stable, tag=repository.TAG))
        with self.assertRaises(ValueError):
            downloader.entry(downloader.manifest(channel.STABLE), True, "", candidate.VERSION)

    def test_external_only_development_staging(self):
        def fake_unpack(source, stage, pins):
            for name in pins:
                (stage / name).touch()

        with tempfile.TemporaryDirectory() as work, patch.object(arch, "unpack", side_effect=fake_unpack):
            for edition in repository.EDITIONS:
                dest = Path(work) / edition
                with patch.object(arch, "fetch") as fetch:
                    arch.prepare_47(edition, dest, external_only=True)
                self.assertEqual(fetch.call_args.args[0], f"arch-{edition}-4.7.tar")
                names = {path.name for path in dest.iterdir()}
                packages = {n for n in names if n.endswith(".pkg.tar.zst")}
                self.assertEqual(names, packages | {p + ".sig" for p in packages})
                expected = repository.PLAYERS | set(repository.cachy.PACKAGES)
                if edition == "offline":
                    expected |= repository.DRIVERS
                self.assertEqual({repository.PACKAGE.fullmatch(n)[1] for n in packages}, expected)
                self.assertTrue(all(not name.startswith("furros") for name in names))

    def test_draft_programs_follow_channel(self):
        self.assertTrue(candidate.plan()["prerelease"])
        with patch.object(candidate, "PRERELEASE", False), patch.object(candidate, "LABEL", "4.7"):
            plan = candidate.plan()
            self.assertEqual(plan["migration"], "FurrOS-Migrate-to-4.7.sh")
            self.assertNotIn("-beta5-", plan["downloader_name"])

    def test_no_downgrade_to_old_downloader_catalog(self):
        stable = downloader.manifest(channel.STABLE)
        bad = copy.deepcopy(stable)
        bad["tag"] = repository.TAG
        with self.assertRaises(ValueError):
            downloader.entry(bad, True, "", repository.TARGET)
