from pathlib import Path
import copy
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.append(str(Path(__file__).resolve().parents[3] / "tools"))
import downloader_bundle as bundle
import furros_dl_core as core
import furros_dl_preview as preview
import furros_dl_live as live


class ArchCandidateTests(unittest.TestCase):
    def setUp(self):
        self.candidate = {"tag": "v" + bundle.STABLE}
        self.assets = []
        self.parts, self.pins, self.hashes = {}, {}, {}
        for i, name in enumerate(bundle.names(bundle.STABLE)):
            length = (i + 2) * bundle.PART
            sha = str(i) * 64
            hashes = [str(n + 2) * 64 for n in range(i + 2)]
            self.candidate[name] = dict(length=length, sha256=sha, parts=hashes,
                                        samples=[[k, sha] for k in (32768, length // 3, 2 * length // 3)])
            self.parts[name] = (length, hashes)
            self.pins[length] = (sha, "arch")
            self.hashes[name] = sha
            for n in range(i + 3):
                filename = name + (f".part{n}" if n else ".sha256")
                self.assets.append(dict(name=filename, size=bundle.PART if n else 80,
                                        browser_download_url=f"https://github.com/{core.REPO}/releases/download/v{bundle.STABLE}/" + filename, state="uploaded"))
        self.release = dict(tag_name=self.candidate["tag"], draft=False, prerelease=False, assets=self.assets)
        self.enterContext(patch.object(preview, "ARCH_PREVIEW_PARTS", self.parts))
        self.enterContext(patch.object(core, "BUNDLED_HASHES", self.hashes))
        self.enterContext(patch.object(live, "PINS", self.pins))

    def test_rc2_executable_cannot_switch_to_stable(self):
        rc = "1.0-beta.4.7-rc2"
        def rename(value):
            if isinstance(value, dict):
                return {rename(k): rename(v) for k, v in value.items()}
            if isinstance(value, list):
                return [rename(v) for v in value]
            if isinstance(value, str):
                return value.replace(bundle.STABLE, rc)
            return value
        release = dict(rename(self.release), prerelease=True)
        with self.assertRaises(core.DLError):
            preview.select_release(rc, release)
        source = bundle.entry(rename(self.candidate), True, "", rc)
        with patch.object(preview, "ARCH_PREVIEW_VERSION"), patch.object(live, "DIRECT"), \
                patch.dict(sys.modules, {"furros_downloader_gui": type("Gui", (), {"public_entry": None})}):
            exec(compile(source, "<bundle>", "exec"), {"__name__": "bundle"})
            self.assertEqual(preview.bundled_channels(), {"preview": rc})
            build = preview.select_release(rc, release)
            self.assertEqual(build.tag, "v" + rc)
            self.assertEqual(build.select_variant(True)._sha, "1" * 64)
            for changed in (dict(release, prerelease=False), dict(release, draft=True), self.release):
                with self.assertRaises(core.DLError):
                    preview.select_release(rc, changed)
            with self.assertRaises(core.DLError):
                preview.select_release(bundle.STABLE, self.release)

    def test_arch_pair_does_not_require_ubuntu(self):
        self.assertEqual(preview.bundled_channels(), {"stable": bundle.STABLE})
        build = preview.select_release(bundle.STABLE, self.release)
        self.assertIsNone(build.ubuntu)
        self.assertEqual(build._sha, "0" * 64)
        self.assertEqual(build.select_variant(True)._sha, "1" * 64)
        self.assertEqual(build.assets[build.pieces[0]]["digest"], "sha256:" + "2" * 64)
        self.assertTrue(build.whole_mirrors)

    def test_reject_draft_incomplete_mismatch_and_unpinned(self):
        for changes in ({"draft": True}, {"prerelease": True}, {"assets": self.assets[:-1]}):
            with self.assertRaises(core.DLError):
                preview.select_release(bundle.STABLE, dict(self.release, **changes))
        with patch.dict(self.assets[1], digest="sha256:" + "b" * 64):
            with self.assertRaises(core.DLError):
                preview.select_release(bundle.STABLE, self.release)
        self.hashes.pop(next(iter(self.hashes)))
        self.assertEqual(preview.bundled_channels(), {"stable": bundle.STABLE})
        with self.assertRaises(core.DLError):
            preview.select_release(bundle.STABLE, self.release)

    def test_cannot_select_old_parts_or_wrong_tag(self):
        for url in ("https://github.com/other", self.assets[1]["browser_download_url"].replace(".part1", ".preview.part1")):
            with patch.dict(self.assets[1], browser_download_url=url), self.assertRaises(core.DLError):
                preview.select_release(bundle.STABLE, self.release)

    def test_fallback_requires_confirmed_public_pair(self):
        with patch.object(core, "mirror_checksum_matches", return_value=True), \
                patch.object(core, "_request", side_effect=OSError):
            self.assertEqual(preview._confirmed_index(bundle.STABLE).tag, self.candidate["tag"])
        with patch.object(core, "mirror_checksum_matches", return_value=False), \
                patch.object(core, "_request", side_effect=OSError):
            self.assertIsNone(preview._confirmed_index(bundle.STABLE))

    def test_bundle_requires_exact_names_and_disjoint_sizes(self):
        for combined in (True, False):
            generated = bundle.entry(self.candidate, combined, "")
            compile(generated, "<entry>", "exec")
            self.assertNotIn("1.0-beta.4.6", generated)
            self.assertNotIn("ubuntu", generated)
            self.assertIn("furros_dl_preview.ARCH_PREVIEW_PARTS", generated)
        for key, value in (("tag", "v4.6"), ("extra", {})):
            with self.assertRaises(ValueError):
                bundle.entry(dict(self.candidate, **{key: value}), True, "")
        a, b = bundle.names(bundle.STABLE)
        for key, value in (("sha256", "z" * 64), ("parts", []), ("samples", [])):
            data = copy.deepcopy(self.candidate)
            data[a][key] = value
            with self.assertRaises(ValueError):
                bundle.entry(data, True, "")
        self.candidate[b] = self.candidate[a]
        with self.assertRaises(ValueError):
            bundle.entry(self.candidate, True, "")

    def test_bad_image_fields_are_rejected(self):
        for value in (None, {}, {"length": 1}, [("length", 1)]):
            copy = self.candidate.copy()
            copy[bundle.names(bundle.STABLE)[0]] = value
            with self.assertRaisesRegex(ValueError, "image fields"):
                bundle.validate(copy, bundle.STABLE)

    def test_release_requires_one_reviewed_manifest(self):
        with patch.object(Path, "is_file", return_value=False):
            with self.assertRaisesRegex(ValueError, "stage_arch_47"):
                bundle.manifest(bundle.STABLE)
        with patch.object(Path, "is_file", return_value=True), patch.object(
            Path, "read_text", return_value='{"tag": "old", "tag": "new"}'
        ):
            with self.assertRaisesRegex(ValueError, "Duplicate"):
                bundle.manifest(bundle.STABLE)
