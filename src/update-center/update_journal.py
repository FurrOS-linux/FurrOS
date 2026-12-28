#!/usr/bin/env python3
"""Persist the last FurrOS update stage without modifying package-manager locks."""

import argparse
import json
import os
from pathlib import Path
import stat
import tempfile
import time


LOCK = Path("/run/furros-update")
CHANNEL_LOCK = Path("/run/furros-release-channel.lock")
BOOT_ID = Path("/proc/sys/kernel/random/boot_id")
STATE = Path("/var/lib/furros-update")
JOURNAL = STATE / "last.json"


HISTORY_LIMIT = 30


def save(path, record):
    with tempfile.NamedTemporaryFile(mode="w", dir=STATE, delete=False, encoding="utf-8") as file:
        staged = Path(file.name)
        try:
            json.dump(record, file, ensure_ascii=False)
            file.write("\n")
            file.flush()
            os.fchmod(file.fileno(), 0o644)
            os.fsync(file.fileno())
            staged.replace(path)
        finally:
            staged.unlink(missing_ok=True)
    fd = os.open(STATE, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def store(record):
    save(JOURNAL, record)


def read_record(path, default):
    if not path.exists():
        return default
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 2 * 1024 * 1024:
        raise ValueError(f"Invalid journal file {path}")
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, type(default)):
        raise ValueError(f"Invalid update record {path}")
    return value


def history():
    latest = read_record(JOURNAL, {})
    past = read_record(STATE / "history.json", [])
    entries = ([latest] if latest else []) + [
        item for item in past if isinstance(item, dict) and item.get("id") != latest.get("id")
    ]
    return entries[:HISTORY_LIMIT]


def summary(entry):
    when = time.strftime("%Y-%m-%d %H:%M", time.localtime(entry.get("started", 0)))
    status = entry.get("result")
    stages = entry.get("stages", [])
    if status == "running" and entry.get("boot_id") != BOOT_ID.read_text().strip():
        status = "interrupted before reboot"
    values = [when, entry["base"], status]
    if "status" in entry:
        values.append(f'code={entry["status"]}')
    if "signal" in entry:
        values.append(f'signal={entry["signal"]}')
    if stages:
        values.append(f'last={stages[-1]["name"]}')
    for stage in stages:
        if stage.get("name") in {"snapshot", "channel"} and stage.get("details"):
            values.append(f'{stage["name"]}={stage["details"][0]}')
    return "  ".join(values)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("init", "begin", "acknowledge", "stage", "finish", "status", "history"))
    parser.add_argument("values", nargs="*")
    args = parser.parse_args()
    if args.action == "history":
        records = history()
        print("\n".join(map(summary, records)) if records else "No update history.")
        return
    if args.action == "status":
        print(JOURNAL.read_text(encoding="utf-8") if JOURNAL.exists() else "No update journal.")
        return
    if os.geteuid() != 0:
        parser.exit(1, "The update journal requires root.\n")
    if args.action == "init":
        for directory in (LOCK, STATE):
            directory.mkdir(mode=0o755, exist_ok=True)
            if directory.is_symlink() or directory.stat().st_uid != 0 or directory.stat().st_mode & 0o022:
                parser.exit(1, f"Unsafe update directory: {directory}\n")
        # The unprivileged wrapper needs only a read descriptor for flock.
        fd = os.open(CHANNEL_LOCK, os.O_CREAT | os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW, 0o644)
        try:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or info.st_nlink != 1 or info.st_size:
                parser.exit(1, f"Unexpected channel lock: {CHANNEL_LOCK}\n")
            if stat.S_IMODE(info.st_mode) != 0o644:
                os.fchmod(fd, 0o644)
        finally:
            os.close(fd)
        return
    record = read_record(JOURNAL, {})
    if args.action == "acknowledge":
        if record.get("result") in {"running", "recovery-required"}:
            record.update(result="acknowledged", ended=int(time.time()))
            store(record)
        return
    if args.action == "begin":
        if record.get("result") == "recovery-required":
            parser.exit(1, "Boot verification failed. Repair the reported problem before rebooting, "
                           "then run furros-update --acknowledge-interrupted.\n")
        if record.get("result") == "running":
            parser.exit(1, "Previous update was interrupted. Run furros-update --status, "
                           "inspect the package manager and boot files, then use --acknowledge-interrupted.\n")
        if record:
            save(STATE / "history.json", history()[:HISTORY_LIMIT - 1])
        ident, base = args.values
        store(dict(id=ident, base=base, boot_id=BOOT_ID.read_text().strip(),
                   result="running", stages=[], started=int(time.time())))
        return
    ident, *values = args.values
    if record.get("id") != ident or record.get("result") != "running":
        parser.exit(1, "Update journal does not match the running operation.\n")
    if args.action == "stage":
        stage, *details = values
        record["stages"].append(dict(name=stage, details=details, time=int(time.time())))
    elif args.action == "finish":
        status, = map(int, values)
        result = "success" if status == 0 else "failed"
        if status and record["stages"] and record["stages"][-1]["name"] in {
            "boot-check-start", "initramfs", "dkms", "furrboot", "boot-mounts",
        }:
            result = "recovery-required"
        record.update(result=result, status=status, ended=int(time.time()))
        if status >= 128:
            record["signal"] = status - 128
    store(record)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, TypeError, OSError, OverflowError) as error:
        raise SystemExit(f"Could not read or write the update journal. {error}") from None
