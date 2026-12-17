#!/usr/bin/env python3
"""Boot the ISO's kernel and initrd with a serial QA shell in a diskless guest."""

import argparse
from pathlib import Path
import re
import sys

import pexpect


def smoke(iso, casper, log):
    args = [
        "-accel", "kvm", "-m", "5120", "-smp", "2",
        "-nodefaults", "-display", "none", "-device", "VGA",
        "-serial", "stdio", "-nic", "none", "-no-reboot",
        "-drive", f"file={iso},media=cdrom,format=raw,readonly=on",
        "-kernel", str(casper / "vmlinuz"), "-initrd", str(casper / "initrd"),
        "-append", "boot=casper console=tty0 console=ttyS0,115200n8 "
        "systemd.debug_shell=ttyS0 systemd.mask=serial-getty@ttyS0.service",
    ]
    with log.open("w", encoding="utf-8") as output:
        with pexpect.spawn("qemu-system-x86_64", args, encoding="utf-8",
                           codec_errors="replace", timeout=600) as vm:
            vm.logfile_read = output
            vm.expect(r"root@[^\r\n]+[#] ")
            vm.sendline(
                "timeout 180 sh -ec '"
                "until systemctl is-active --quiet display-manager && id furry >/dev/null 2>&1; "
                "do sleep 2; done; "
                "test -f /usr/share/furros/ubuntu-live; "
                "test \"$(findmnt -no FSTYPE /)\" = overlay; "
                "audit=$(dpkg --audit); test -z \"$audit\"; "
                "/usr/lib/furros/installer/furros-installer-backend --version | grep -q protocol=1; "
                "test -x /usr/lib/furros/update-center/center.py; "
                "test -x /usr/local/bin/furros-control-center"
                "'; printf '\\nFURROS_LIVE_RESULT=%s\\n' \"$?\""
            )
            # The guest tty and pexpect's PTY can each expand LF to CRLF.
            vm.expect(re.compile(r"\nFURROS_LIVE_RESULT=([0-9]+)\r*\n"))
            if vm.match[1] != "0":
                raise RuntimeError(f"Live guest checks returned {vm.match[1]}")
            print("Casper booted offline and reached the Live display manager.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("casper", type=Path)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    try:
        smoke(args.iso, args.casper, args.log)
    except (OSError, RuntimeError, pexpect.ExceptionPexpect) as error:
        print(f"Live smoke test failed. See {args.log}. {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
