import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_preview as preview


class UbuntuPreviewTests(unittest.TestCase):
    def setUp(self):
        self.version = "1.0-beta.4.5"
        assets = []
        for base in ("furros", "furros-offline", "furros-ubuntu"):
            suffixes = (".ubuntu.sha256", ".ubuntu.part1-of-2", ".ubuntu.part2-of-2") if base == "furros-ubuntu" else (".sha256", ".preview.part1")
            for suffix in suffixes:
                name = f"{base}-{self.version}-x86_64.iso{suffix}"
                assets.append(dict(name=name, state="uploaded", size=125,
                                   browser_download_url="https://example.invalid/" + name))
        self.release = dict(tag_name="v" + self.version, draft=False, prerelease=True, assets=assets)

    def test_pinned_preview_only_reads_45(self):
        with patch.object(preview, "PINNED_VERSION", self.version), patch.object(
            preview.core, "_request", return_value=io.BytesIO(json.dumps(self.release).encode())
        ) as request:
            build = preview.find_preview()
        self.assertEqual(request.call_count, 1)
        self.assertTrue(request.call_args.args[0].endswith("/tags/v" + self.version))
        self.assertEqual(build.ubuntu.size, 250)
        self.assertEqual(build.ubuntu.base, "ubuntu")
        self.assertEqual(build.select_variant(True).size, 125)

    def test_candidate_keeps_its_own_mirror_directory(self):
        tag = "v" + self.version + "-rc1"
        with patch.object(preview, "PREVIEW_TAG", tag):
            build = preview.select_release(self.version, dict(self.release, tag_name=tag))
            for variant in (build, build.select_variant(True), build.ubuntu):
                self.assertEqual(variant.tag, tag)
                self.assertNotIn("-rc1", variant.iso_name)
            with self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, self.release)
            self.assertEqual(preview.preview_tag(preview.R4_VERSION), "v1.0-beta.4.3.2.1-r4")

    def test_incomplete_release_fails_closed(self):
        for i in range(len(self.release["assets"])):
            assets = self.release["assets"].copy()
            assets.pop(i)
            with self.subTest(i=i), self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, dict(self.release, assets=assets))

    def test_preview_requires_published_prerelease(self):
        for change in (dict(prerelease=False), dict(draft=True)):
            with self.subTest(change=change), self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, dict(self.release, **change))

    def test_pins_cannot_be_swapped_between_bases(self):
        import furros_dl_live as live
        with patch.object(live, "PINS", {125: ("a"*64, "ubuntu"), 250: ("b"*64, "arch")}):
            with self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, self.release)

    def test_verified_efi_templates(self):
        import hashlib
        import tempfile
        import furros_dl_live as live
        guid = "82ca88ca-3959-4c36-aee3-1a0e91c6aa44"
        with tempfile.TemporaryDirectory() as tmp, patch.object(live, "__file__", str(Path(tmp)/"live.py")):
            for base in ("arch", "ubuntu"):
                path = Path(tmp)/(base+".efi")
                data = live.MARKER + b" copytoram=y furros_keep_windows=$fid"
                path.write_bytes(data)
                with patch.object(live, "TEMPLATES", {base: hashlib.sha256(data).hexdigest()}), patch.object(
                    live, "PINS", {321: ("a"*64, base)}
                ):
                    result = live.desktop_loader(321, guid)
                    self.assertIn(guid.encode(), result)
                    self.assertNotIn(live.MARKER, result)
                    self.assertEqual(len(result), len(data))
                    self.assertEqual(b"furros_keep_windows" in result, base == "ubuntu")
                    path.write_bytes(data+b"!")
                    with self.assertRaises(ValueError):
                        live.desktop_loader(321, guid)

    def test_public_bundle_pins_all_three_images(self):
        release = dict(self.release, prerelease=False, published_at="2026-12-16", assets=[
            dict(a, name=a["name"].replace(".preview.", ".")) for a in self.release["assets"]
        ])
        pins = {f"{name}-{self.version}-x86_64.iso": digit*64 for name, digit in (
            ("furros", "a"), ("furros-offline", "b"), ("furros-ubuntu", "c"))}
        with patch.object(preview.core, "BUNDLED_HASHES", pins), patch.object(
            preview.core, "_request", return_value=io.BytesIO(json.dumps([release]).encode())
        ) as request:
            build = preview.core.find_build()
            self.assertEqual(build.iso_sha256(), "a"*64)
            self.assertEqual(build.select_variant(True).iso_sha256(), "b"*64)
            self.assertEqual(build.ubuntu.iso_sha256(), "c"*64)
            self.assertEqual(request.call_count, 1)
