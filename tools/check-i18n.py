"""Audit translated strings in the native Live interface and its embedded resources."""
import json
import re
from pathlib import Path

CYR = re.compile("[А-Яа-яЁё]")
missing = {}
seen = set()


def need(s, where):
    if not isinstance(s, str) or not CYR.search(s):
        return
    if s == "Язык · Language · Język · Idioma":  # All languages share the selector.
        return
    seen.add(s)
    tr = STRINGS.get(s)
    lacks = [l for l in ("en", "pl", "es") if not tr or not tr.get(l)]
    if lacks:
        missing.setdefault(s, (where, lacks))


ui = Path(__file__).resolve().parents[1] / "src/installer/ui"
resources = json.loads((ui / "resources/catalog.json").read_text(encoding="utf-8"))
STRINGS = resources["strings"]
for path in sorted((ui / "src").glob("*.rs")):
    source = path.read_text(encoding="utf-8").split("#[cfg(test)]"+chr(10)+"mod ", 1)[0]
    for match in re.finditer(r'"(?:[^"\\\n]|\\.)*"', source):
        if CYR.search(match[0]):
            need(json.loads(match[0]), f"{path.name}:{source.count(chr(10), 0, match.start()) + 1}")
for key in ("titles", "pages", "slides", "steps", "mood", "subtitle", "tip"):
    def walk(value):
        if isinstance(value, dict):
            for item in value.values():
                walk(item)
        elif isinstance(value, list):
            for item in value:
                walk(item)
        else:
            need(value, key)
    walk(resources[key])

# keyboard layout variant descriptions, shown through tr() on the Region page

for _code, _name, _variant in resources["keyboards"]:
    need(_variant, f"catalog.json keyboards {_code}")

for s, (where, lacks) in sorted(missing.items(), key=lambda kv: kv[1][0]):
    print(f"MISSING {','.join(lacks)}  {where}  {s[:90]!r}")
print(f"I18N CHECK: {len(seen)} Russian strings checked, {len(missing)} untranslated")
