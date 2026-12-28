"""Verify language changes on the next desktop login, including old settings."""
from importlib.util import find_spec
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "src"
BIN = ROOT / "profile/airootfs/usr/local/bin"


class SessionLanguage(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(os.environ, {
            "LANGUAGE": "", "LC_ALL": "", "LC_MESSAGES": "", "LANG": "",
        }))
        self.lang = runpy.run_path(str(SRC / "furros_language.py"))["ui_lang"]

    def test_explicit_session_precedes_installer(self):
        with patch.object(Path, "read_text", return_value="UI_LANG=ru\n") as settings:
            os.environ["LANG"] = "en_US.UTF-8"
            self.assertEqual(self.lang(), "en")
            os.environ["LC_MESSAGES"] = "es_ES.utf8"
            self.assertEqual(self.lang(), "es")
            os.environ["LC_ALL"] = "pl_PL.UTF-8"
            self.assertEqual(self.lang(), "pl")
            os.environ["LANGUAGE"] = "it:DE-at:en"
            self.assertEqual(self.lang(), "de")
            settings.assert_not_called()

    def test_c_locale(self):
        with patch.object(Path, "read_text", return_value="UI_LANG=ru\n"):
            for name in ("C", "POSIX", "C.UTF-8"):
                os.environ["LANG"] = name
                self.assertEqual(self.lang(), "en")

    def test_fallback_without_message_locale(self):
        for text, expected in (('UI_LANG="ru"\n', "ru"), ("UI_LANG=de\n", "de"),
                               ("UI_LANG=bogus\n", "en"), ("DESKTOP=xfce\n", "en")):
            with patch.object(Path, "read_text", return_value=text):
                self.assertEqual(self.lang(), expected)
        with patch.object(Path, "read_text", side_effect=OSError):
            self.assertEqual(self.lang(), "en")

    @unittest.skipUnless(find_spec("PySide6"), "requires Qt bindings")
    def test_installed_apps_follow_the_new_language(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        lib = root / "usr/lib/furros"
        plan = {
            "furros_language.py": SRC / "furros_language.py",
            "academy/furros_lapa.py": SRC / "academy/furros_lapa.py",
            "academy/furros_academy.py": SRC / "academy/furros_academy.py",
            "academy/furros_achievements.py": SRC / "academy/furros_achievements.py",
            "academy/refresh_tray.py": SRC / "academy/refresh_tray.py",
            "update-center/center.py": SRC / "update-center/center.py",
        }
        for destination, source in plan.items():
            (lib / destination).parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(source, lib / destination)
        report = root / "usr/local/bin/furros-report-gui"
        report.parent.mkdir(parents=True)
        shutil.copyfile(BIN / report.name, report)
        # Each launcher must find the shared module independently, even without
        # the source tree on the Python path.
        def load(path):
            with patch.object(sys, "path", sys.path.copy()):
                old = sys.modules.pop("furros_language", None)
                try:
                    app = runpy.run_path(str(path))
                    self.assertEqual(Path(sys.modules["furros_language"].__file__),
                                     lib / "furros_language.py")
                    return app
                finally:
                    sys.modules.pop("furros_language", None)
                    if old is not None:
                        sys.modules["furros_language"] = old

        for requested, old in (("en", "ru"), ("ru", "en"), ("de", "ru"), ("pl", "ru"), ("es", "ru")):
            with self.subTest(requested=requested):
                os.environ["LANG"] = requested + ".UTF-8"
                with patch.object(Path, "read_text", return_value=f"UI_LANG={old}\n"):
                    for app in ("furros_lapa", "furros_academy"):
                        self.assertEqual(load(lib / f"academy/{app}.py")["ui_lang"](), requested)
                    self.assertEqual(load(report)["L"], requested)
                    updater = load(lib / "update-center/center.py")
                    self.assertEqual(updater["tr"]("title"), updater["COPY"]["title"][requested == "ru"])

    @unittest.skipUnless(shutil.which("bash"), "requires Bash")
    def test_pacman_hint(self):
        for locale, sample in (("C", "Lapa's tip"), ("de", "Lapas Tipp"), ("it:ru", "Подсказка"),
                               ("pl", "Łap"), ("es", "Pista de Lapa")):
            with self.subTest(locale=locale):
                env = dict(os.environ, LANGUAGE=locale, LANG="en_US.UTF-8")
                result = subprocess.run(["bash", str(BIN / "furros-pacman-hint")], env=env,
                                        capture_output=True, encoding="utf-8", check=True)
                self.assertIn(sample, result.stdout)
