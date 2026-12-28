import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
from urllib.error import HTTPError, URLError

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_preview as preview


class UbuntuPreviewTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(preview.core, "PROMOTED_TAG", preview.PREVIEW_TAG))
        self.version = "1.0-beta.4.6"
        assets = []
        for base in ("furros", "furros-offline", "furros-ubuntu"):
            suffixes = (".ubuntu.sha256", ".ubuntu.part1-of-2", ".ubuntu.part2-of-2") if base == "furros-ubuntu" else (".sha256", ".preview.part1")
            for suffix in suffixes:
                name = f"{base}-{self.version}-x86_64.iso{suffix}"
                assets.append(dict(name=name, state="uploaded", size=125,
                                   browser_download_url="https://example.invalid/" + name))
        self.release = dict(tag_name=preview.preview_tag(self.version), draft=False, prerelease=False, assets=assets)

    def test_pinned_preview_only_reads_46(self):
        with patch.object(preview, "PINNED_VERSION", self.version), patch.object(
            preview.core, "_request", return_value=io.BytesIO(json.dumps(self.release).encode())
        ) as request:
            build = preview.find_preview()
        self.assertEqual(request.call_count, 1)
        self.assertTrue(request.call_args.args[0].endswith("/tags/" + preview.PREVIEW_TAG))
        pin = Path(__file__).resolve().parents[3] / "tools/migration/preview-tag"
        self.assertEqual(preview.PREVIEW_TAG, pin.read_text(encoding="ascii").strip())
        self.assertEqual(build.ubuntu.size, 250)
        self.assertEqual(build.ubuntu.base, "ubuntu")
        self.assertEqual(build.select_variant(True).size, 125)

    def test_candidate_keeps_its_own_mirror_directory(self):
        tag = "v" + self.version + "-rc999"
        with patch.object(preview, "PREVIEW_TAG", tag):
            build = preview.select_release(self.version, dict(self.release, tag_name=tag, prerelease=True))
            self.assertNotIn(self.version, preview.bundled_channels().values())
            with self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, dict(self.release, tag_name=tag, prerelease=False))
            for variant in (build, build.select_variant(True), build.ubuntu):
                self.assertEqual(variant.tag, tag)
                self.assertNotIn("-rc", variant.iso_name)
            with self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, self.release)
            self.assertEqual(preview.preview_tag(preview.R4_VERSION), "v1.0-beta.4.3.2.1-r4")

    def test_explicit_45_and_candidate_46_do_not_share_a_tag(self):
        previous = "1.0-beta.4.5"
        release = json.loads(json.dumps(self.release).replace(self.version, previous))
        release["tag_name"] = "v" + previous
        release["prerelease"] = True
        with patch.object(preview, "PREVIEW_TAG", "v" + self.version + "-rc2"):
            self.assertEqual(preview.PREVIEW_VERSION, self.version)
            self.assertEqual(preview.select_release(previous, release).ubuntu.tag, "v" + previous)
            with self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, release)

    def test_incomplete_release_fails_closed(self):
        for i in range(len(self.release["assets"])):
            assets = self.release["assets"].copy()
            assets.pop(i)
            with self.subTest(i=i), self.assertRaises(preview.core.DLError):
                preview.select_release(self.version, dict(self.release, assets=assets))

    def test_promoted_tag_only_accepts_public_stable_metadata(self):
        self.assertNotIn(self.version, preview.bundled_channels().values())
        self.assertEqual(preview.select_release(self.version, self.release).tag, "v1.0-beta.4.6-rc4")
        for change in (dict(prerelease=True), dict(prerelease=None), dict(prerelease=0),
                       dict(draft=True), dict(tag_name="v1.0-beta.4.6-rc2")):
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
        release = dict(self.release, tag_name="v" + self.version, prerelease=False, published_at="2026-12-16", assets=[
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


class BundledIndexTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(preview.core, "PROMOTED_TAG", preview.PREVIEW_TAG))
        import furros_dl_live as live
        self.tag = preview.PREVIEW_TAG
        self.images = [f"{base}-{preview.PREVIEW_VERSION}-x86_64.iso" for base in
                       ("furros", "furros-offline", "furros-ubuntu")]
        self.pins = dict(zip(self.images, ("a"*64, "b"*64, "c"*64)))
        self.catalog = dict(zip(self.images, ((110, ["d"*64]), (115, ["e"*64]), (250, ["f"*64, "0"*64]))))
        for module, key, value in (
            (preview, "PART_BYTES", 125), (preview, "PREVIEW_PARTS", self.catalog),
            (preview.core, "BUNDLED_HASHES", self.pins), (preview.core, "PROJECT_MIRRORS", ("one.test", "two.test")),
            (live, "PINS", {110: ("a"*64, "arch"), 115: ("b"*64, "arch"), 250: ("c"*64, "ubuntu")}),
        ):
            change = patch.object(module, key, value)
            change.start()
            self.addCleanup(change.stop)

    def request(self, url, **kwargs):
        if url.startswith("https://api.github.com/"):
            raise HTTPError(url, 429, "Rate limited", None, None)
        if not url.startswith("https://two.test/downloads/releases/" + self.tag + "/"):
            raise URLError("unreachable")
        filename = url.rsplit("/", 1)[1].removesuffix(".sha256")
        return io.BytesIO((self.pins[filename] + "  " + filename).encode())

    def test_rate_limit_with_one_complete_mirror(self):
        with patch.object(preview.core, "_request", side_effect=self.request):
            build = preview.find_preview(preview.PREVIEW_VERSION)
        self.assertEqual(build.ubuntu.iso_sha256(), "c"*64)
        self.assertEqual(build.select_variant(True).assets[self.images[1] + ".part1"]["digest"], "sha256:" + "e"*64)
        self.assertTrue(build.ubuntu.url(build.ubuntu.pieces[1])[0].endswith(".ubuntu.part2-of-2"))
        self.assertTrue(build.url(build.pieces[0])[0].endswith(".preview.part1"))
        self.assertTrue(build.ubuntu.whole_mirrors and build.select_variant(True).whole_mirrors)

    def test_stable_mirror_selection_uses_the_same_channel_as_github(self):
        with patch.object(preview.core, "_request", side_effect=self.request):
            build = preview.find_preview(preview.PREVIEW_VERSION)
        for image in (build, build.select_variant(True), build.ubuntu):
            digest = image.iso_sha256()
            job = preview.core.Job(image, ".")
            url = "https://two.test/downloads/releases/" + self.tag + "/" + image.iso_name
            with patch.object(preview.core, "_request", side_effect=self.request), patch.object(
                    preview.core, "open_range", side_effect=lambda *a, **k: io.BytesIO(b"x" * 32)) as probe:
                self.assertEqual(job._iso_sources(digest), [url])
                probe.assert_called_once_with(url, None, 1, 32, image.size, timeout=4)
                self.assertEqual(job._iso_sources("0" * 64), [])
                self.assertEqual(probe.call_count, 1)
            with patch.object(preview.core, "_request") as fetch:
                for change in (dict(prerelease=True), dict(prerelease=0), dict(draft=True)):
                    with patch.dict(image._release, change):
                        self.assertEqual(job._iso_sources(digest), [])
                fetch.assert_not_called()

    def test_ubuntu_sidecar_on_mirrors_with_github_names(self):
        image = self.images[2]
        url = "https://two.test/downloads/releases/" + self.tag + "/" + image

        def request(address, **kwargs):
            if address == url + ".sha256":
                raise HTTPError(address, 404, "missing", None, None)
            if address == url + ".ubuntu.sha256":
                return io.BytesIO(self.pins[image].encode())
            return self.request(address, **kwargs)

        with patch.object(preview.core, "_request", side_effect=request), patch.object(
                preview.core, "open_range", return_value=io.BytesIO(b"x" * 32)):
            build = preview.find_preview(preview.PREVIEW_VERSION)
            job = preview.core.Job(build.ubuntu, ".")
            self.assertEqual(job._iso_sources(self.pins[image]), [url])

    def test_no_suffix_retry_for_arch_access_denied_or_mismatch(self):
        url = "https://two.test/image.iso"
        for ubuntu, status in ((False, 404), (True, 403), (True, 500)):
            with patch.object(preview.core, "_request", side_effect=HTTPError(url, status, "", None, None)) as get:
                with self.assertRaises(HTTPError):
                    preview.core.mirror_checksum_matches(url, "a"*64, ubuntu=ubuntu, timeout=3)
                get.assert_called_once_with(url + ".sha256", timeout=3)
        with patch.object(preview.core, "_request", return_value=io.BytesIO(b"0" * 64)) as get:
            self.assertFalse(preview.core.mirror_checksum_matches(url, "a"*64, ubuntu=True, timeout=3))
            get.assert_called_once_with(url + ".sha256", timeout=3)

    def test_no_fallback_on_removed_malformed_or_withdrawn_metadata(self):
        for response, error in ((None, HTTPError("https://api.github.com/", 404, "", None, None)),
                                (io.BytesIO(b"bad"), None), (io.BytesIO(b'{"draft":true}'), None)):
            with patch.object(preview.core, "_request", side_effect=error, return_value=response) as call:
                with self.assertRaises(preview.core.DLError):
                    preview.find_preview(preview.PREVIEW_VERSION)
                self.assertEqual(call.call_count, 1)

    def test_unknown_checksum_is_not_a_release(self):
        def incorrect(url, **kwargs):
            if url.endswith("ubuntu-" + preview.PREVIEW_VERSION + "-x86_64.iso.sha256"):
                return io.BytesIO(b"0" * 64)
            return self.request(url, **kwargs)
        with patch.object(preview.core, "_request", side_effect=incorrect), self.assertRaises(preview.core.DLError):
            preview.find_preview(preview.PREVIEW_VERSION)

    def test_same_base_editions_cannot_be_swapped(self):
        self.catalog[self.images[0]], self.catalog[self.images[1]] = self.catalog[self.images[1]], self.catalog[self.images[0]]
        with patch.object(preview.core, "_request", side_effect=self.request), self.assertRaises(preview.core.DLError):
            preview.find_preview(preview.PREVIEW_VERSION)

    def test_part_hash_is_required_and_cannot_change(self):
        with patch.object(preview.core, "_request", side_effect=self.request):
            build = preview.find_preview(preview.PREVIEW_VERSION)
        name = build.pieces[0]
        build.assets[name]["digest"] = "sha256:" + "a"*64
        with self.assertRaises(preview.core.DLError):
            preview._check_pieces(preview.PREVIEW_VERSION, build)
        del build.assets[name]["digest"]
        preview._check_pieces(preview.PREVIEW_VERSION, build)
        self.assertEqual(build.assets[name]["digest"], "sha256:" + "d"*64)

    def test_r4_fallback_has_its_own_names_and_digests(self):
        def request(url, **kwargs):
            if not url.startswith("https://github.com/"):
                raise TimeoutError
            self.assertIn("/v1.0-beta.4.3.2.1-r4/", url)
            self.assertTrue(url.endswith("-r4b-x86_64.iso.sha256"))
            return io.BytesIO((preview.R4_SHA256 if "offline" in url else preview.R4_LITE_SHA256).encode())
        with patch.object(preview, "PART_BYTES", 700 * 1024**2), patch.object(
            preview.core, "_request", side_effect=request
        ):
            build = preview.find_preview(preview.R4_VERSION)
        self.assertEqual(len(build.pieces), 7)
        self.assertEqual(len(build.select_variant(False).pieces), 4)
        self.assertTrue(build.url(build.pieces[-1])[0].endswith(".r4b.part7"))
