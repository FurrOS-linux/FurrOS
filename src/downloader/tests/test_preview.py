import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_core as core
import furros_dl_preview as preview

VERSION = "1.0-beta.4.3.2.2"


def fixture():
    files = []
    for prefix in ("furros", "furros-offline"):
        for suffix in (".preview.part1", ".preview.part2", ".sha256"):
            name = f"{prefix}-{VERSION}-x86_64.iso{suffix}"
            files.append(dict(name=name, state="uploaded", size=16, browser_download_url="https://example.invalid/"+name))
    return dict(tag_name="v"+VERSION, prerelease=True, draft=False, assets=files)


class PreviewChannelTests(unittest.TestCase):
    def test_public_downloader_ignores_beta_and_component_releases(self):
        image = {"name": "furros-public.iso", "size": 42}
        stable = dict(tag_name="v1", published_at="2026-01-01", assets=[image])
        beta = dict(stable, tag_name="v2", prerelease=True, published_at="2026-02-01")
        component = dict(stable, tag_name="downloader/v1.0.0", published_at="2026-03-01",
                         assets=[{"name": "Downloader.exe", "size": 10}])
        offline = dict(stable, tag_name="offline", published_at="2026-03-02",
                       assets=[{"name": "furros-offline-preview.iso", "size": 42}])
        replies = [io.BytesIO(json.dumps(data).encode()) for data in
                   ([component, beta, offline, stable], beta, [beta], [beta])]
        with patch.object(core, "_request", side_effect=replies):
            self.assertEqual(core.find_build().tag, "v1")
            self.assertEqual(core.find_build(tag="v2").tag, "v2")
            with self.assertRaises(core.DLError):
                core.find_build()
            self.assertEqual(core.find_build(repo="example/testers").tag, "v2")

    def test_version_comes_from_main(self):
        self.assertEqual(preview.VERSION_URL, f"https://raw.githubusercontent.com/{core.REPO}/main/VERSION")

    def test_branch_then_exact_tag(self):
        data = fixture()
        digest = hashlib.sha256(b"example").hexdigest()
        replies = [io.BytesIO(VERSION.encode()), io.BytesIO(json.dumps(data).encode()), io.BytesIO(digest.encode())]
        with patch.object(core, "_request", side_effect=replies) as request:
            build = preview.find_preview()
            self.assertEqual(request.call_args_list[0].args[0], preview.VERSION_URL)
            self.assertTrue(request.call_args_list[1].args[0].endswith("/releases/tags/v"+VERSION))
            self.assertEqual(build.iso_sha256(), digest)
        for edition in (build, build.select_variant(True)):
            self.assertFalse(edition.project_mirrors)
            self.assertEqual(len(edition.pieces), 2)
            self.assertTrue(edition.url(edition.pieces[1])[0].endswith(".iso.preview.part2"))

    def test_assemble_both_variants_and_reject_corruption(self):
        for offline in (False, True):
            for corrupt in (False, True):
                with self.subTest(offline=offline, corrupt=corrupt), tempfile.TemporaryDirectory() as folder:
                    build = preview.select_release(VERSION, fixture()).select_variant(offline)
                    body = b"A"*16 + b"B"*16
                    expected = hashlib.sha256(body).hexdigest()

                    def transfer(name, dest, done, *, report=None, check=None):
                        data = body[:16] if name.endswith("part1") else body[16:]
                        Path(dest).write_bytes(b"X"*16 if corrupt else data)

                    job = core.Job(build, folder, expected_sha256=expected)
                    with patch.object(job, "_download", side_effect=transfer):
                        if corrupt:
                            with self.assertRaises(core.DLError):
                                job.run()
                            self.assertFalse(Path(job.iso).exists())
                        else:
                            self.assertEqual(Path(job.run()).read_bytes(), body)
                            self.assertEqual(job.verified_sha256, expected)

    def test_no_stable_fallback(self):
        for version in (b"1.0-beta.4.3.2", b"no release", b"1.0-beta.4.3.2.1/other"):
            with patch.object(core, "_request", return_value=io.BytesIO(version)) as request:
                with self.assertRaises(core.DLError):
                    preview.find_preview()
                self.assertEqual(request.call_count, 1)

    def test_incomplete_or_wrong_release(self):
        for change in (dict(prerelease=False), dict(draft=True), dict(tag_name="v1.0-beta.4.3.2"),
                       dict(assets=fixture()["assets"][1:]), dict(assets=fixture()["assets"][:-1])):
            with self.assertRaises(core.DLError):
                preview.select_release(VERSION, dict(fixture(), **change))

    def test_old_downloader_does_not_select_preview(self):
        release = fixture()
        self.assertFalse(any(core.ISO_NAME.fullmatch(a["name"]) for a in release["assets"]))
        with self.assertRaises(core.DLError):
            core.Build(release, None)

    def test_r4_defaults_to_offline_and_pins_both_editions(self):
        version = preview.R4_VERSION
        iso = f"furros-offline-{version}-x86_64.iso"
        updated = iso.replace("-x86_64", "-r4b-x86_64")
        files = [dict(name=iso+".sha256", state="uploaded"), dict(name=iso+".preview.part1", state="uploaded")]
        for i in range(1, 8):
            name = updated + f".r4b.part{i}"
            files.append(dict(name=name, state="uploaded", size=734003200 if i < 7 else 461897728,
                              browser_download_url="https://example.invalid/" + name))
        files.append(dict(name=updated+".sha256", state="uploaded", size=109,
                          browser_download_url="https://example.invalid/hash"))
        lite = updated.replace("furros-offline-", "furros-")
        for i in range(1, 5):
            name = lite + f".r4b.part{i}"
            files.append(dict(name=name, state="uploaded", size=734003200 if i < 4 else 243466240,
                              browser_download_url="https://example.invalid/" + name))
        files.append(dict(name=lite+".sha256", state="uploaded", size=109,
                          browser_download_url="https://example.invalid/hash"))
        data = dict(tag_name="v"+version+"-r4", prerelease=True, draft=False, assets=files)
        replies = [io.BytesIO(version.encode()), io.BytesIO(json.dumps(data).encode())]
        with patch.object(core, "_request", side_effect=replies) as request:
            build = preview.find_preview()
            self.assertTrue(request.call_args_list[1].args[0].endswith("/tags/"+data["tag_name"]))
            self.assertTrue(build.offline and build.has_offline)
            self.assertFalse(getattr(build, "offline_only", False))
            light = build.select_variant(False)
            self.assertEqual(light.size, 2445475840)
            self.assertEqual(light.iso_sha256(), preview.R4_LITE_SHA256)
            self.assertEqual(light.select_variant(True).iso_sha256(), preview.R4_SHA256)
            self.assertEqual(build.iso_sha256(), preview.R4_SHA256)
            self.assertEqual(build.iso_name, iso)
            self.assertTrue(build.url(build.pieces[0])[0].endswith(updated+".r4b.part1"))
        for change in (dict(tag_name="v"+version), dict(draft=True), dict(prerelease=None),
                       dict(assets=files[:-2]+files[-1:])):
            with self.assertRaises(core.DLError):
                preview.select_release(version, dict(data, **change))
        released = dict(data, prerelease=False, published_at="2026-12-17")
        for offline, digest in [(True, preview.R4_SHA256), (False, preview.R4_LITE_SHA256)]:
            build = preview.select_release(version, released).select_variant(offline)
            self.assertEqual(build.iso_sha256(), digest)
            with patch.object(core, "PROJECT_MIRRORS", ("example.invalid",)), patch.object(
                core, "_request", return_value=io.BytesIO(digest.encode())
            ), patch.object(core, "open_range", return_value=io.BytesIO(b"x" * 32)):
                self.assertEqual(core.Job(build, ".")._iso_sources(digest),
                                 [f"https://example.invalid/downloads/releases/{build.tag}/"
                                  + build.iso_name.replace("-x86_64", "-r4b-x86_64")])
        with patch.object(core, "_request", return_value=io.BytesIO(json.dumps([released]).encode())):
            with self.assertRaises(core.DLError):
                core.find_build()
