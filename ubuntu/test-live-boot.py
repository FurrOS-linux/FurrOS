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
        "-fw_cfg", f"name=opt/furros/live,file={Path(__file__).resolve().parents[1] / 'tools/test-live-session.sh'}",
        "-kernel", str(casper / "vmlinuz"), "-initrd", str(casper / "initrd"),
        "-append", "boot=casper noprompt console=tty0 console=ttyS0,115200n8 "
        "systemd.debug_shell=ttyS0 systemd.mask=serial-getty@ttyS0.service",
    ]
    with log.open("w", encoding="utf-8") as output:
        with pexpect.spawn("qemu-system-x86_64", args, encoding="utf-8",
                           codec_errors="replace", timeout=600) as vm:
            vm.logfile_read = output
            vm.expect(r"root@[^\r\n]+[#] ")
            vm.sendline(
                "modprobe qemu_fw_cfg && "
                "cat /sys/firmware/qemu_fw_cfg/by_name/opt/furros/live/raw >/run/furros-live-qa && "
                "timeout 300 bash /run/furros-live-qa ubuntu; "
                "printf '\\nFURROS_LIVE_RESULT=%s\\n' \"$?\""
            )
            # The guest tty and pexpect's PTY can each expand LF to CRLF.
            vm.expect(re.compile(r"\nFURROS_LIVE_RESULT=([0-9]+)\r*\n"))
            status = vm.match[1]
            vm.sendline("systemctl poweroff")
            vm.expect(pexpect.EOF, timeout=180)
            if status != "0":
                raise RuntimeError(f"Live guest checks returned {status}")
            print("Casper booted offline into Xfce and launched the native installer.")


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
