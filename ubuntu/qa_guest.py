"""Common KVM fixture for Casper installation and cold-boot checks."""
from pathlib import Path
import os
import shutil

import pexpect


def machine(tmp, output, *, bios=False, fixed=False):
    """Allocate a private 40 GiB sparse disk, a fresh NVRAM file and no NIC."""
    work = tmp.resolve(strict=True)
    if any((p / ".git").exists() for p in (work, *work.parents)) or "," in str(work):
        raise ValueError("Set TMPDIR to a directory outside the source checkout")
    disk = tmp / "target.raw"
    with disk.open("xb") as f:
        f.truncate(40 * 1024**3)
    firmware = Path(os.environ.get("FURROS_OVMF_DIR", "/usr/share/OVMF"))
    nvram = tmp / "vars.fd"
    if not bios:
        shutil.copyfile(firmware / "OVMF_VARS_4M.fd", nvram)
    args = [
        "-accel", "kvm", "-cpu", "host", "-m", "7680" if fixed else "5120", "-smp", "2",
        "-nodefaults", "-display", "none", "-device", "VGA",
        "-serial", "stdio", "-nic", "none", "-no-reboot",
        "-drive", f"if=none,id=target,format=raw,file={disk}",
        "-device", "virtio-blk-pci,drive=target,serial=FURROSQA",
    ]
    if not bios:
        args.extend(["-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={firmware}/OVMF_CODE_4M.fd",
                     "-drive", f"if=pflash,unit=1,format=raw,file={nvram}"])

    def boot(extra):
        return pexpect.spawn("qemu-system-x86_64", args + extra, encoding="utf-8",
                             codec_errors="replace", timeout=1200, logfile=output)

    return boot


def install(boot, iso, casper, script, template=None):
    if any("," in str(p) for p in (iso, script, template) if p is not None):
        raise ValueError("Unexpected comma in QEMU file argument")
    live = [
        "-device", "virtio-scsi-pci,id=scsi",
        "-drive", f"if=none,id=medium,file={iso},media=cdrom,format=raw,readonly=on",
        "-device", "scsi-cd,bus=scsi.0,drive=medium",
        "-kernel", str(casper / "vmlinuz"), "-initrd", str(casper / "initrd"),
        "-append", "boot=casper noprompt console=tty0 console=ttyS0,115200n8 "
        "systemd.debug_shell=ttyS0 systemd.mask=serial-getty@ttyS0.service",
        "-fw_cfg", f"name=opt/furros/check,file={script}",
    ]

    if template:
        # fw_cfg is fine for small scripts. Linux reads larger sysfs blobs with
        # repeated byte-wise I/O, so attach the PE file read-only for staging.
        live.extend(["-drive", f"if=none,id=pe,file={template},format=raw,readonly=on",
                     "-device", "virtio-blk-pci,drive=pe,serial=FURROSEFI"])

    with boot(live) as vm:
        vm.expect(r"root@[^\r\n]+[#] ")
        vm.sendline("timeout 180 bash -c 'until systemctl is-active --quiet display-manager; "
                    "do sleep 2; done' && modprobe qemu_fw_cfg && "
                    "cat /sys/firmware/qemu_fw_cfg/by_name/opt/furros/check/raw >/run/furros-check && "
                    "bash /run/furros-check; "
                    "printf '\\nFURROS_INSTALL_RESULT=%s\\n' \"$?\"")
        vm.expect(r"\nFURROS_INSTALL_RESULT=([0-9]+)\r*\n")
        status = vm.match[1]
        vm.sendline("systemctl poweroff")
        vm.expect(pexpect.EOF, timeout=180)
        if status != "0":
            raise RuntimeError("Ubuntu installation or partition verification failed")
