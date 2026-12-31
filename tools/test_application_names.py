from configparser import ConfigParser
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]
PRIMARY = "Desktop Entry"
LOCALES = ("ru", "de", "pl", "es")


def desktop(file):
    doc = ConfigParser(interpolation=None)
    doc.optionxform = str
    with file.open(encoding="utf-8") as source:
        doc.read_file(source)
    return doc


class ApplicationNames(unittest.TestCase):
    def test_application_names_actions_and_descriptions(self):
        for folder in ("src/update-center", "profile/airootfs/usr/share/applications"):
            files = sorted((ROOT / folder).glob("furros*.desktop"))
            self.assertTrue(files)
            for path in files:
                with self.subTest(path=path.name):
                    doc = desktop(path)
                    for section in doc.sections():
                        row = doc[section]
                        self.assertTrue(row["Name"].strip())
                        for key in ("Name", "GenericName", "Comment"):
                            if key in row:
                                for locale in LOCALES:
                                    self.assertTrue(row.get(f"{key}[{locale}]", "").strip(), (section, key, locale))

    def test_lapa_autostart_entry_is_translated(self):
        row = desktop(ROOT / "profile/airootfs/etc/xdg/autostart/furros-lapa.desktop")[PRIMARY]
        for key in ("Name", "Comment"):
            for locale in LOCALES:
                with self.subTest(key=key, locale=locale):
                    self.assertTrue(row.get(f"{key}[{locale}]", "").strip())

    def test_control_center_actions_open_matching_sections(self):
        folder = ROOT / "src/update-center"
        doc = desktop(folder / "furros-control-center.desktop")
        main = doc[PRIMARY]
        keywords = main["Keywords"].casefold().split(";")
        for term in ("language", "язык", "sprache", "idioma", "język"):
            self.assertIn(term, keywords)
        actions = main["Actions"].rstrip(";").split(";")
        self.assertEqual(len(actions), len(set(actions)))
        self.assertCountEqual(doc.sections(), [PRIMARY, *["Desktop Action " + key for key in actions]])
        for key in actions:
            action = doc["Desktop Action " + key]
            self.assertEqual(action["Exec"], f"{main['Exec']} --section {key}")
            if key not in {"system", "updates"}:
                shortcut = desktop(folder / f"furros-section-{key}.desktop")[PRIMARY]
                self.assertEqual(shortcut["Exec"], action["Exec"])
                self.assertEqual(shortcut["Name"], action["Name"])
                for locale in LOCALES:
                    self.assertEqual(shortcut[f"GenericName[{locale}]"], main[f"Name[{locale}]"])
                    self.assertEqual(shortcut[f"Name[{locale}]"], action[f"Name[{locale}]"])
