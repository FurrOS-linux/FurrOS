import sys
import tempfile
import unittest
from types import SimpleNamespace
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/installer"))
import backend


class PackagePreflightTests(unittest.TestCase):
    def test_old_furros_kernel_plan_uses_standard_arch_kernel(self):
        plan = dict(mode="whole", disk="/dev/sda", username="tester", password="test-value",
                    kernel="linux-furros", offline=True, desktop="xfce", apps=[])
        with patch.object(backend, "DRY", True):
            backend.validate_plan(plan)
        self.assertEqual(plan["kernel"], "linux")
        self.assertEqual(backend.catalog.KERNEL_IDS, {"linux", "linux-zen", "linux-lts"})

    def test_selected_bundles_are_checked_together_before_partitioning(self):
        plan = {"apps": ["office", "media"]}
        bundles = [{"id": name, "name": name, "packages": [name]} for name in plan["apps"]]

        def pacman(command, **kwargs):
            if "-Slq" in command:
                return "linux\noffice\nmedia"
            if "office" in command and "media" in command:
                raise backend.InstallError("Conflicting packages")
            return ""

        with (patch.object(backend.catalog, "APP_BUNDLES", bundles),
              patch.object(backend, "packages_for", return_value=["linux"]),
              patch.object(backend, "app_bundle_packages", side_effect=lambda plan, bundle: bundle["packages"]),
              patch.object(backend, "check_additional_packages", side_effect=lambda plan, targets, check: targets),
              patch.object(backend, "run", side_effect=pacman)):
            backend.resolve_package_plan(plan, ["pacman"])
        self.assertEqual(plan["apps"], ["office"])
        self.assertEqual(plan["_base_packages"], ["linux", "office"])
        self.assertLess(backend.STEPS.index(backend.check_package_plan), backend.STEPS.index(backend.partition))
        self.assertLess(backend.STEPS.index(backend.prefetch_base_packages), backend.STEPS.index(backend.partition))

    def test_prefetch_checks_the_complete_selected_transaction(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            snapshot = root / "snapshot"
            snapshot.mkdir()
            plan = {"_work": root, "_base_packages": ["linux", "firefox"], "apps": ["browser-firefox"]}
            cache = root / "cache"
            stat = Path.stat

            def cache_stat(path, **kwargs):
                actual = stat(path, **kwargs)
                return SimpleNamespace(st_uid=0, st_mode=actual.st_mode) if path == cache else actual

            with (patch.object(Path, "stat", cache_stat),
                  patch.object(backend, "PACMAN_SYNC", snapshot),
                  patch.object(backend, "PACKAGE_CACHE", cache),
                  patch.object(backend, "prepare_package_cache"),
                  patch.object(backend, "check_package_cache_space", return_value=True),
                  patch.object(backend, "package_progress"),
                  patch.object(backend, "run_package_download") as download,
                  patch.object(backend, "verify_package_cache") as verify,
                  patch.object(backend, "run")):
                backend.prefetch_base_packages(plan)
            self.assertEqual(download.call_args.args[0][-2:], ["linux", "firefox"])
            self.assertEqual(verify.call_args.args[1], ["linux", "firefox"])
            self.assertTrue(plan["_package_config"].is_file())

    def test_insufficient_live_cache_checks_every_package_before_partitioning(self):
        plan = {}
        cache = Path("/tmp")
        targets = ["linux", "firefox"]
        with (patch.object(backend, "pending_package_bytes", return_value=200 * 1024**2),
              patch.object(backend.shutil, "disk_usage", return_value=SimpleNamespace(free=128 * 1024**2)),
              patch.object(backend, "verify_package_availability") as verify):
            self.assertFalse(backend.check_package_cache_space(plan, ["pacman"], targets, cache, None))
        verify.assert_called_once_with(["pacman"], targets, cache)
        self.assertTrue(plan["_download_on_target"])

    def test_missing_package_blocks_the_low_cache_fallback(self):
        plan = {}
        with (patch.object(backend, "pending_package_bytes", return_value=200 * 1024**2),
              patch.object(backend.shutil, "disk_usage", return_value=SimpleNamespace(free=128 * 1024**2)),
              patch.object(backend, "verify_package_availability", side_effect=backend.InstallError("Missing package"))):
            with self.assertRaisesRegex(backend.InstallError, "Missing package"):
                backend.check_package_cache_space(plan, ["pacman"], ["linux"], Path("/tmp"), None)
        self.assertNotIn("_download_on_target", plan)


if __name__ == "__main__":
    unittest.main()
