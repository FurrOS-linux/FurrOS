"""Verify independent package metadata, file ownership and upgrade revisions."""

from dataclasses import replace
import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

import staged_packages as staged


class StagedPackagesTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.definitions = staged.manifests()
        self.air = self.root / "airootfs"
        self.rows = [path for pkg in self.definitions.values() for path in pkg.paths if not path.endswith("*")]
        self.rows.append("usr/share/wallpapers/FurrOS_neon")
        for row in self.rows:
            path = self.air / row
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(row.encode())
        (self.air / "usr/local/bin/furros-control-center").write_bytes(b"ELF --center-system")
        (self.air / "usr/local/bin/furros-update").write_bytes(b"case $1 in\n--center-system) exit 0;;\nesac")
        self.write_rows(self.rows)

    def test_incompatible_center_update_pair_blocks_packaging(self):
        for component in ("furros-control-center", "furros-update"):
            name = "usr/local/bin/" + component
            self.write_rows([row for row in self.rows if row != name])
            with self.assertRaisesRegex(ValueError, "must include"):
                staged.split_files(self.air, self.definitions)
            self.write_rows(self.rows)
            path = self.air / name
            original = path.read_bytes()
            path.write_bytes(b"legacy")
            with self.assertRaisesRegex(ValueError, "Incompatible"):
                staged.split_files(self.air, self.definitions)
            path.write_bytes(original)

    def write_rows(self, rows):
        path = self.air / staged.FILE_LIST
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(f"/{row}\n" for row in rows), encoding="utf-8", newline="\n")

    def test_power_profiles_work_without_a_gtk_desktop(self):
        # Arch's powerprofilesctl imports gi, an optional dependency of the daemon.
        self.assertIn("python-gobject", self.definitions["furros-control-center"].dependencies)
        catalog = Path(__file__).resolve().parents[1] / "src/installer/ui/resources/catalog.json"
        base = json.loads(catalog.read_bytes())["base"]
        self.assertTrue({"python-gobject", "power-profiles-daemon"} <= set(base))

    def test_exact_package_ownership(self):
        groups = staged.split_files(self.air, self.definitions)
        self.assertIn("usr/local/bin/furros-control-center", groups["furros-control-center"])
        self.assertIn("usr/local/bin/furros-update", groups["furros-update"])
        self.assertIn("usr/share/furros/build-version", groups["furros-core"])
        self.assertIn("usr/local/bin/furros-lapa", groups["furros-control-center"])
        self.assertFalse(any(path.startswith("usr/local/bin/") for path in groups["furros-branding"]))
        self.assertEqual(groups["furros-desktop"], [])
        self.assertIn("usr/local/bin/furros-welcome", groups["furros-academy"])
        self.assertIn("usr/share/wallpapers/FurrOS_neon", groups["furros-wallpapers"])
        self.assertEqual(groups["furros-keyring"], [])
        self.assertEqual(groups["furros-mirrorlist"], [])
        self.assertCountEqual([path for paths in groups.values() for path in paths], self.rows)

    def test_independent_pkgrel_is_used_in_build_plan(self):
        manifests = self.root / "manifests"
        shutil.copytree(staged.MANIFEST_DIR, manifests)
        name = "furros-drivers"
        config = manifests / f"{name}.json"
        data = json.loads(config.read_text(encoding="utf-8"))
        data["pkgrel"] += 1
        config.write_text(json.dumps(data), encoding="utf-8")
        new = staged.manifests(manifests)
        self.assertEqual(new[name].pkgrel, self.definitions[name].pkgrel + 1)
        self.assertTrue(all(new[key] == self.definitions[key] for key in new if key != name))
        plan = self.root / "plan"
        staged.prepare(self.air, plan, new)
        metadata = (plan / name / "metadata").read_text(encoding="utf-8").splitlines()
        self.assertEqual(metadata[:2], [new[name].pkgver, str(new[name].pkgrel)])
        paths = (plan / name / "paths").read_text(encoding="utf-8").splitlines()
        self.assertEqual(paths, list(new[name].paths))

    def test_excludes_path_traversal_and_repository_inputs(self):
        for invalid, problem in (
            ("usr/share/furros/../../../windows", "Invalid staged package path"),
            ("usr/share/furros/repo", "Repository inputs cannot be packaged"),
            ("usr/share/furros/files.list", "Repository inputs cannot be packaged"),
            ("usr/share/furros/pkgs/new-package", "Repository inputs cannot be packaged"),
        ):
            with self.subTest(path=invalid):
                self.write_rows([*self.rows, invalid])
                with self.assertRaisesRegex(ValueError, problem):
                    staged.split_files(self.air, self.definitions)

    def test_rejects_duplicate_and_overlapping_payloads(self):
        for extra, error in (("usr/lib/furros/drivers", "Duplicate"), ("usr/lib/furros", "Overlapping")):
            with self.subTest(path=extra):
                self.write_rows([*self.rows, extra])
                with self.assertRaisesRegex(ValueError, error):
                    staged.split_files(self.air, self.definitions)
        defs = dict(self.definitions)
        academy = defs["furros-academy"]
        defs[academy.name] = replace(academy, paths=(*academy.paths, "usr/lib/furros/drivers"))
        self.write_rows(self.rows)
        with self.assertRaisesRegex(ValueError, "Multiple staged package rules"):
            staged.split_files(self.air, defs)

    def test_missing_owned_path_does_not_fall_back_to_branding(self):
        bad = "usr/lib/furros/drivers"
        self.write_rows([path for path in self.rows if path != bad])
        with self.assertRaisesRegex(ValueError, "furros-drivers requires"):
            staged.split_files(self.air, self.definitions)
        self.write_rows(self.rows)
        (self.air / bad).unlink()
        with self.assertRaisesRegex(ValueError, "Missing staged package path"):
            staged.split_files(self.air, self.definitions)

    def test_unclaimed_files_block_the_build(self):
        new = "usr/share/furros/misplaced"
        (self.air / new).touch()
        self.write_rows([*self.rows, new])
        with self.assertRaisesRegex(ValueError, "Unowned staged paths"):
            staged.split_files(self.air, self.definitions)

    def test_cycle_and_gui_leak(self):
        for name, dependency, reason in (
            ("furros-core", "furros-update", "Circular"),
            ("furros-core", "furros-staya", "terminal updater"),
            ("furros-staya", "furros-desktop", "Invalid staged dependency"),
        ):
            graph = dict(self.definitions)
            graph[name] = replace(graph[name], dependencies=(dependency,))
            with self.assertRaisesRegex(ValueError, reason):
                staged.check_dependencies(graph)

    def test_revision_requires_identical_bytes_or_newer_version(self):
        previous, candidate = self.root / "old.pkg", self.root / "new.pkg"
        previous.write_bytes(b"old payload")
        candidate.write_bytes(b"new payload")

        def verify(new_version, comparator):
            with patch.object(staged, "archives", side_effect=[
                {"furros-drivers": ("1.0.r202612150306-1", previous)},
                {"furros-drivers": (new_version, candidate)},
            ]), patch.object(staged.subprocess, "check_output", return_value=f"{comparator}\n"):
                staged.verify_revisions(self.root, self.root)

        with self.assertRaisesRegex(ValueError, "reuses 1.0.r202612150306-1"):
            verify("1.0.r202612150306-1", 0)
        with self.assertRaisesRegex(ValueError, "downgrade"):
            verify("1.0.r202612130000-2", -1)
        verify("1.0.r202612150306-2", 1)
        candidate.write_bytes(previous.read_bytes())
        verify("1.0.r202612150306-1", 0)


if __name__ == "__main__":
    unittest.main()
