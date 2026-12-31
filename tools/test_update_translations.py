"""Every message furros-update prints needs an exact msgid in each updater catalog."""
import json
from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[1]
UPDATER = ROOT / "profile/airootfs/usr/local/bin/furros-update"
CATALOGS = ROOT / "src/update/locale"
LOCALES = ("ru", "de", "pl", "es")
# gettext "…", gettext -- "…", error "…" and post_failure "$status" "…"; variables are not messages.
MESSAGE = re.compile(r'\b(?:gettext(?: --)?|error|post_failure "\$[^"]+") ("[^"$]+")')


def catalog(locale):
    entries, field, key = {}, None, None
    for line in (CATALOGS / f"{locale}.po").read_text(encoding="utf-8").splitlines():
        match = re.fullmatch(r'(?:(msgid|msgstr) )?(".*")', line)
        if not match:
            continue
        text = json.loads(match[2])
        field = match[1] or field
        if match[1] == "msgid":
            key = text
            if key in entries:
                raise ValueError(f"{locale}.po: duplicate msgid {key!r}")
            entries[key] = ""
        elif field == "msgid":
            del entries[key]
            key += text
            entries[key] = ""
        else:
            entries[key] += text
    entries.pop("", None)
    return entries


class UpdateTranslations(unittest.TestCase):
    def test_catalogs_match_updater_messages(self):
        messages = set(MESSAGE.findall(UPDATER.read_text(encoding="utf-8")))
        messages = {json.loads(message) for message in messages}
        self.assertTrue(messages)
        for locale in LOCALES:
            with self.subTest(locale=locale):
                entries = catalog(locale)
                translated = {key for key, value in entries.items() if value.strip()}
                self.assertEqual(sorted(messages - translated), [], "missing translations")
                self.assertEqual(sorted(set(entries) - messages), [], "messages the updater no longer prints")


if __name__ == "__main__":
    unittest.main()
