"""Install the Casper image on a scratch GPT disk, then boot it without the ISO."""
from pathlib import Path
import shutil
import sys
import tempfile

import pexpect

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import qemu_smoke

# Inject an observer only into the installed guest after the installer has
# finished. Keep the EFI partition, boot order and installed kernel untouched.
OBSERVER = r"""
udevadm settle
lsblk -bno NAME,FSTYPE,SIZE /dev/vda
# The small ESP layout may also have an ext4 /boot. Inspect only the
# larger data partition and verify the installed OS before writing to it.
root=$(lsblk -blnpo NAME,FSTYPE,SIZE /dev/vda | awk '$2=="ext4" && $3>4294967296{print $1}')
test "$root" = /dev/vda4 || test "$root" = /dev/vda5
mount "$root" /run/qa-data
test -x /run/qa-data/usr/local/bin/furros-control-center
units=/run/qa-data/etc/systemd/system
cat > "$units/furqa.service" <<'UNIT'
[Unit]
After=local-fs.target
[Service]
Type=oneshot
TimeoutStartSec=300
ExecStart=/bin/bash /etc/furqa.sh
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyS0
UNIT
mkdir -p "$units/multi-user.target.wants"
ln -s ../furqa.service "$units/multi-user.target.wants/furqa.service"
cat > /run/qa-data/etc/furqa.sh <<'CHECK'
set -eu
trap 'echo QA_FAILED' ERR
test "$(findmnt -no FSTYPE /)" = ext4
id furqa
test -d /sys/firmware/efi
test -x /usr/local/bin/furros-control-center
audit=$(dpkg --audit)
test -z "$audit"
""" + qemu_smoke.GREETER + """
echo FURROS_DISK_BOOT_OK
CHECK
sync
umount /run/qa-data
"""


def check(iso, casper, output, tmp):
    disk = tmp / "target.raw"
    with disk.open("xb") as f:
        f.truncate(40 * 1024**3)
    firmware = Path("/usr/share/OVMF")
    nvram = tmp / "vars.fd"
    shutil.copyfile(firmware / "OVMF_VARS_4M.fd", nvram)
    args = [
        "-accel", "kvm", "-cpu", "host", "-m", "5120", "-smp", "2",
        "-nodefaults", "-display", "none", "-device", "VGA",
        "-serial", "stdio", "-nic", "none", "-no-reboot",
        "-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={firmware}/OVMF_CODE_4M.fd",
        "-drive", f"if=pflash,unit=1,format=raw,file={nvram}",
        "-drive", f"if=none,id=target,format=raw,file={disk}",
        "-device", "virtio-blk-pci,drive=target,serial=FURROSQA",
    ]
    script = tmp / "install.sh"
    plan = qemu_smoke.install(True, alongside="free", ubuntu=True)
    script.write_text("set -eu\ntest -d /sys/firmware/efi\nudevadm settle\n" + plan + OBSERVER)
    live = [
        "-device", "virtio-scsi-pci,id=scsi",
        "-drive", f"if=none,id=medium,file={iso},media=cdrom,format=raw,readonly=on",
        "-device", "scsi-cd,bus=scsi.0,drive=medium",
        "-kernel", str(casper / "vmlinuz"), "-initrd", str(casper / "initrd"),
        "-append", "boot=casper noprompt console=tty0 console=ttyS0,115200n8 "
        "systemd.debug_shell=ttyS0 systemd.mask=serial-getty@ttyS0.service",
        "-fw_cfg", f"name=opt/furros/check,file={script}",
    ]

    def boot(extra):
        return pexpect.spawn("qemu-system-x86_64", args + extra, encoding="utf-8",
                             codec_errors="replace", timeout=1200, logfile=output)

    with boot(live) as vm:
        vm.expect(r"root@[^\r\n]+[#] ")
        vm.sendline("timeout 180 bash -c 'until systemctl is-active --quiet display-manager; "
                    "do sleep 2; done' && modprobe qemu_fw_cfg && "
                    "bash /sys/firmware/qemu_fw_cfg/by_name/opt/furros/check/raw; "
                    "printf '\\nFURROS_INSTALL_RESULT=%s\\n' \"$?\"")
        vm.expect(r"\nFURROS_INSTALL_RESULT=([0-9]+)\r*\n")
        status = vm.match[1]
        vm.sendline("systemctl poweroff")
        vm.expect(pexpect.EOF, timeout=180)
        if status != "0":
            raise RuntimeError("Ubuntu installation or partition verification failed")
    with boot([]) as vm:
        if vm.expect(["FURROS_DISK_BOOT_OK", "QA_FAILED"], timeout=480):
            raise RuntimeError("Installed Ubuntu system failed checks")
    print("Ubuntu offline install, NTFS and ESP preservation and first UEFI boot passed.")


if __name__ == "__main__":
    image, kernel_dir, log = map(Path, sys.argv[1:])
    with tempfile.TemporaryDirectory() as work, log.open("a", encoding="utf-8") as stream:
        check(image, kernel_dir, stream, Path(work))
