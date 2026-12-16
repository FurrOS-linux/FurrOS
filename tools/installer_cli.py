"""Read-only CLI helpers for Rust installer tests. Never shipped in Live."""
import json
import os
from pathlib import Path
import subprocess

import catalog

TARGET = Path(os.environ.get("CARGO_TARGET_DIR", Path(__file__).resolve().parents[1] / "src/installer/rust/target"))
BINARY = TARGET / "debug" / ("furros-installer-backend.exe" if os.name == "nt" else "furros-installer-backend")

PLAN_FIELDS = ("mode", "disk", "root_part", "boot_part", "esp", "manual_luks_format",
               "desktop", "kernel", "apps", "live_apps", "offline", "autologin", "encrypt",
               "swap", "swap_size_mb", "filesystem", "ui_lang", "layouts")


class PlanningError(Exception):
    pass


def call(operation, data):
    try:
        process = subprocess.run([str(BINARY), operation], input=json.dumps(data).encode(),
                                 capture_output=True, timeout=1800 if operation == "--check-cache" else 30)
        if process.returncode:
            raise PlanningError(process.stderr.decode("utf-8", "replace").strip() or "Installer planner failed")
        return json.loads(process.stdout)
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        raise PlanningError("Cannot run installer planner") from exc


def account(plan):
    return call("--account", dict(username=plan["username"], fullname=plan.get("fullname", plan["username"]),
                                   lock_root=plan.get("lock_root", True)))


def validate(plan, uefi, keep_windows=None):
    # Credentials, unrelated GUI state and execution state never cross this boundary.
    fields = {key: plan[key] for key in PLAN_FIELDS if key in plan}
    if plan.get("shrink") is not None:
        shrink = plan["shrink"]
        if not isinstance(shrink, dict):
            raise PlanningError("Invalid shrink request")
        fields["shrink"] = {key: shrink.get(key) for key in ("part", "bytes")}
    options = dict(desktops=[d["id"] for d in catalog.DESKTOPS],
                   keyboards=sorted(catalog.KEYBOARD_CODES), kernels=sorted(catalog.KERNEL_IDS),
                   offline_desktop=catalog.OFFLINE_DESKTOP,
                   apps=[b["id"] for b in catalog.APP_BUNDLES],
                   live_apps=[b["id"] for b in catalog.APP_BUNDLES
                              if b.get("group") in (None, "bypass") or b["id"] == "browser-chromium"])
    return call("--validate-plan", dict(plan=fields, uefi=uefi, catalog=options, keep_windows=keep_windows))


def packages(plan, gpu, bundles, bios):
    fields = {k: plan[k] for k in ("desktop", "kernel", "locale", "ui_lang", "encrypt", "offline") if k in plan}
    return call("--selected-packages", dict(plan=fields, gpu=gpu, bios=bios,
                                           bundles=[bundle["id"] for bundle in bundles]))


def largest_gap(gaps, unit):
    result = call("--largest-gap", {"gaps": gaps, "unit": unit})
    return tuple(result["range"] or (0, -1))
