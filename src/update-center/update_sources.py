#!/usr/bin/python3 -I
"""Read-only update checks. Never pass an AUR command to a privileged process."""
from concurrent.futures import ThreadPoolExecutor
from datetime import date
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

UPDATER = "/usr/local/bin/furros-update"
YAY = "/usr/bin/yay"
FLATPAK = "/usr/bin/flatpak"
FREQUENCIES = {"daily": 1, "weekly": 7, "off": None}


def probe(args, timeout=40):
    result = subprocess.run(
        ["/usr/bin/timeout", "-k", "3", str(timeout), *args],
        env=dict(os.environ, LC_ALL="C", NO_COLOR="1"), text=True,
        stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=timeout + 6,
    )
    if args[0] == YAY and result.stderr.strip():
        raise ValueError("incomplete AUR check")
    if any(w in result.stderr.lower() for w in ("error:", "warning:", "failed to")):
        raise ValueError("incomplete check")
    return [s.strip("\r") for s in result.stdout.splitlines() if s.strip()]


def pacman():
    rows = probe([UPDATER, "--check"], 75)
    if len(rows) != 1 or not rows[0].isascii() or not rows[0].isdecimal():
        raise ValueError("invalid count")
    return int(rows[0])


def aur():
    if not os.access(YAY, os.X_OK):
        return "missing"
    if not os.getuid():
        return "skipped"
    try:
        rows = probe([YAY, "-Qua", "--quiet", "--color", "never"])
    except subprocess.CalledProcessError as error:
        # yay -Qua returns 1 with empty output for an empty update set.
        if error.returncode == 1 and not error.stdout and not error.stderr:
            return 0
        raise
    if any(not entry.isascii() or any(ch.isspace() for ch in entry) for entry in rows):
        raise ValueError("invalid AUR response")
    return len(set(rows))


def flatpak(scope):
    if not os.access(FLATPAK, os.X_OK):
        return "missing"
    if scope == "--user" and not os.getuid():
        return "skipped"
    remotes = probe([FLATPAK, "remotes", scope, "--show-disabled", "--columns=name,options"])
    if not remotes:
        return "unconfigured"
    if all("disabled" in remote.partition("\t")[2].split(",") for remote in remotes):
        return "disabled"
    rows = probe([FLATPAK, "remote-ls", scope, "--updates", "--columns=application,arch,branch"])
    if any(len(row.split("\t")) != 3 for row in rows):
        raise ValueError("invalid Flatpak response")
    return len(set(rows))


def check(operation):
    try:
        return operation()
    except (OSError, ValueError, subprocess.SubprocessError):
        return "unavailable"


def report():
    tasks = {"pacman": pacman, "aur": aur, "flatpak-user": lambda: flatpak("--user"),
             "flatpak-system": lambda: flatpak("--system")}
    with ThreadPoolExecutor(max_workers=len(tasks)) as pool:
        return dict(zip(tasks, pool.map(check, tasks.values())))


def location(key, fallback):
    parent = Path(os.environ.get(key) or Path.home() / fallback)
    if not parent.is_absolute():
        parent = Path.home() / fallback
    return parent / "furros"


def replace(path, text):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, mode="w", delete=False) as tmp:
        try:
            tmp.write(text + "\n")
            tmp.flush()
            os.fsync(tmp.fileno())
            tmp.close()
            os.replace(tmp.name, path)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


def schedule(action, today):
    if not os.getuid():
        raise ValueError("configure notifications as the desktop user")
    pref = location("XDG_CONFIG_HOME", ".config") / "update-frequency"
    stamp = location("XDG_STATE_HOME", ".local/state") / "last-update-check"
    if action in FREQUENCIES:
        replace(pref, action)
        return action
    if action == "record":
        replace(stamp, today.isoformat())
        return ""
    if action not in ("schedule", "due"):
        raise ValueError("invalid schedule")
    try:
        frequency = pref.read_text().strip()
    except FileNotFoundError:
        frequency = "daily"
    if frequency not in FREQUENCIES:
        raise ValueError("unknown update frequency")
    if action == "schedule":
        return frequency
    period = FREQUENCIES[frequency]
    if not period:
        return "skip"
    try:
        elapsed = (today - date.fromisoformat(stamp.read_text().strip())).days
    except (FileNotFoundError, ValueError):
        return "check"
    return "skip" if 0 <= elapsed < period else "check"


def main(args):
    if len(args) != 1:
        return 2
    action = args[0]
    if action in ("--sources", "--sources-json"):
        result = report()
        if action == "--sources-json":
            print(json.dumps(result, sort_keys=True))
            return 0
        for source, value in result.items():
            print(f"{source:<16} {value}")
        return int("unavailable" in result.values())
    try:
        value = schedule(action, date.today())
    except (OSError, ValueError) as error:
        print(f"FurrOS: {error}", file=sys.stderr)
        return 1
    if value:
        print(value)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
