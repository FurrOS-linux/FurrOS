"""Shared interface strings and frame behavior on systems without a Windows shell."""
import ast
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import furros_dl_i18n as d


class DownloaderTranslations(unittest.TestCase):
    def test_ui_messages_and_dialogue_in_all_languages(self):
        module = ast.parse((ROOT / "furros_downloader_gui.py").read_text(encoding="utf-8"))
        strings = [n.args[1].value for n in ast.walk(module) if isinstance(n, ast.Call)
                   and getattr(n.func, "id", None) == "T" and len(n.args) == 2 and isinstance(n.args[1], ast.Constant)]
        for node in ast.walk(module):
            if isinstance(node, ast.Assign) and getattr(node.targets[0], "id", None) in ("BEATS", "TIPS"):
                strings.extend(row[-1] for row in ast.literal_eval(node.value))
        self.assertGreater(len(strings), 90)
        for key in strings:
            with self.subTest(key=key):
                self.assertIn(key, d.TR)
                self.assertIn(key, d.TR_DE)
                self.assertEqual(len(d.TR[key]), 2)
                for text in (*d.TR[key], d.TR_DE[key]):
                    self.assertTrue(text)
                    self.assertEqual(key.count("{0}"), text.count("{0}"))

    def test_format_placeholders(self):
        codes = set(dict(d.LANGS))
        for key, localized in d.FMT.items():
            with self.subTest(key=key):
                self.assertEqual(codes, set(localized))
                for fmt in localized.values():
                    self.assertIsInstance(fmt.format(1, 2), str)
