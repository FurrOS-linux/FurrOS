import ast
import re
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import furros_dl_i18n as i18n  # noqa: E402


def markup(text):
    return sorted(re.findall(r"\{\d[^}]*\}|</?\w+>", text))


class GermanTests(unittest.TestCase):
    def test_german_is_offered(self):
        self.assertIn(("de", "Deutsch"), i18n.LANGS)
        for table in i18n.FMT.values():
            self.assertTrue(table["de"], table)

    def test_every_text_is_translated_and_keeps_its_markup(self):
        gui = Path(i18n.__file__).with_name("furros_downloader_gui.py")
        strings = {
            node.args[1].value
            for node in ast.walk(ast.parse(gui.read_bytes()))
            if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
            and node.func.id == "T" and len(node.args) == 2
            and isinstance(node.args[1], ast.Constant)
        }
        self.assertTrue(strings)
        self.assertFalse((set(i18n.TR) | strings) - i18n.TR_DE.keys())
        for english, german in i18n.TR_DE.items():
            self.assertTrue(german.strip(), english)
            self.assertEqual(markup(german), markup(english), english)

    def test_german_dialog_tables_keep_format_fields(self):
        for module in ("boot", "localqa", "nousb"):
            path = Path(i18n.__file__).with_name(f"furros_dl_{module}_ui.py")
            tables = {
                node.targets[0].id: ast.literal_eval(node.value)
                for node in ast.parse(path.read_bytes()).body
                if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
                and node.targets[0].id in {"LANG_INDEX", "TEXT", "LABELS", "DETAILS"}
            }
            langs = tables.pop("LANG_INDEX")
            self.assertIn("TEXT", tables)
            for table in tables.values():
                for key, row in table.items():
                    with self.subTest(module=module, key=key):
                        german = row[langs["de"]]
                        self.assertTrue(german.strip())
                        self.assertEqual(german.count("{}"), row[langs["en"]].count("{}"))

    def test_every_language_has_every_number_format(self):
        for key, table in i18n.FMT.items():
            for code, _ in i18n.LANGS:
                self.assertIn(code, table, key)
        self.assertEqual(i18n.FMT["eta"]["de"].format(3, 7), " · noch ~3 Min. 07 s")


if __name__ == "__main__":
    unittest.main()
