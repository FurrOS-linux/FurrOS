import hashlib
import io
from pathlib import Path
import sys
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import furros_dl_core as core


class SizeDisplayTests(unittest.TestCase):
    def test_cli_and_graphical_download_sizes(self):
        for size, ru, en in ((0, "0 Б", "0 B"), (1023, "1023 Б", "1023 B"),
                             (1024, "1.0 КБ", "1.0 KB"), (2**20, "1.0 МБ", "1.0 MB"),
                             (5 * 2**29, "2.5 ГБ", "2.5 GB")):
            with self.subTest(size=size):
                self.assertEqual(core.human(size, True), ru)
                self.assertEqual(core.human(size, False), en)


class BuildEditionTests(unittest.TestCase):
    def setUp(self):
        self.lite = "furros-1.0-beta.4.3.2-x86_64.iso"
        self.offline = "furros-offline-1.0-beta.4.3.2-x86_64.iso"
        self.release = {"tag_name": "v1.0-beta.4.3.2", "assets": []}

    def add_parts(self, name, sizes):
        self.release["assets"].extend(
            {"name": f"{name}.part{i}", "size": size} for i, size in enumerate(sizes, 1)
        )

    def test_preview_mirrors_check_digest_range_resume_and_fallback(self):
        data = bytes(range(100))
        want = hashlib.sha256(data).hexdigest()
        self.release.update(prerelease=True, draft=False)
        self.add_parts(self.lite, [41, 59])
        for asset, piece in zip(self.release["assets"], [data[:41], data[41:]]):
            asset.update(digest="sha256:" + hashlib.sha256(piece).hexdigest())
        build = core.Build(self.release, None)
        build.whole_mirrors = True
        # Exercise two in-flight transfers. If the first part finishes before
        # the second starts, quarantine correctly sends both parts to GitHub
        # (covered separately below) and no resume request reaches the mirror.
        resumed = threading.Event()

        def respond(url, **kw):
            if url.endswith(".sha256"):
                return io.BytesIO((want if "bad." not in url else "0"*64).encode())
            if kw["start"] != 1:
                self.assertIn("good.", url)
            start, end = kw["start"], kw["end"]
            body = data[start:end+1]
            if start == 46:
                resumed.set()
            if start == 0:
                self.assertTrue(resumed.wait(5), "Second part did not resume in parallel")
                body = b"x"*len(body)
            reply = io.BytesIO(body)
            reply.status = 200 if "ignored." in url else 206
            reply.headers = {"Content-Range": f"bytes {start}-{end}/100"}
            return reply
        with tempfile.TemporaryDirectory() as folder, patch.object(core, "PROJECT_MIRRORS",
                ("bad.test", "ignored.test", "good.test")), patch.object(core, "_request", side_effect=respond) as req:
            job = core.Job(build, folder, expected_sha256=want)
            files = {n: Path(folder)/n for n in build.pieces}
            files[build.pieces[1]].write_bytes(data[41:46])
            def github(name, dest, *args, **kw):
                self.assertEqual(name, build.pieces[0])
                dest.write_bytes(data[:41])
            with patch.object(job, "_download", side_effect=github) as gh:
                job._download_parts(build.pieces, files, want)
                gh.assert_called_once()
            self.assertEqual(b"".join(p.read_bytes() for p in files.values()), data)
            self.assertIn(46, [c.kwargs.get("start") for c in req.call_args_list])
            build.token = "private"
            req.reset_mock()
            self.assertEqual(job._iso_sources(want), [])
            req.assert_not_called()

    def test_corrupted_part_excludes_the_source_for_later_parts(self):
        pieces = [b"abc", b"def"]
        self.add_parts(self.lite, [len(piece) for piece in pieces])
        for asset, piece in zip(self.release["assets"], pieces):
            asset["digest"] = "sha256:" + hashlib.sha256(piece).hexdigest()
        build = core.Build(self.release, None)
        mirror = "https://mirror.test/example.iso"
        with tempfile.TemporaryDirectory() as folder:
            job = core.Job(build, folder)
            targets = {name: Path(folder) / name for name in build.pieces}

            def github(name, dest, *_args, **_kwargs):
                dest.write_bytes(pieces[build.pieces.index(name)])

            with patch.object(core, "RANGE_WORKERS", 1), patch.object(job, "_iso_sources", return_value=[mirror]), \
                    patch.object(core, "open_range", return_value=io.BytesIO(b"bad")) as read, \
                    patch.object(job, "_download", side_effect=github) as fallback:
                job._download_parts(build.pieces, targets, hashlib.sha256(b"".join(pieces)).hexdigest())
            read.assert_called_once()
            self.assertEqual(fallback.call_count, 2)
            self.assertEqual([path.read_bytes() for path in targets.values()], pieces)

    def test_nonconsecutive_resume_spreads_requests_across_mirrors(self):
        data = bytes(range(100))
        self.add_parts(self.lite, [25] * 4)
        for i, item in enumerate(self.release["assets"]):
            item["digest"] = "sha256:" + hashlib.sha256(data[25*i:25*i+25]).hexdigest()
        build = core.Build(self.release, None)
        with tempfile.TemporaryDirectory() as folder:
            job = core.Job(build, folder)
            files = {n: Path(folder)/n for n in build.pieces}
            files[build.pieces[3]].write_bytes(data[75:82])
            barrier = threading.Barrier(2)
            hosts = set()

            def read(url, accept, start, end, size, timeout):
                hosts.add(url)
                barrier.wait(timeout=3)
                return io.BytesIO(data[start:end+1])

            with patch.object(job, "_iso_sources", return_value=["a","b","c"]), patch.object(
                    core, "open_range", side_effect=read):
                job._download_parts(build.pieces[::3], files, hashlib.sha256(data).hexdigest())
            self.assertEqual(len(hosts), 2)
            self.assertEqual(files[build.pieces[3]].read_bytes(), data[75:])

    def test_github_and_three_mirrors_share_initial_and_resumed_downloads(self):
        data = bytes(range(100))
        self.add_parts(self.lite, [25] * 4)
        for i, asset in enumerate(self.release["assets"]):
            asset["browser_download_url"] = f"https://github.com/download/{i}"
            asset["digest"] = "sha256:" + hashlib.sha256(data[25*i:25*i+25]).hexdigest()
        build = core.Build(self.release, None)
        mirrors = [f"https://mirror{i}.test/image.iso" for i in range(3)]
        for pending in (build.pieces, build.pieces[::3]):
            with self.subTest(pending=pending), tempfile.TemporaryDirectory() as folder:
                job = core.Job(build, folder)
                files = {n: Path(folder)/n for n in pending}
                for name, path in files.items():
                    base = 25 * build.pieces.index(name)
                    path.write_bytes(data[base:base+3])
                barrier = threading.Barrier(len(pending))
                hosts = set()

                def read(url, accept, start, end, size, timeout):
                    hosts.add(url.split("/")[2])
                    barrier.wait(timeout=5)
                    if url.startswith("https://github.com/"):
                        self.assertEqual((start, end, size), (3, 24, 25))
                        base = 25 * int(url.rsplit("/", 1)[1])
                        return io.BytesIO(data[base+start:base+end+1])
                    self.assertEqual((start % 25, end % 25, size), (3, 24, 100))
                    return io.BytesIO(data[start:end+1])

                with patch.object(job, "_iso_sources", return_value=mirrors), patch.object(
                        core, "open_range", side_effect=read), patch.object(job, "_download") as fallback:
                    job._download_parts(pending, files, hashlib.sha256(data).hexdigest())
                fallback.assert_not_called()
                self.assertIn("github.com", hosts)
                self.assertEqual(len(hosts), len(pending))

    def test_stable_mirror_parts_resume_and_fall_back_to_whole_iso(self):
        image = "furros-1.0-beta.4.7-x86_64.iso"
        data = bytes(range(100))
        want = hashlib.sha256(data).hexdigest()
        self.release.update(tag_name="v1.0-beta.4.7", prerelease=False, draft=False)
        self.add_parts(image, [41, 59])
        for a, piece in zip(self.release["assets"], [data[:41], data[41:]]):
            a["digest"] = "sha256:" + hashlib.sha256(piece).hexdigest()
            a["browser_download_url"] = f"https://github.com/{core.REPO}/releases/download/v1.0-beta.4.7/{a['name']}"
        build = core.Build(self.release, None)
        build.whole_mirrors = True
        url = f"https://one.test/downloads/releases/{build.tag}/{image}"
        with tempfile.TemporaryDirectory() as folder, patch.object(core, "PROJECT_MIRRORS", ("one.test",)):
            job = core.Job(build, folder, expected_sha256=want)
            files = {name: Path(folder) / name for name in build.pieces}
            name = build.pieces[1]
            files[name].write_bytes(data[41:46])
            # The second part is cut short. The ISO must resume at byte 50, not 9.
            with patch.object(core, "_request", return_value=io.BytesIO(want.encode())), patch.object(
                    core, "open_range", side_effect=[io.BytesIO(data[1:33]), io.BytesIO(data[46:50]),
                                                    io.BytesIO(data[50:])]) as read, patch.object(job, "_download") as gh:
                job._download_parts([name], files, want)
            gh.assert_not_called()
            self.assertEqual(read.call_args_list, [
                call(url + ".part1", None, 1, 32, 41, timeout=4),
                call(url + ".part2", None, 5, 58, 59, timeout=12),
                call(url, None, 50, 99, 100, timeout=12)])
            self.assertEqual(files[name].read_bytes(), data[41:])
            with patch.object(core, "_request", return_value=io.BytesIO(want.encode())), patch.object(
                    core, "open_range", side_effect=[OSError(), io.BytesIO(data[1:33])]):
                self.assertEqual(job._iso_sources(want), [url])
            with patch.object(core, "_request", return_value=io.BytesIO(b"0" * 64)), patch.object(
                    core, "open_range") as read:
                self.assertEqual(job._iso_sources(want), [])
                read.assert_not_called()

    def test_asset_disconnect_resumes_at_absolute_mirror_offset(self):
        with tempfile.TemporaryDirectory() as folder:
            job = core.Job(SimpleNamespace(iso_name=self.lite, size=100), folder)
            part = Path(folder)/"piece"
            part.write_bytes(b"a")
            failed = Mock()
            with patch.object(core, "open_range", side_effect=[io.BytesIO(b"bc"), io.BytesIO(b"de")]) as read:
                self.assertTrue(job._mirror_piece(["mirror"], 40, 5, part, Mock(), Mock(), failed, "asset"))
            self.assertEqual(read.call_args_list, [
                call("asset", None, 1, 4, 5, timeout=12),
                call("mirror", None, 43, 44, 100, timeout=12)])
            failed.assert_called_once_with("asset")
            self.assertEqual(part.read_bytes(), b"abcde")

    def test_retry_ignored_range_without_appending_full_response(self):
        with tempfile.TemporaryDirectory() as folder:
            job = core.Job(SimpleNamespace(iso_name=self.lite, size=100), folder)
            dest = Path(folder) / "piece"
            dest.write_bytes(b"a")
            wrong, right = io.BytesIO(b"x" * 100), io.BytesIO(b"bc")
            wrong.status, wrong.headers = 200, {}
            right.status, right.headers = 206, {"Content-Range": "bytes 51-52/100"}
            with patch.object(core, "_request", side_effect=[wrong, right]) as req:
                self.assertTrue(job._mirror_piece(["https://mirror.test"], 50, 3, dest, Mock(), Mock()))
                self.assertEqual(req.call_count, 2)
            self.assertEqual(dest.read_bytes(), b"abc")

    def test_selects_only_parts_of_the_chosen_edition(self):
        self.add_parts(self.lite, [805306368] * 3 + [460636160])
        self.add_parts(self.offline, [805306368] * 5 + [24838144])
        self.release["assets"].reverse()
        lite = core.Build(self.release, None)
        offline = lite.select_variant(True)
        self.assertEqual(lite.pieces, [f"{self.lite}.part{i}" for i in range(1, 5)])
        self.assertEqual(offline.pieces, [f"{self.offline}.part{i}" for i in range(1, 7)])
        self.assertEqual(lite.size, 2876555264)
        self.assertEqual(offline.size, 4051369984)
        self.assertEqual(offline.select_variant(False).pieces, lite.pieces)

    def test_rejects_an_ambiguous_edition_but_leaves_the_other_selectable(self):
        self.add_parts(self.lite, [1])
        self.add_parts("furros-1.0-beta.4.3-x86_64.iso", [2])
        self.add_parts(self.offline, [3])
        with self.assertRaisesRegex(core.DLError, "multiple ISOs"):
            core.Build(self.release, None)
        self.assertEqual(core.Build(self.release, None, offline=True).size, 3)

    def test_prefers_the_complete_iso_over_its_parts(self):
        self.add_parts(self.lite, [123, 456])
        self.release["assets"].append({"name": self.lite, "size": 579})
        build = core.Build(self.release, None)
        self.assertEqual(build.pieces, [self.lite])
        self.assertEqual(build.size, 579)


class RangeResumeTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)
        build = SimpleNamespace(iso_name="furros.iso", assets={"part": {"size": 6}}, size=6)
        job = SimpleNamespace(dir=self.folder, b=build, _check_stop=Mock(), progress=Mock(), note=Mock())
        self.download = core.ParallelDownload(job, "c" * 64)
        self.download.cache.mkdir()
        self.path = self.download.cache / "part.0"
        self.report = Mock()

    def test_disconnect_saves_bytes_and_next_attempt_resumes(self):
        with patch.object(core, "open_range", return_value=io.BytesIO(b"abc")) as request:
            with self.assertRaises(OSError):
                self.download.fetch_block(self.path, 0, 5, 6, [("mirror-1", None)], self.report)
        request.assert_called_once_with("mirror-1", None, 0, 5, 6, timeout=10)
        self.assertEqual(self.download.saved_bytes("part", 6), 3)
        self.assertEqual(core.range_partial(self.path).read_bytes(), b"abc")
        self.assertFalse(self.path.exists())

        with patch.object(core, "open_range", return_value=io.BytesIO(b"def")) as request:
            self.download.fetch_block(self.path, 0, 5, 6, [("mirror-2", None)], self.report)
        request.assert_called_once_with("mirror-2", None, 3, 5, 6, timeout=10)
        self.assertEqual(self.path.read_bytes(), b"abcdef")
        self.assertFalse(core.range_partial(self.path).exists())

    def test_mirror_fallback_uses_retained_range(self):
        with patch.object(core, "open_range", side_effect=[io.BytesIO(b"abc"), io.BytesIO(b"def")]) as request:
            self.download.fetch_block(self.path, 0, 5, 6, [("mirror-1", None), ("mirror-2", None)], self.report)
        self.assertEqual(request.call_args_list, [
            call("mirror-1", None, 0, 5, 6, timeout=10),
            call("mirror-2", None, 3, 5, 6, timeout=10),
        ])
        self.assertEqual(self.path.read_bytes(), b"abcdef")

    def test_completed_partial_is_verified_before_promotion(self):
        candidate = self.folder / "result"
        expected = hashlib.sha256(b"abcdef").hexdigest()
        core.range_partial(self.path).write_bytes(b"bad123")
        with patch.object(self.download, "sources") as network:
            self.assertFalse(self.download.download("part", candidate, 0, expected))
        network.assert_not_called()
        self.assertFalse(candidate.exists())
        self.assertFalse(core.range_partial(self.path).exists())
        self.assertFalse(self.path.exists())

    def test_verified_blocks_survive_a_blocked_publish(self):
        destination = self.folder / "result"
        data = b"abcdef"
        expected = hashlib.sha256(data).hexdigest()
        self.path.write_bytes(data)
        with patch.object(core.os, "replace", side_effect=PermissionError("destination is locked")):
            with self.assertRaises(PermissionError):
                self.download.download("part", destination, 0, expected)

        self.assertEqual(self.path.read_bytes(), data)
        self.assertFalse(destination.exists())
        with patch.object(self.download, "sources") as network:
            self.assertTrue(self.download.download("part", destination, 0, expected))
        network.assert_not_called()
        self.assertEqual(destination.read_bytes(), data)


class FinalImageRecoveryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    def test_four_parallel_transfers_resume_and_assemble_in_order(self):
        parts = {f"x.iso.part{i}": bytes([i]) * 32 for i in range(1, 8)}
        body = b"".join(parts.values())
        checksum = hashlib.sha256(body).hexdigest()
        cache = self.folder / ".furros-downloads" / checksum
        cache.mkdir(parents=True)
        (cache / "x.iso.part1").write_bytes(parts["x.iso.part1"])
        (cache / "x.iso.part2").write_bytes(parts["x.iso.part2"][:5])
        assets = {k: {"size": len(v), "digest": hashlib.sha256(v).hexdigest()} for k,v in parts.items()}
        build = SimpleNamespace(iso_name="x.iso", size=len(body), pieces=list(parts),
                                project_mirrors=False, assets=assets, token=None, url=lambda n: (n,None))
        barrier = threading.Barrier(4, timeout=5)
        threads, offsets, progress = set(), {}, []
        def request(name, token, accept, start):
            threads.add(threading.get_ident())
            offsets[name] = start
            if name in list(parts)[1:5]:
                barrier.wait()
            stream = io.BytesIO(parts[name][start:])
            stream.status = 206 if start else 200
            stream.headers = {"Content-Range": f"bytes {start}-31/32"}
            return stream
        def report(stage, n, total, speed):
            if stage == "download":
                progress.append(n)
        with patch.object(core, "_request", side_effect=request):
            job = core.Job(build, self.folder, expected_sha256=checksum, progress=report)
            self.assertEqual(Path(job.run()).read_bytes(), body)
        self.assertEqual(len(threads), 4)
        self.assertNotIn("x.iso.part1", offsets)
        self.assertEqual(offsets["x.iso.part2"], 5)
        self.assertEqual(progress, sorted(progress))
        self.assertEqual(progress[-1], len(body))

    def test_verified_single_image_survives_a_blocked_publish(self):
        data = b"verified ISO"
        name = "furros.iso"
        checksum = hashlib.sha256(data).hexdigest()
        cache = self.folder / ".furros-downloads" / checksum
        cache.mkdir(parents=True)
        cached_image = cache / name
        cached_image.write_bytes(data)
        build = SimpleNamespace(iso_name=name, assets={name: {"size": len(data)}},
                                size=len(data), pieces=[name], project_mirrors=False)
        job = core.Job(build, self.folder, expected_sha256=checksum)
        with patch.object(core.os, "replace", side_effect=PermissionError("destination is locked")):
            with self.assertRaises(PermissionError):
                job.run()

        self.assertEqual(cached_image.read_bytes(), data)
        with patch.object(job, "_download") as download:
            self.assertEqual(Path(job.run()).read_bytes(), data)
        download.assert_not_called()

    def test_cancel_during_join_keeps_verified_parts(self):
        name = "furros.iso"
        parts = {f"{name}.part1": b"a" * 24, f"{name}.part2": b"b" * 24}
        data = b"".join(parts.values())
        checksum = hashlib.sha256(data).hexdigest()
        cache = self.folder / ".furros-downloads" / checksum
        cache.mkdir(parents=True)
        assets = {}
        for part, contents in parts.items():
            assets[part] = {"size": len(contents), "digest": hashlib.sha256(contents).hexdigest()}
            (cache / part).write_bytes(contents)
        build = SimpleNamespace(iso_name=name, assets=assets, size=len(data),
                                pieces=list(parts), project_mirrors=False)

        def stop_after_first_chunk(stage, done, total, speed):
            if stage == "join":
                joined.append(done)
                job.stop()

        joined = []
        job = core.Job(build, self.folder, progress=stop_after_first_chunk, expected_sha256=checksum)
        with patch.object(core, "CHUNK", 2):
            with self.assertRaises(core.DLError):
                job.run()
        self.assertEqual(joined, [16])
        self.assertFalse((self.folder / name).exists())
        self.assertFalse(list(self.folder.glob(f"{name}.*.download")))
        for part, contents in parts.items():
            self.assertEqual((cache / part).read_bytes(), contents)

    def test_completed_ranges_reduce_required_free_space_for_a_split_image(self):
        name = "furros.iso"
        parts = {f"{name}.part1": b"abcdef", f"{name}.part2": b"ghijkl"}
        data = b"".join(parts.values())
        checksum = hashlib.sha256(data).hexdigest()
        assets = {
            part: {"size": len(contents), "digest": hashlib.sha256(contents).hexdigest()}
            for part, contents in parts.items()
        }
        build = SimpleNamespace(iso_name=name, assets=assets, size=len(data),
                                pieces=list(parts), project_mirrors=True)
        job = core.Job(build, self.folder, expected_sha256=checksum)
        ranges = core.ParallelDownload(job, checksum)
        ranges.cache.mkdir()
        for part, contents in parts.items():
            (ranges.cache / f"{part}.0").write_bytes(contents)

        with patch.object(core.shutil, "disk_usage", return_value=SimpleNamespace(free=len(data))), patch.object(
            core.ParallelDownload, "sources"
        ) as mirrors, patch.object(job, "_download") as download:
            self.assertEqual(Path(job.run()).read_bytes(), data)
        mirrors.assert_not_called()
        download.assert_not_called()


if __name__ == "__main__":
    unittest.main()
