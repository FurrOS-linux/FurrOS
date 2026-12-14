"""UEFI and BIOS release checks. Run with --help for inputs. Each run uses a new directory."""
import argparse
import json
from pathlib import Path
import re
import secrets
import shutil
import subprocess

UNIT = """[Unit]
ConditionPathExists=!/etc/initrd-release
[Service]
ExecStart=/bin/bash -c "modprobe qemu_fw_cfg && bash /sys/firmware/qemu_fw_cfg/by_name/opt/furros/check/raw >/dev/ttyS0 2>&1"
"""
HEADER = """set -eu
echo QA_STARTED
trap 'echo QA_FAILED; systemctl poweroff; exit 1' ERR
"""
SYSTEM_CHECK = """
test ! -d /run/archiso
test -s /boot/vmlinuz-linux
test "$(cat /usr/lib/modules/$(uname -r)/pkgbase)" = linux
"""
GREETER = """
for attempt in {1..120}; do
    if systemctl is-active --quiet display-manager && loginctl list-sessions --no-legend | grep -Eq 'sddm|lightdm|gdm|greeter'; then
        break
    fi
    sleep 2
done
systemctl is-active display-manager
loginctl list-sessions --no-legend | grep -E 'sddm|lightdm|gdm|greeter'
"""


# Only run after the blank disk and serial checks in install().
NTFS_SETUP = """
sgdisk -n 1:0:+512M -t 1:ef00 -n 2:0:+16M -t 2:0c01 -n 3:0:NTFS_END -t 3:0700 /dev/vda
partprobe /dev/vda
udevadm settle
mkfs.fat -F32 /dev/vda1
mkfs.ntfs -Q /dev/vda3
mkdir -p /run/qa-data
mount -t vfat /dev/vda1 /run/qa-data
mkdir -p /run/qa-data/EFI/Microsoft
echo keep-esp > /run/qa-data/EFI/Microsoft/qa.txt
umount /run/qa-data
ntfs-3g /dev/vda3 /run/qa-data
echo keep-ntfs > /run/qa-data/qa.txt
umount /run/qa-data
uuid=$(blkid -s PARTUUID -o value /dev/vda3)
before=$(blockdev --getsize64 /dev/vda3)
"""

NTFS_CHECK = """
test "$(blkid -s PARTUUID -o value /dev/vda3)" = "$uuid"
test "$(blockdev --getsize64 /dev/vda3)" -eq "$((before - RELEASE_BYTES))"
ntfs-3g -o ro /dev/vda3 /run/qa-data
grep -qx keep-ntfs /run/qa-data/qa.txt
umount /run/qa-data
mount -t vfat -o ro /dev/vda1 /run/qa-data
grep -qx keep-esp /run/qa-data/EFI/Microsoft/qa.txt
umount /run/qa-data
echo NTFS_OK
"""


def install(offline, test_aur=False, desktop="xfce", alongside=None):
    plan = dict(mode="whole", disk="/dev/vda", filesystem="ext4", username="furqa",
                password=secrets.token_hex(16), hostname="furqa", desktop=desktop,
                offline=offline, kernel="linux", apps=[], locale="en_US.UTF-8",
                ui_lang="en", timezone="UTC", layouts=["us"], autologin=desktop == "kde")
    setup = verify = ""
    if alongside:
        plan.update(mode="alongside", esp="/dev/vda1")
        release = 24 * 1024**3 if alongside == "shrink" else 0
        if release:
            plan["shrink"] = {"part": "/dev/vda3", "bytes": release}
        setup = NTFS_SETUP.replace("NTFS_END", "+38G" if release else "+14G")
        verify = NTFS_CHECK.replace("RELEASE_BYTES", str(release))
    if test_aur:
        plan["live_apps" if offline else "apps"] = ["bypass-zapret2", "bypass-tgwsproxy"]
    network = 'test -z "$(ip route show default)"' if offline and not test_aur else "nm-online -q -t 120\nip route show default | grep default"
    return f"""
test -d /run/archiso
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(lsblk -nr -o NAME /dev/vda)" = vda
test -z "$(wipefs -n /dev/vda)"
{network}
{setup}
python /usr/lib/furros/installer/backend.py <<'PLAN'
{json.dumps(plan)}
PLAN
{verify}
"""


