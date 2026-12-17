import hashlib
import unittest
from unittest.mock import MagicMock, patch

import mirror_status


class MirrorStatusTests(unittest.TestCase):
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
