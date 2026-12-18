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
        self.assertEqual(set(i18n.TR_DE), set(i18n.TR))
        for english, german in i18n.TR_DE.items():
            self.assertTrue(german.strip(), english)
            self.assertEqual(markup(german), markup(english), english)

    def test_every_language_has_every_number_format(self):
        for key, table in i18n.FMT.items():
            for code, _ in i18n.LANGS:
                self.assertIn(code, table, key)
        self.assertEqual(i18n.FMT["eta"]["de"].format(3, 7), " · noch ~3 Min. 07 s")


if __name__ == "__main__":
    unittest.main()