def boot(args, phase, script, iso=None):
    log = Path(phase + ".log")
    bios = getattr(args, "bios", False)
    firmware = "test ! -d" if bios else "test -d"
    guest = HEADER + firmware + " /sys/firmware/efi\n" + script
    Path("guest.sh").write_text(guest + "\necho QA_OK\nsystemctl poweroff\n", newline="\n")
    cmd = ["qemu-system-x86_64", "-machine", "q35", "-accel", args.accel,
           "-cpu", "max" if args.accel == "tcg" else "host", "-smp", "2", "-m", "4096",
           "-display", "none", "-no-reboot", "-serial", "file:" + str(log),
           "-drive", "if=none,id=target,format=qcow2,file=disk.qcow2",
           "-device", "virtio-blk-pci,drive=target,serial=FURROSQA",
           "-nic", "none" if args.mode == "offline" and not args.test_aur else "user,model=virtio-net-pci",
           "-fw_cfg", "name=opt/furros/check,file=guest.sh"]
    if not bios:
        cmd.extend(["-drive", f"if=pflash,format=raw,readonly=on,file={args.code}",
                    "-drive", "if=pflash,format=raw,file=vars.fd"])
    if iso:
        cmd.extend(["-cdrom", str(iso), "-boot", "order=d"])
    if args.mode == "migration":
        cmd.extend(["-fw_cfg", f"name=opt/furros/migrate,file={args.migrator}"])
    for key, value in [("systemd.extra-unit.furros-qa.service", UNIT),
                       ("systemd.unit-dropin.multi-user.target", "[Unit]\nWants=furros-qa.service\n")]:
        Path(key).write_text(f"io.systemd.credential:{key}={value}", newline="\n")
        cmd.extend(["-smbios", f"type=11,path={key}"])
    print(phase, log.absolute(), flush=True)
    try:
        subprocess.run(cmd, check=True, timeout=args.timeout)
    except subprocess.TimeoutExpired:
        raise SystemExit(f"{phase} timed out. See {log}") from None
    finally:
        Path("guest.sh").unlink(missing_ok=True)
    console = log.read_text(encoding="utf-8", errors="replace")
    console = re.sub(r"\x1b\[[0-?]*[ -/]*[@-~]", "", console)
    if "QA_FAILED" in console or "QA_OK" not in console.splitlines():
        raise SystemExit(f"{phase} failed. See {log}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["lite", "offline", "migration"])
    parser.add_argument("image", type=Path, help="release ISO or installed legacy FurrBoot qcow2")
    parser.add_argument("--alongside", choices=["free", "shrink"],
                        help="Install beside a synthetic NTFS volume on the disposable UEFI disk")
    parser.add_argument("--bios", action="store_true", help="Use QEMU's default SeaBIOS")
    parser.add_argument("--desktop", choices=["xfce", "kde"], default="xfce")
    parser.add_argument("--code", type=Path, help="OVMF code")
    parser.add_argument("--vars", type=Path, help="matching template or legacy VM NVRAM")
    parser.add_argument("--migrator", type=Path, help="trusted standalone guided migration script")
    parser.add_argument("--accel", choices=["kvm", "tcg"], default="kvm")
    parser.add_argument("--timeout", type=int, default=5400, help="seconds per boot")
    parser.add_argument("--test-aur", action="store_true",
                        help="Use networking even on Offline and check both optional AUR packages after reboot")
    args = parser.parse_args()
    if args.alongside and (args.bios or args.mode == "migration"):
        parser.error("--alongside requires a UEFI ISO installation")
    if args.bios:
        if args.mode == "migration" or args.code or args.vars:
            parser.error("--bios requires an ISO and no OVMF options")
    elif not (args.code and args.vars):
        parser.error("UEFI requires --code and --vars")
    if args.desktop == "kde" and args.mode != "lite":
        parser.error("KDE requires Lite")
    if args.test_aur and args.mode == "migration":
        parser.error("--test-aur requires a Lite or Offline ISO")
    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    if args.mode == "migration" and not args.migrator:
        parser.error("migration requires --migrator")
    for path in (args.image, args.code, args.vars, args.migrator):
        if path and (not path.is_file() or "," in str(path)):
            parser.error(f"Expected a regular file without commas: {path}")
    if any(Path.cwd().iterdir()):
        parser.error("start in an empty directory")
    if not args.bios:
        shutil.copyfile(args.vars, "vars.fd")
    create = ["qemu-img", "create", "-f", "qcow2"]
    if args.mode == "migration":
        subprocess.run(create + ["-F", "qcow2", "-b", str(args.image.resolve()), "disk.qcow2"], check=True)
        migrate = """
test ! -d /run/archiso
nm-online -q -t 120
cp /sys/firmware/qemu_fw_cfg/by_name/opt/furros/migrate/raw /run/migrate.sh
printf 'y\\ny\\n' | bash /run/migrate.sh
"""
        preflight = """
nm-online -q -t 120
pacman -Q furrboot
test ! -e /var/lib/furros-migration/4.3/guided-complete
bash /sys/firmware/qemu_fw_cfg/by_name/opt/furros/migrate/raw --check
"""
        boot(args, "migration-1", preflight + migrate)
        boot(args, "migration-2", migrate)
    else:
        subprocess.run(create + ["disk.qcow2", "40G"], check=True)
        script = install(args.mode == "offline", args.test_aur, args.desktop, args.alongside)
        boot(args, "install", script, args.image)
    checks = SYSTEM_CHECK + GREETER
    if args.desktop == "kde":
        # Autologin skips the greeter. Require a working session for the test user.
        checks = SYSTEM_CHECK + """
pacman -Q plasma-workspace
for attempt in {1..120}; do
    if pgrep -u furqa -x plasmashell && pgrep -u furqa -x kwin_wayland; then break; fi
    sleep 2
done
systemctl is-active display-manager
pgrep -u furqa -x plasmashell
pgrep -u furqa -x kwin_wayland
"""
    if args.mode == "offline":
        checks += "pacman -Q firefox xfce4-session\n"
    if args.mode == "migration":
        checks += "test -s /var/lib/furros-migration/4.3/guided-complete\npacman -Q furrboot\n"
    if args.test_aur:
        checks += """
pacman -Q zapret2-bin tg-ws-proxy-bin
test -x /usr/bin/tg-ws-proxy
test -s /usr/share/applications/tg-ws-proxy.desktop
test ! -e /etc/sudoers.d/99-furros-build
if grep -q '^furbuild-' /etc/passwd; then exit 1; fi
systemctl is-enabled zapret2.service
grep -qx 'NFQWS2_ENABLE=1' /opt/zapret2/config
for attempt in {1..60}; do
    if systemctl is-active --quiet zapret2.service && pgrep -x nfqws2; then break; fi
    sleep 2
done
systemctl is-active zapret2.service
pgrep -x nfqws2
"""
    boot(args, "installed", checks)


if __name__ == "__main__":
    main()
