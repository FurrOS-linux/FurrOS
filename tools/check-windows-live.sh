#!/usr/bin/env bash
# Read-only. Run as root inside a Live guest started with furros_keep_windows.
set -euo pipefail
export LC_ALL=C
test -d /run/archiso
test -d /sys/firmware/efi
cd /usr/lib/furros/installer
python3 - <<'PY'
import os
import secrets
import subprocess as sp
import json

def call(mode, payload):
    raw = sp.check_output(["./furros-installer-backend", mode],
                          input=json.dumps(payload).encode(), stderr=sp.PIPE)
    return json.loads(raw)


if os.geteuid():
    raise SystemExit("Run the Live preflight as root")
context = call("--keep-windows", {})
if not context:
    raise SystemExit("The Live boot did not enter the protected Windows mode")
disk = context["disk"]
source = context["source"]
print(f"Verified RAM boot. Windows source {source}, PARTUUID {context['partuuid']}, disk {disk}")
rows = call("--scan", {})
assert [row["path"] for row in rows] == [disk], rows
assert any(part["path"] == source for part in rows[0]["parts"])
assert all("room" not in part for part in rows[0]["parts"])
esp = [part["path"] for part in rows[0]["parts"] if part["fstype"] == "vfat"
       and str(part["parttype"]).lower() == "c12a7328-f81f-11d2-ba4b-00a0c93ec93b"]
assert esp, "No EFI partition found on the Windows disk"
expected_esp = os.environ.get("FURROS_QA_ESP")
if expected_esp:
    assert expected_esp in esp, esp
    esp = expected_esp
elif len(esp) == 1:
    esp = esp[0]
else:
    raise SystemExit("Multiple ESPs available. Pass FURROS_QA_ESP for this test.")
before = sp.check_output(["sfdisk", "-d", disk])
plan = dict(
    mode="alongside", disk=disk, esp=esp, offline=True, desktop="xfce", kernel="linux",
    filesystem="btrfs", layout_toggle="grp:alt_shift_toggle", layouts=["us"],
    username="furqa", password=secrets.token_hex(16),
)
for name, changes in (
    ("whole", dict(mode="whole")),
    ("manual", dict(mode="manual", root_part=source)),
    ("shrink", dict(shrink=dict(part=source, bytes=24 << 30))),
    ("different disk", dict(disk="/dev/not-the-windows-disk")),
    ("source as EFI", dict(esp=source)),
    ("untrusted worker override", {"_keep_windows": None}),
):
    try:
        call("--preflight", dict(plan, **changes))
    except sp.CalledProcessError as error:
        assert error.returncode == 2 and error.stderr.strip(), error
        print(f"PASS rejected {name}: {error}")
    else:
        raise AssertionError(f"Incorrectly accepted {name}")
call("--preflight", plan)
assert call("--keep-windows", {}) == context
free = call("--free-space", disk)
if free["bytes"] < 20 << 30:
    raise SystemExit("Windows Disk Management must leave at least 20 GiB unallocated")
first, last = free["range"]
request = dict(disk=disk, first=first, last=last, unit=free["unit"], inside=True,
               preserve=json.loads(sp.check_output(["sfdisk", "-J", disk]))["partitiontable"], windows_uuid=context["partuuid"],
               windows_node=source, esp=esp)
recipe = call("--alongside", request)
assert recipe["cmd"][0] == "sgdisk"
assert source not in recipe["cmd"], recipe
assert sp.check_output(["sfdisk", "-d", disk]) == before
print("NO_USB_PREFLIGHT_OK")
PY
