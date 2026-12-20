"""Install the Casper image on a scratch GPT disk, then boot it without the ISO."""
import argparse
from pathlib import Path
import sys
import tempfile

import pexpect
import qa_guest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import qemu_smoke
import qa_fixed

# Inject an observer only into the installed guest after the installer has
# finished. Keep the EFI partition, boot order and installed kernel untouched.
OBSERVER = r"""
udevadm settle
lsblk -bno NAME,FSTYPE,SIZE /dev/vda
# The small ESP layout may also have an ext4 /boot. Inspect only the
# larger data partition and verify the installed OS before writing to it.
root=$(lsblk -blnpo NAME,FSTYPE,SIZE /dev/vda | awk '$2=="QA_FS" && $3>4294967296{print $1}')
case "$root" in QA_ROOTS) ;; *) exit 2 ;; esac
mkdir -p /run/qa-data
mount QA_OPTIONS "$root" /run/qa-data
test -x /run/qa-data/usr/local/bin/furros-control-center
units=/run/qa-data/etc/systemd/system
cat > "$units/furqa.service" <<'UNIT'
[Unit]
After=local-fs.target ufw.service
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
test "$(findmnt -no FSTYPE /)" = QA_FS
id furqa
QA_FIRMWARE
QA_EXTRAS
test -x /usr/local/bin/furros-control-center
dpkg-query -S /usr/local/bin/furros-control-center | grep -q '^furros-branding:'
test ! -f /usr/share/furros/ubuntu-live
test ! -f /etc/sudoers.d/00-furros-live
grep -qx ENABLED=yes /etc/ufw/ufw.conf
systemctl is-enabled --quiet ufw.service
systemctl is-active --quiet ufw.service
LC_ALL=C /usr/sbin/ufw status | grep -Fx 'Status: active'
echo FURROS_UFW_OK
test ! -e /home/furqa/.config/autostart/furros-installer.desktop
test -s /usr/share/furros/build-version
if [ -d /sys/firmware/efi ] && [ -f /etc/furros/furrboot-esp ]; then
    /etc/kernel/postinst.d/zz-furrboot
    grep -qs '^linux ' /boot/efi/loader/entries/*.conf
    echo FURROS_KERNEL_HOOK_OK
fi
test "$(sed -n 's/^FURROS_VERSION=//p' /etc/os-release | tr -d '\"')" = "$(cat /usr/share/furros/build-version)"
audit=$(dpkg --audit)
test -z "$audit"
""" + qemu_smoke.GREETER + """
echo FURROS_DISK_BOOT_OK
systemctl --no-block poweroff
CHECK
sync
umount /run/qa-data
"""


def check(iso, casper, output, tmp, case, template):
    bios = case == "bios"
    fixed = case == "fixed"
    btrfs = case == "btrfs"
    plasma = case == "kde"
    fs = "btrfs" if btrfs else "ext4"
    firmware_check = "test ! -d /sys/firmware/efi" if bios else "test -d /sys/firmware/efi"
    extras = """
test "$(findmnt -no FSROOT /)" = /@
mountpoint -q /.snapshots
test -x /usr/bin/btrfs-assistant
test -x /usr/bin/blueman-manager
test -x /usr/bin/orca
test -s /etc/snapper/configs/root
snapper --no-dbus -c root list
systemctl is-enabled snapper-cleanup.timer
echo FURROS_BTRFS_OK
""" if btrfs else ""
    if plasma:
        extras = """
test -s /usr/share/wayland-sessions/plasma.desktop
test -x /usr/bin/firefox
test -x /usr/bin/startplasma-wayland
grep -qx 'org.chromium.Chromium' /var/lib/furros/flatpak-queue
grep -qx 'Session=plasma.desktop' /etc/sddm.conf.d/furros.conf
systemctl is-enabled furros-apps.service
test "$(systemctl show furros-apps.service -p Type --value)" = exec
"""
    observer = (OBSERVER.replace("QA_FS", fs)
                .replace("QA_ROOTS", "/dev/vda3" if bios else "/dev/vda4|/dev/vda5")
                .replace("QA_OPTIONS", "-o subvol=@" if btrfs else "")
                .replace("QA_FIRMWARE", firmware_check)
                .replace("QA_EXTRAS", extras))
    if plasma:
        # An automatic Plasma session replaces the greeter.
        observer = observer.replace(qemu_smoke.GREETER, """
for attempt in {1..100}; do
    if pgrep -u furqa -x plasmashell >/dev/null; then break; fi
    sleep 2
done
sleep 5
pgrep -u furqa -x plasmashell
echo FURROS_PLASMA_OK
""")
    boot = qa_guest.machine(tmp, output, bios=bios, fixed=fixed)
    script = tmp / "install.sh"
    if fixed:
        plan = qa_fixed.stage(template, iso.stat().st_size)
    else:
        alongside = {"bios": None, "free": "free", "btrfs": "shrink", "kde": "free"}[case]
        applications = ("snapshots", "a11y", "bluetooth") if btrfs else ()
        if plasma:
            applications = ("browser-chromium",)
        plan = qemu_smoke.install(
            True, alongside=alongside, ubuntu=True, filesystem=fs,
            desktop="kde" if plasma else "xfce", applications=applications,
        ) + observer
    script.write_text(f"set -eu\n{firmware_check}\nudevadm settle\n" + plan)
    qa_guest.install(boot, iso, casper, script, template)
    if fixed:
        with boot(qa_fixed.install_from_ram(tmp, script, observer)) as vm:
            if vm.expect(["FURROS_RAM_INSTALL_OK", "QA_FAILED"], timeout=1800):
                raise RuntimeError("Ubuntu fixed-disk Live or installation failed")
            vm.expect(pexpect.EOF, timeout=180)
    with boot([]) as vm:
        if vm.expect(["FURROS_DISK_BOOT_OK", "QA_FAILED"], timeout=480):
            raise RuntimeError("Installed Ubuntu system failed checks")
        vm.expect(pexpect.EOF, timeout=180)
    print(f"Ubuntu offline installation and first boot passed ({case}, {fs}).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("kernel_dir", type=Path)
    parser.add_argument("log", type=Path)
    parser.add_argument("--case", choices=("free", "btrfs", "bios", "fixed", "kde"), default="free")
    parser.add_argument("--template", type=Path)
    args = parser.parse_args()
    if (args.case == "fixed") != bool(args.template):
        parser.error("--case fixed requires --template ubuntu.efi")
    with tempfile.TemporaryDirectory() as work, args.log.open("a", encoding="utf-8") as stream:
        check(args.image, args.kernel_dir, stream, Path(work), args.case, args.template)
