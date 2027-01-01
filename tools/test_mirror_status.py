import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import MagicMock, patch

import mirror_status


class MirrorStatusTests(unittest.TestCase):
    def test_latest_arch_pair(self):
        images, samples = mirror_status.release_images(mirror_status.MANIFEST)
        self.assertEqual(set(images), {"Beta 5 · Arch Lite", "Beta 5 · Arch Offline"})
        for label, (version, name, size) in images.items():
            self.assertEqual(version, "1.0-beta5")
            with patch.object(mirror_status, "check_range", return_value="ok") as check:
                self.assertEqual(mirror_status.probe(("one.test", label), images, samples), "ok")
                self.assertEqual(check.call_count, 3)
                self.assertEqual(check.call_args.args[0],
                                 f"https://one.test/downloads/releases/v1.0-beta5/{name}-x86_64.iso")
                self.assertEqual(check.call_args.args[1], size)

    def test_reject_retired_releases_and_bad_samples(self):
        with tempfile.TemporaryDirectory() as tmp:
            with patch.object(mirror_status, "check_range", return_value="ok") as check:
                mirror_status.main(Path(tmp))
                self.assertEqual(check.call_count, 18)
                page = Path(tmp, "index.html").read_text(encoding="utf-8")
                self.assertNotIn("4.6", page)
                self.assertNotIn("4.3.2.1", page)
                self.assertIn("Beta 5 · Arch Lite", page)
                self.assertNotIn("4.7 · Arch", page)
            for version in ("4.6", "4.7"):
                old = Path(__file__).with_name(f"images-1.0-beta.{version}.json")
                with self.assertRaises(ValueError):
                    mirror_status.release_images(old)
            bad = Path(tmp, "invalid.json")
            data = json.loads(mirror_status.MANIFEST.read_bytes())
            row = data["furros-1.0-beta5-x86_64.iso"]
            row["samples"][2][0] = row["length"] - 50
            bad.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                mirror_status.release_images(bad)

    def test_range_responses(self):
        size = 100_000
        url = "https://mirror.invalid/image.iso"
        data = b"x" * mirror_status.SAMPLE_SIZE
        digest = hashlib.sha256(data).hexdigest()
        offset = 50_000
        end = offset + len(data) - 1
        cases = [
            (206, {"Content-Range": f"bytes {offset}-{end}/{size}"}, data, "ok"),
            (206, {"Content-Range": f"bytes {offset}-{end}/{size}"}, data[:-1] + b"y", "mismatch"),
            (206, {"Content-Range": f"bytes {offset}-{end}/{size}"}, data[:-1], "bad"),
            (206, {"Content-Range": f"bytes {offset}-{end}/{size + 1}"}, data, "bad"),
            (200, {"Content-Length": str(size)}, data, "full"),
            (200, {"Content-Length": str(size + 1)}, data, "bad"),
        ]
        for status, headers, body, expected in cases:
            with self.subTest(status=status, headers=headers, state=expected):
                reply = MagicMock(status=status, headers=headers)
                reply.geturl.return_value = url
                reply.read.return_value = body
                reply.__enter__.return_value = reply
                with patch.object(mirror_status.DIRECT, "open", return_value=reply) as request:
                    self.assertEqual(mirror_status.check_range(url, size, offset, digest), expected)
                self.assertEqual(request.call_args.args[0].get_header("Range"), f"bytes={offset}-{end}")
                self.assertEqual(request.call_args.kwargs["timeout"], mirror_status.RANGE_TIMEOUT)
                if status == 200:
                    reply.read.assert_not_called()

    def test_timed_out_mirror_fails_without_sampling_the_remaining_offsets(self):
        images, samples = mirror_status.release_images(mirror_status.MANIFEST)
        with patch.object(mirror_status.DIRECT, "open", side_effect=TimeoutError) as request:
            self.assertEqual(mirror_status.probe(("one.test", next(iter(images))), images, samples), "bad")
            request.assert_called_once()

    def test_all_published_images_have_three_in_bounds_samples(self):
        images, ranges = mirror_status.release_images(mirror_status.MANIFEST)
        self.assertEqual(set(ranges), {name for _, name, _ in images.values()})
        for _, name, size in images.values():
            samples = ranges[name]
            self.assertEqual(len(samples), 3)
            self.assertEqual(len({offset for offset, _ in samples}), 3)
            for offset, digest in samples:
                self.assertGreaterEqual(offset, 0)
                self.assertLessEqual(offset + mirror_status.SAMPLE_SIZE, size)
                self.assertRegex(digest, r"^[0-9a-f]{64}$")
