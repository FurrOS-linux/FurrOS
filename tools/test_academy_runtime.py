"""Use the same JS parser as the installed lesson reader, on both bases."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from importlib.util import find_spec
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
SCHOOL = ROOT / "src/academy"


@unittest.skipUnless(find_spec("PySide6"), "PySide6 is installed by the desktop test job")
class AcademyRuntime(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        sys.path.insert(0, str(SCHOOL))
        try:
            from academy_native import QApplication, Course
            import furros_academy
        finally:
            sys.path.pop(0)
        cls.app = QApplication.instance() or QApplication([])
        cls.reader = Course
        cls.entry = furros_academy

    def test_select_reader_before_starting_chromium(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(self.entry, "LINUX", True):
            root = Path(directory)
            self.assertFalse(self.entry.needs_native_reader(root))
            for name, value in (("proc/cmdline", "quiet nomodeset"),
                                ("proc/cmdline", "furros.live=safe"),
                                ("usr/share/furros/ubuntu-live", "1.0-beta.4.6"),
                                ("proc/sys/kernel/apparmor_restrict_unprivileged_userns", "1"),
                                ("proc/sys/kernel/unprivileged_userns_clone", "0"),
                                ("proc/sys/user/max_user_namespaces", "0")):
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(value + "\n", encoding="ascii")
                self.assertTrue(self.entry.needs_native_reader(root), name)
                path.unlink()
            card = root / "sys/bus/pci/devices/0000:01:00.0"
            card.mkdir(parents=True)
            (card / "class").write_text("0x030200\n")
            (card / "vendor").write_text("0x10de\n")
            for device in ("0x0a70", "0x0a72", "0x0a75"):
                (card / "device").write_text(device + "\n")
                self.assertTrue(self.entry.has_310m(root), device)
                self.assertFalse(self.entry.needs_native_reader(root), device)
            (card / "device").write_text("0x1c81\n")
            self.assertFalse(self.entry.has_310m(root))
            (root / "run/archiso").mkdir(parents=True)
            self.assertTrue(self.entry.needs_native_reader(root))

    def test_missing_browser_opens_reader_and_keeps_progress(self):
        # A separate process exercises the public entry point and the real Qt event loop.
        with tempfile.TemporaryDirectory() as directory:
            data = Path(directory)
            progress = data / "furros/school.json"
            progress.parent.mkdir()
            progress.write_text(json.dumps({"lang": "pl", "level": "lapa", "last": "home",
                                            "done": {"welcome": True}}), encoding="utf-8")
            capture = data / "school.png"
            result = subprocess.run(
                [sys.executable, "-B", "-c",
                 "import sys; sys.modules['PySide6.QtWebEngineWidgets'] = None; "
                 "import furros_academy; furros_academy.LINUX = False; sys.exit(furros_academy.main())",
                 "--screenshot", str(capture)],
                cwd=SCHOOL, timeout=30, capture_output=True,
                env=dict(os.environ, XDG_DATA_HOME=directory, QT_QPA_PLATFORM="offscreen",
                         FURROS_ROOT=str(ROOT / "profile/airootfs")))
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(b"using the Qt reader", result.stderr)
            from PySide6.QtGui import QImage
            image = QImage(str(capture))
            self.assertGreaterEqual(image.width(), 320)
            self.assertGreaterEqual(image.height(), 240)
            saved = json.loads(progress.read_text(encoding="utf-8"))
            self.assertEqual(saved["lang"], "pl")
            self.assertTrue(saved["done"]["welcome"])

    def test_load_chapters_and_complete_package_exercises(self):
        for apt in (False, True):
            with self.subTest(ubuntu=apt), tempfile.TemporaryDirectory() as directory:
                web = SCHOOL / "web"
                if apt:
                    web = shutil.copytree(web, Path(directory) / "web")
                    overlay = (ROOT / "ubuntu/academy-apt.js").read_bytes()
                    for part in (web / "content").glob("*.levels.js"):
                        with part.open("ab") as dest:
                            dest.write(overlay)
                course = self.reader(web)
                for lang in ("ru", "pl", "en", "es"):
                    level = course.load(lang)
                    self.assertEqual(bool(level.get("apt")), apt)
                    chapters = level["chapters"] + level["levels"]["pixie"]["chapters"] + level["levels"]["danyok"]["chapters"]
                    self.assertEqual(len({ch["id"] for ch in chapters}), 42)
                course.run_file("terminal.js")
                result = course.evaluate(r"""
                    JSON.stringify(["ru","pl","en","es"].map(language => {
                      const course = window.CONTENT[language], noop = () => {};
                      let pending = false, done = 0;
                      const shell = window.FurrTerminal.session("packages", course, noop, noop,
                        (_, password, count) => { pending = password; done = count; }, noop);
                      return course.missions.packages.map(line => {
                        shell.run(line.match(/<code>(.*?)<\/code>/)[1]);
                        if (pending) shell.run("practice");
                        return done;
                      });
                    }))
                """)
                self.assertEqual(json.loads(result.toString()), [[1, 2, 3, 4, 5]] * 4)
