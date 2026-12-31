#!/usr/bin/env python3
"""Compare the native CLI with the two original pure routing decisions."""
from pathlib import Path
from itertools import product
import runpy
import subprocess
import sys
import tempfile


def compare(binary):
    root = Path(__file__).resolve().parents[2]
    stage = runpy.run_path(str(root / "migrate_all.py"))["stage"]
    route = runpy.run_path(str(root / "channel_47.py"))["route"]
    versions = [
        "1.0", "1.0-beta.1", "1.0-beta.2.0", "1.0-beta.3.2", "1.0-beta.4",
        "1.0-beta.4.0", "1.0-beta.4.2", "1.0-beta.4.3", "1.0-beta.4.3.2",
        "1.0-beta.4.3.2.1", "1.0-beta.4.5", "1.0-beta.4.6", "1.0-beta.4.7",
        "1.0-beta.4.7-rc2", "26.04", "1.0-beta.5", "", "1.0-beta.4.2.",
    ]
    systems = [("furros", like) for like in ["", "arch", "ubuntu", "arch ubuntu", "debian"]]
    systems += [("arch", ""), ("ubuntu", "ubuntu"), ("other", "arch")]
    total = 0
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "os-release"
        for (name, like), version in product(systems, versions):
            text = (f'ID={name}\nID_LIKE="{like}"\nVERSION_ID="{version}"\n'
                    'BUILD_ID=rolling\nVERSION_CODENAME=resolute\nFURROS_VERSION=1.0-beta.4.6\n')
            path.write_text(text)
            for target, pending, done, other in product(("46", "47"), (False, True), (False, True), (False, True)):
                route.__globals__["old"].early_native = lambda _fields, early=other: early
                try:
                    expected = stage(text, pending, done, other) if target == "46" else route(text, pending, done)
                except (ValueError, RuntimeError, SystemExit) as exc:
                    expected = str(exc)
                flags = ["--interrupted", "--complete", "--retry" if target == "46" else "--early-native"]
                args = [flag for flag, enabled in zip(flags, (pending, done, other)) if enabled]
                run = subprocess.run([binary, "route", target, path, *args], text=True,
                                     timeout=5, capture_output=True, stdin=subprocess.DEVNULL)
                ok = expected in {"arch", "legacy", "done", "ubuntu", "r4", "current"}
                seen = run.stdout.strip() if ok else run.stderr.strip().removeprefix("Проверка остановлена. ")
                if seen != expected or run.returncode != (0 if ok else 1):
                    raise ValueError((text, target, args, expected, seen, run.returncode))
                total += 1
    print(f"{total} route results, messages and exit codes agree")


if __name__ == "__main__":
    compare(Path(sys.argv[1]).resolve(strict=True))
