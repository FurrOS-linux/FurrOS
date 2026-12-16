"""Network gating tests for the Live installer."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools/furros_data"))
import mirrors


class NetworkTests(unittest.TestCase):
    def test_checks_enabled_mirrors_without_modifying_them(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "mirrorlist"
            original = "# Server = https://off/$repo\nServer = https://one/$repo\nServer = https://two/$repo\n"
            path.write_text(original)
            with patch.object(mirrors, "probe", return_value=None) as probe:
                self.assertFalse(mirrors.check_connection(path))
                self.assertEqual(probe.call_count, 2)
            with patch.object(mirrors, "probe", side_effect=lambda url, _: 0.1 if "two" in url else None):
                self.assertTrue(mirrors.check_connection(path))
            self.assertEqual(path.read_text(), original)

if __name__ == "__main__":
    unittest.main()
