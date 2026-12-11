import hashlib
import io
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import furros_dl_core as core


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


if __name__ == "__main__":
    unittest.main()
