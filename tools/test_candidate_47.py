import hashlib
from pathlib import Path
import tempfile
import unittest

import candidate_47 as candidate


class CandidateTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in candidate.IMAGES:
            data = name.encode()
            (self.root / name).write_bytes(data)
            (self.root / (name + ".sha256")).write_text(f"{hashlib.sha256(data).hexdigest()}  {name}\n")
        self.image = self.root / candidate.IMAGES[0]

    def test_inventory(self):
        self.assertEqual(len(candidate.check_images(self.root)), 2)
        report = candidate.plan()
        self.assertFalse(report["publish"])
        self.assertNotIn("apt", report)
        self.assertEqual(report["version"], (candidate.HERE.parent / "VERSION").read_text().strip())
        self.assertTrue(report["prerelease"])
        self.assertEqual(report["title"], "FurrOS 1.0-beta5 · ОТКРЫТЫЙ БЕТА-ТЕСТ")
        self.assertEqual(report["migration"], "FurrOS-Migrate-to-beta5.sh")
        self.assertEqual(report["downloader_name"], f"FurrOS-Downloader-beta5-{report['downloader_component']}.exe")
        self.assertEqual(set(report["images"]), {
            "furros-1.0-beta5-x86_64.iso", "furros-offline-1.0-beta5-x86_64.iso",
        })

    def test_old_or_extra_image(self):
        (self.root / "furros-1.0-beta.4.6-x86_64.iso").touch()
        with self.assertRaises(ValueError):
            candidate.check_images(self.root)

    def test_changed_bytes(self):
        self.image.write_bytes(b"other")
        with self.assertRaises(ValueError):
            candidate.check_images(self.root)

    def test_links(self):
        self.image.unlink()
        self.image.symlink_to(candidate.IMAGES[1])
        with self.assertRaises(ValueError):
            candidate.check_images(self.root)
