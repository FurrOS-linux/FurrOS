import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import MagicMock, patch

import mirror_status


class MirrorStatusTests(unittest.TestCase):
    def test_defaults_only_track_the_stable_release(self):
        images = mirror_status.IMAGES
        self.assertEqual(len(images), 2)
        self.assertEqual({tag for tag, _, _ in images.values()}, {"4.3.2.1-r4"})
        self.assertEqual({name for _, name, _ in images.values()}, set(mirror_status.SAMPLES))

    def test_candidate_uses_the_rc_path_and_canonical_filename(self):
        manifest = Path(__file__).with_name("images-1.0-beta.4.6.json")
        images, samples = mirror_status.preview_images(manifest)
        tag = json.loads(manifest.read_bytes())["tag"]
        self.assertEqual(len(images), 3)
        for label, (_, name, size) in images.items():
            self.assertNotIn(label, mirror_status.IMAGES)
            self.assertNotIn("-rc", name)
            with patch.object(mirror_status, "check_range", return_value="ok") as check:
                self.assertEqual(mirror_status.probe(("one.test", label), images, samples), "ok")
                self.assertEqual(check.call_count, 3)
                self.assertEqual(check.call_args.args[0],
                                 f"https://one.test/downloads/releases/{tag}/{name}-x86_64.iso")
                self.assertEqual(check.call_args.args[1], size)

    def test_ignore_unpublished_candidates_and_reject_bad_samples(self):
        with tempfile.TemporaryDirectory() as tmp:
            doc = Path(__file__).with_name("images-1.0-beta.4.6.json")
            data = json.loads(doc.read_bytes())
            with patch.object(mirror_status, "check_range", return_value="ok"):
                mirror_status.main(Path(tmp))
                page = Path(tmp, "index.html")
                self.assertNotIn("4.6-rc", page.read_text(encoding="utf-8"))
                mirror_status.main(Path(tmp), doc)
                self.assertIn("4.6-rc", page.read_text(encoding="utf-8"))
            bad = Path(tmp, "invalid.json")
            row = data["furros-1.0-beta.4.6-x86_64.iso"]
            row["samples"][2][0] = row["length"] - 50
            bad.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                mirror_status.preview_images(bad)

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
                if status == 200:
                    reply.read.assert_not_called()

    def test_all_published_images_have_three_in_bounds_samples(self):
        for _, name, size in mirror_status.IMAGES.values():
            samples = mirror_status.SAMPLES[name]
            self.assertEqual(len({offset for offset, _ in samples}), 3)
            for offset, digest in samples:
                self.assertLessEqual(offset + mirror_status.SAMPLE_SIZE, size)
                self.assertRegex(digest, r"^[0-9a-f]{64}$")
