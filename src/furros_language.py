"""Message language shared by the FurrOS desktop applications."""
import os
from pathlib import Path
import re


def _supported(value):
    for locale in value.split(":"):
        code = re.split(r"[_\-.@]", locale, maxsplit=1)[0].lower()
        if code in ("ru", "en", "de", "es", "pl"):
            return code
        if code in ("c", "posix"):
            return "en"
    return None


def ui_lang():
    # Keep the order used by Control Center. UI_LANG is the installer's fallback.
    for key in ("LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"):
        language = _supported(os.environ.get(key, ""))
        if language:
            return language
    try:
        settings = Path("/etc/furros/settings.conf").read_text(encoding="utf-8")
    except (OSError, UnicodeError):
        return "en"
    for line in settings.splitlines():
        if line.startswith("UI_LANG="):
            return _supported(line.partition("=")[2].strip().strip("\"'")) or "en"
    return "en"
