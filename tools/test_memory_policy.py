"""Arch migration and clean install must agree on vendor policy."""

from configparser import ConfigParser
from pathlib import Path
import unittest

import staged_packages
import verify_release_payload as gate

ROOT = Path(__file__).resolve().parents[1]
VENDOR = ROOT / "packages/core"
BASE = "usr/lib/systemd/"


def options(unit, section):
    parser = ConfigParser(interpolation=None)
    parser.optionxform = str
    parser.read(VENDOR / BASE / f"{unit}.d/20-furros-oomd.conf", encoding="utf-8")
    return dict(parser[section])


class MemoryPolicy(unittest.TestCase):
    def test_core_owns_only_versioned_defaults(self):
        packages = staged_packages.manifests()
        files = {path.relative_to(VENDOR).as_posix() for path in VENDOR.rglob("*.conf")}
        self.assertEqual(files, set(gate.CORE_DEFAULTS))
        self.assertTrue(files <= set(gate.SPLIT_FILES))
        for path in files:
            self.assertTrue(path.startswith(BASE))
            self.assertEqual(staged_packages.owners_for(path, packages), [("furros-core", path)])
        self.assertFalse(any("etc/systemd/" in path and "oomd" in path
                             for package in packages.values() for path in package.paths))

    def test_same_cgroup_keeps_the_same_threshold_after_a_user_reload(self):
        # Both managers report the user's root cgroup (systemd #43174).
        policy = {"ManagedOOMMemoryPressure": "kill", "ManagedOOMMemoryPressureLimit": "50%"}
        self.assertEqual(options("system/user@.service", "Service"), policy)
        self.assertEqual(options("user/-.slice", "Slice"), policy)
        self.assertEqual(options("user/app.slice", "Slice"), policy)
        self.assertEqual(options("system/-.slice", "Slice"), {"ManagedOOMSwap": "kill"})
        self.assertEqual(options("user/session.slice", "Slice"), {"ManagedOOMPreference": "avoid"})

    def test_journal_reserves_space(self):
        parser = ConfigParser()
        parser.read(VENDOR / BASE / "journald.conf.d/20-furros.conf", encoding="utf-8")
        self.assertEqual(parser["Journal"]["SystemMaxUse"], "1G")
        self.assertEqual(parser["Journal"]["SystemKeepFree"], "2G")

    def test_release_gate_rejects_a_stale_live_default(self):
        for path in gate.CORE_DEFAULTS:
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "System default"):
                gate.verify_checkout({path: b"[Service]\n"}, ROOT)


if __name__ == "__main__":
    unittest.main()
