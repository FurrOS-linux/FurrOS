"""UEFI and BIOS release checks. Run with --help for inputs. Each run uses a new directory."""
import argparse
import json
from pathlib import Path
import re
import secrets
import shutil
import subprocess

# Bash may read a script byte by byte. Repeated fw_cfg reads are expensive
# under KVM, so copy the guest-only test program to RAM before interpreting it.
UNIT = """[Unit]
ConditionPathExists=!/etc/initrd-release
[Service]
ExecStart=sh -ec "modprobe qemu_fw_cfg; cat /sys/firmware/qemu_fw_cfg/by_name/opt/furros/check/raw >/run/qa; bash /run/qa >/dev/ttyS0 2>&1"
"""
TEST_UNITS = (
    ("systemd.extra-unit.qa.service", UNIT),
    ("systemd.unit-dropin.multi-user.target", "[Unit]\nWants=qa.service\n"),
)
HEADER = """set -eu
echo QA_STARTED
trap 'if [ $? -ne 0 ]; then echo QA_FAILED; systemctl poweroff; fi' EXIT
"""
ARCH_KERNELS = ("linux", "linux-zen", "linux-lts", "linux-cachyos")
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
# Live desktops can briefly inspect a new mount. Never force-detach a
# filesystem or continue checking the next partition while it is still busy.
FIXTURE_UNMOUNT = """
unmount_fixture() {
    local attempt
    for attempt in {1..20}; do
        if umount /run/qa-data; then return 0; fi
        sleep .5
    done
    findmnt /run/qa-data >&2 || true
    return 1
}
"""

NTFS_SETUP = FIXTURE_UNMOUNT + """
sgdisk -n 1:0:+512M -t 1:ef00 -n 2:0:+16M -t 2:0c01 -n 3:0:NTFS_END -t 3:0700 /dev/vda
partprobe /dev/vda
udevadm settle
mkfs.fat -F32 /dev/vda1
mkfs.ntfs -Q /dev/vda3
mkdir -p /run/qa-data
mount -t vfat /dev/vda1 /run/qa-data
mkdir -p /run/qa-data/EFI/Microsoft
echo keep-esp > /run/qa-data/EFI/Microsoft/qa.txt
unmount_fixture
ntfs-3g /dev/vda3 /run/qa-data
echo keep-ntfs > /run/qa-data/qa.txt
unmount_fixture
uuid=$(blkid -s PARTUUID -o value /dev/vda3)
before=$(blockdev --getsize64 /dev/vda3)
"""


def ntfs_check(released, *, check_image=False):
    return FIXTURE_UNMOUNT + f"""
test "$(blkid -s PARTUUID -o value /dev/vda3)" = "$uuid"
test "$(blockdev --getsize64 /dev/vda3)" -eq "$((before - {released}))"
ntfs-3g -o ro /dev/vda3 /run/qa-data
{"sha256sum -c /run/qa-data/live.sha256" if check_image else ""}
grep -qx keep-ntfs /run/qa-data/qa.txt
unmount_fixture
mount -t vfat -o ro /dev/vda1 /run/qa-data
grep -qx keep-esp /run/qa-data/EFI/Microsoft/qa.txt
unmount_fixture
echo NTFS_OK
"""


# Match the disk identity captured by the graphical wizard. Reject any unexpected
# device before the privileged worker runs, even in a disposable guest.
CONFIRM_TARGET = """
import json
import subprocess
import sys

plan = json.load(sys.stdin)
output = subprocess.check_output([sys.argv[1], "--scan"], input=b"{}")
disks = json.loads(output)
if sys.argv[2:] == ["casper45"]:
    # The released Ubuntu 4.5 scanner also listed its compressed RAM swap.
    # Keep rejecting every extra physical, loop or virtual block device.
    disks = [d for d in disks if d["path"] != "/dev/zram0"]
print("QA devices:", [d["path"] for d in disks], file=sys.stderr)
if len(disks) != 1 or disks[0]["path"] != "/dev/vda" or plan["disk"] != "/dev/vda":
    raise SystemExit("Unexpected guest disk")
disk = disks[0]
expected = {plan["root_part"], plan["esp"]} if plan["mode"] == "manual" else {plan["disk"]}
if plan["mode"] == "alongside":
    expected.add(plan["esp"])
    if plan.get("shrink"):
        expected.add(plan["shrink"]["part"])
devices = {d["path"]: [disk["seq"], d.get("partuuid"), d["size"]]
           for d in [disk, *disk["parts"]] if d["path"] in expected}
if set(devices) != expected:
    raise SystemExit("Missing guest partition")
plan["confirmed_devices"] = devices
print(json.dumps(plan))
"""


def stage_fixed_iso(size, *, protected_windows=False):
    """Populate only a new QEMU guest. The following two boots have no optical drive."""
    directory = "FurrOS" if protected_windows else "FurrOS-Beta5"
    protection = " furros_keep_windows=$uuid" if protected_windows else ""
    return """
test -d /run/archiso
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(lsblk -nr -o NAME /dev/vda)" = vda
test -z "$(wipefs -n /dev/vda)"
test "$(findmnt -no SOURCE /run/archiso/bootmnt)" = /dev/sr0
""" + NTFS_SETUP.replace("NTFS_END", "+14G") + """
mount /dev/vda1 /run/qa-data
cd /run/qa-data
mkdir -p EFI/BOOT EFI/FurrOS-Test loader/entries
cp /run/archiso/bootmnt/EFI/BOOT/BOOTx64.EFI EFI/BOOT/
cp /run/archiso/bootmnt/arch/boot/x86_64/{vmlinuz-linux,initramfs-linux.img} EFI/FurrOS-Test/
echo 'timeout 1' >loader/loader.conf
cat >loader/entries/test.conf <<END
title FurrOS fixed disk test
linux /EFI/FurrOS-Test/vmlinuz-linux
initrd /EFI/FurrOS-Test/initramfs-linux.img
options archisobasedir=arch img_dev=/dev/disk/by-partuuid/$uuid img_loop=ISO_DIR/live.iso copytoram=yPROTECTION
END
cd /
unmount_fixture
ntfs-3g /dev/vda3 /run/qa-data
mkdir /run/qa-data/ISO_DIR
image=/run/qa-data/ISO_DIR/live.iso
dd if=/dev/sr0 of="$image" bs=1M count=ISO_BYTES iflag=count_bytes,fullblock conv=fsync
test "$(stat -c %s "$image")" = ISO_BYTES
cmp -n ISO_BYTES /dev/sr0 "$image"
sha256sum "$image" > /run/qa-data/live.sha256
unmount_fixture
""".replace("ISO_BYTES", str(size)).replace("ISO_DIR", directory).replace("PROTECTION", protection)


FIXED_SOURCE = """
test ! -b /dev/sr0 || ! blkid /dev/sr0
test "$(findmnt -nro FSTYPE --mountpoint /run/archiso/copytoram)" = tmpfs
losetup -lnO BACK-FILE | grep -Fx /run/archiso/copytoram/airootfs.sfs
if mountpoint -q /run/archiso/img_dev || mountpoint -q /run/archiso/bootmnt || findmnt -rn -S /dev/vda3; then
    echo "Installation source still in use"
    exit 1
fi
uuid=$(blkid -s PARTUUID -o value /dev/vda3)
before=$(blockdev --getsize64 /dev/vda3)
mkdir -p /run/qa-data
echo RAM_BOOT_OK
"""


DESKTOP_SOURCE = """
cmdline=" $(cat /proc/cmdline) "
[[ $cmdline == *" img_dev=/dev/disk/by-partuuid/$uuid "* ]]
[[ $cmdline == *" img_loop=FurrOS-Beta5/live.iso "* ]]
[[ $cmdline == *" copytoram=y "* && $cmdline != *" furros_keep_windows"* ]]
test "$(echo '{}' | "${installer[0]}" --keep-windows)" = null
echo DESKTOP_SOURCE_OK
"""


CASPER_FIXED_SOURCE = """
test -d /sys/firmware/efi
test ! -b /dev/sr0 || ! blockdev --getsize64 /dev/sr0 2>/dev/null
test "$(findmnt -no FSTYPE --mountpoint /run/furros-ram)" = tmpfs
test -s /run/furros-ram/live.iso
test -s /cdrom/casper/filesystem.squashfs
losetup -lnO BACK-FILE | grep -Fx /run/furros-ram/live.iso
uuid=$(blkid -s PARTUUID -o value /dev/vda3)
grep -Fq "furros_ram=$uuid" /proc/cmdline
if findmnt -rn -S /dev/vda3; then echo 'NTFS volume still in use'; exit 1; fi
before=$(blockdev --getsize64 /dev/vda3)
mkdir -p /run/qa-data
echo CASPER_RAM_BOOT_OK
"""


def boot_check(kernel, *, migration=False):
    if kernel not in ARCH_KERNELS or (migration and kernel != "linux"):
        raise ValueError("Invalid kernel for first boot")
    # Migration retains the installed set. New installations include all four.
    if migration:
        return SYSTEM_CHECK
    packages = " ".join(ARCH_KERNELS)
    return f"""
test ! -d /run/archiso
test "$(cat "/usr/lib/modules/$(uname -r)/pkgbase")" = {kernel}
pacman -Q {packages}
for image in {packages}; do
    test -s "/boot/vmlinuz-$image"
    test -s "/boot/initramfs-$image.img"
done
echo "BOOT_KERNEL_OK {kernel}"
"""


def base_plan(offline, desktop="xfce", filesystem="ext4"):
    return dict(mode="whole", disk="/dev/vda", filesystem=filesystem, username="furqa",
                password=secrets.token_hex(16), hostname="furqa", desktop=desktop,
                offline=offline, kernel="linux", apps=[], live_apps=[], locale="en_US.UTF-8",
                ui_lang="en", timezone="UTC", layouts=["us"], autologin=desktop == "kde")


def install(offline, test_aur=False, desktop="xfce", alongside=None, *, filesystem="ext4", sector_size=512,
            fixed_iso=False, ubuntu=False, applications=(), casper45=False, manual=False, kernel="linux",
            protected_windows=False):
    if protected_windows and (not fixed_iso or ubuntu):
        raise ValueError("Windows protection requires the Arch fixed ISO fixture")
    if manual and (alongside or fixed_iso or casper45):
        raise ValueError("manual requires a separate UEFI fixture")
    if casper45 and not (ubuntu and offline and alongside == "free" and not fixed_iso):
        raise ValueError("The 4.5 compatibility profile is only for a Casper upgrade test")
    plan = base_plan(offline, desktop, filesystem)
    # This disposable disk is checked against its serial and capacity below.
    if not offline and not ubuntu:
        plan["allow_deferred_download"] = True
    if kernel not in ARCH_KERNELS or (ubuntu and kernel != "linux"):
        raise ValueError("Invalid kernel for this installation")
    plan["kernel"] = kernel
    setup = verify = ""
    if alongside:
        plan.update(mode="alongside", esp="/dev/vda1")
        release = 24 * 1024**3 if alongside == "shrink" else 0
        if release:
            plan["shrink"] = {"part": "/dev/vda3", "bytes": release}
        elif not fixed_iso and not casper45:
            plan["allocation_bytes"] = 22 * 1024**3
        setup = NTFS_SETUP.replace("NTFS_END", "+38G" if release else "+14G")
        if sector_size == 512 and not fixed_iso:
            # Common Windows layout: 100 MiB EFI, 16 MiB MSR, then NTFS.
            setup = setup.replace("1:0:+512M", "1:0:+100M")
        verify = ntfs_check(release, check_image=fixed_iso and not ubuntu)
        if not fixed_iso:
            if not release and not casper45:
                verify += """allocated=$(lsblk -bnro NAME,SIZE /dev/vda | awk '$1=="vda4" || $1=="vda5" {sum+=$2} END {printf "%.0f",sum}')
test "$allocated" -eq 23622320128
echo ALLOCATION_OK
"""
            layout = "lsblk -bnro PARTUUID,START,SIZE /dev/vda1 /dev/vda2"
            setup += f'original_system_parts=$({layout})\ntest -n "$original_system_parts"\n'
            verify += f'test "$original_system_parts" = "$({layout})"\necho ESP_MSR_OK\n'
    if manual:
        plan.update(mode="manual", esp="/dev/vda1", root_part="/dev/vda4")
        # Give the selected root an existing signature. Verify that only this
        # filesystem was replaced and no GPT entry or Windows file was lost.
        setup = NTFS_SETUP.replace("NTFS_END", "+14G") + """
sgdisk -n 4:0:+22G -t 4:8300 /dev/vda
partprobe /dev/vda
udevadm settle
mkfs.ext4 -L QA_OLD /dev/vda4
udevadm settle
old_root=$(blkid -s UUID -o value /dev/vda4)
test -n "$old_root"
old_layout=$(lsblk -bnro PARTUUID,START,SIZE /dev/vda)
test -n "$old_layout"
"""
        verify = ntfs_check(0) + f"""
test "$old_layout" = "$(lsblk -bnro PARTUUID,START,SIZE /dev/vda)"
test "$(blkid -s TYPE -o value /dev/vda4)" = "{filesystem}"
test "$(blkid -s LABEL -o value /dev/vda4)" = FurrOS
test "$old_root" != "$(blkid -s UUID -o value /dev/vda4)"
test ! -e /run/furros-storage-transaction
echo MANUAL_OK
"""
    if applications:
        if test_aur:
            raise ValueError("use one application fixture at a time")
        plan["live_apps" if offline else "apps"] = list(applications)
    if test_aur:
        plan["live_apps" if offline else "apps"] = ["bypass-zapret2", "bypass-tgwsproxy"]
    network = 'test -z "$(ip route show default)"' if offline and not test_aur else "nm-online -q -t 120\nip route show default | grep default"
    guard = 'test "$(lsblk -nr -o NAME /dev/vda)" = vda\ntest -z "$(wipefs -n /dev/vda)"'
    if fixed_iso:
        if not offline or alongside != "free" or test_aur:
            raise ValueError("fixed ISO tests require an offline installation in free space")
        if ubuntu:
            guard = CASPER_FIXED_SOURCE
        else:
            # Full opens the ordinary desktop. The restricted laboratory loader
            # uses its own path and requires the additional safety preflight.
            guard = FIXED_SOURCE + (Path(__file__).with_name("check-windows-live.sh").read_text(encoding="utf-8")
                                    if protected_windows else DESKTOP_SOURCE)
            layout = "lsblk -bnro PARTUUID,START,SIZE /dev/vda1 /dev/vda2"
            guard += f'original_system_parts=$({layout})\ntest -n "$original_system_parts"\n'
            verify += f'test "$original_system_parts" = "$({layout})"\necho ESP_MSR_OK\n'
        setup = ""
    live_check = "test -f /usr/share/furros/ubuntu-live" if ubuntu else "test -d /run/archiso"
    return f"""
{live_check}
test -x /usr/lib/furros/installer/furros-installer
test -x /usr/local/bin/furros-installer
cmp -s /usr/lib/furros/installer/furros-installer /usr/local/bin/furros-installer ||
    grep -q '^exec /usr/lib/furros/installer/furros-installer ' /usr/local/bin/furros-installer
installer=(/usr/lib/furros/installer/furros-installer-backend --install)
/usr/lib/furros/installer/furros-installer-backend --version | grep -F 'protocol=1'
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(blockdev --getsize64 /dev/vda)" = 42949672960
test "$(blockdev --getss /dev/vda)" = {sector_size}
{guard}
{network}
{setup}
set -o pipefail
submit_plan() {{
    {"python3" if ubuntu else "python"} -c '{CONFIRM_TARGET}' "${{installer[0]}}"{" casper45" if casper45 else ""} | "${{installer[@]}}"
}}
submit_plan <<'PLAN'
{json.dumps(plan)}
PLAN
{verify}
"""


def live_session(base):
    if base not in ("arch", "ubuntu"):
        raise ValueError("Expected arch or ubuntu")
    script = Path(__file__).with_name("test-live-session.sh").read_text(encoding="utf-8")
    return "(\nset -- " + base + "\n" + script + "\n)\n"


def boot(args, phase, script, iso=None, *, repository=None):
    if repository is not None and (iso or args.mode != "offline" or args.test_aur):
        raise ValueError("A test repository requires an installed guest with no network")
    log = Path(phase + ".log")
    bios = getattr(args, "bios", False)
    firmware = "test ! -d" if bios else "test -d"
    guest = HEADER + firmware + " /sys/firmware/efi\n" + script
    Path("guest.sh").write_text(guest + "\necho QA_OK\nsystemctl poweroff\n", newline="\n")
    device = "virtio-blk-pci,drive=target,serial=FURROSQA"
    if getattr(args, "sector_size", 512) == 4096:
        device += ",logical_block_size=4096,physical_block_size=4096"
    cmd = ["qemu-system-x86_64", "-machine", "q35", "-accel", args.accel,
           "-cpu", "max" if args.accel == "tcg" else "host", "-smp", "2", "-m",
           # Archiso copies the Offline filesystem into a tmpfs capped at 75% of RAM.
           "8192" if getattr(args, "fixed_iso", False) and phase == "install" else "4096",
           "-display", "none", "-no-reboot", "-serial", "file:" + str(log),
           "-drive", "if=none,id=target,format=qcow2,file=disk.qcow2",
           "-device", device,
           "-nic", "none" if args.mode == "offline" and not args.test_aur else "user,model=virtio-net-pci",
           "-fw_cfg", "name=opt/furros/check,file=guest.sh"]
    if not bios:
        cmd.extend(["-drive", f"if=pflash,format=raw,readonly=on,file={args.code}",
                    "-drive", "if=pflash,format=raw,file=vars.fd"])
    if iso:
        cmd.extend(["-cdrom", str(iso), "-boot", "order=d"])
    if repository is not None:
        # QEMU treats a comma as an option separator, including in file names.
        path = str(repository.resolve(strict=True)).replace(",", ",,")
        cmd.extend(["-drive", f"if=none,id=qarepo,file={path},readonly=on,format=raw",
                    "-device", "virtio-blk-pci,drive=qarepo,serial=FURROSDATA"])
    if args.mode == "migration":
        cmd.extend(["-fw_cfg", f"name=opt/furros/migrate,file={args.migrator}"])
    for key, value in TEST_UNITS:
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
    parser.add_argument("--manual", action="store_true", help="Reuse a test root and ESP on the disposable UEFI disk")
    parser.add_argument("--fixed-iso", action="store_true",
                        help="Stage the Offline ISO on synthetic NTFS, then boot it into RAM without a CD")
    parser.add_argument("--protected-windows", action="store_true",
                        help="Use the restricted laboratory loader with --fixed-iso instead of the Full desktop")
    parser.add_argument("--bios", action="store_true", help="Use QEMU's default SeaBIOS")
    parser.add_argument("--desktop", choices=["xfce", "kde"], default="xfce")
    parser.add_argument("--kernel", choices=ARCH_KERNELS, default="linux",
                        help="Choose the installer's default kernel and verify it on first boot")
    parser.add_argument("--check-live", action="store_true", help="Check mapped Xfce windows before partitioning")
    parser.add_argument("--code", type=Path, help="OVMF code")
    parser.add_argument("--vars", type=Path, help="matching template or legacy VM NVRAM")
    parser.add_argument("--migrator", type=Path, help="trusted standalone guided migration script")
    parser.add_argument("--sector-size", type=int, choices=[512, 4096], default=512)
    parser.add_argument("--filesystem", choices=["ext4", "btrfs"], default="ext4")
    parser.add_argument("--accel", choices=["kvm", "tcg"], default="kvm")
    parser.add_argument("--timeout", type=int, default=5400, help="seconds per boot")
    parser.add_argument("--test-aur", action="store_true",
                        help="Use networking even on Offline and check both optional AUR packages after reboot")
    args = parser.parse_args()
    if args.protected_windows and not args.fixed_iso:
        parser.error("--protected-windows requires --fixed-iso")
    if args.manual and (args.bios or args.fixed_iso or args.alongside or args.mode == "migration"):
        parser.error("--manual requires a separate UEFI ISO installation")
    if args.fixed_iso:
        if args.mode != "offline" or args.bios or args.test_aur or args.alongside == "shrink":
            parser.error("--fixed-iso requires offline UEFI, no network and free space")
        args.alongside = "free"
    if args.mode == "migration" and (args.sector_size != 512 or args.filesystem != "ext4"):
        parser.error("disk layout options require an ISO")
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
    if args.mode == "migration" and args.kernel != "linux":
        parser.error("--kernel requires an ISO installation")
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
cp /sys/firmware/qemu_fw_cfg/by_name/opt/furros/migrate/raw /run/migrate.sh
bash /run/migrate.sh --check
"""
        boot(args, "migration-1", preflight + migrate)
        boot(args, "migration-2", migrate)
    else:
        subprocess.run(create + ["disk.qcow2", "40G"], check=True)
        script = install(args.mode == "offline", args.test_aur, args.desktop, args.alongside,
                         filesystem=args.filesystem, sector_size=args.sector_size, fixed_iso=args.fixed_iso,
                         manual=args.manual, kernel=args.kernel, protected_windows=args.protected_windows)
        if args.fixed_iso:
            boot(args, "stage", stage_fixed_iso(args.image.stat().st_size,
                                                protected_windows=args.protected_windows), args.image)
        if args.check_live:
            script = live_session("arch") + script
        boot(args, "install", script, None if args.fixed_iso else args.image)
    system = boot_check(args.kernel, migration=args.mode == "migration")
    checks = system + GREETER
    if args.desktop == "kde":
        # Autologin skips the greeter. Require a working session for the test user.
        checks = system + """
pacman -Q plasma-workspace
for attempt in {1..120}; do
    if pgrep -u furqa -x plasmashell && pgrep -u furqa -x kwin_wayland; then break; fi
    sleep 2
done
systemctl is-active display-manager
pgrep -u furqa -x plasmashell
pgrep -u furqa -x kwin_wayland
"""
    if args.mode != "migration":
        checks += f'test "$(findmnt -no FSTYPE /)" = {args.filesystem}\n'
        checks += f'test "$(blockdev --getss /dev/vda)" = {args.sector_size}\n'
        checks += "test -x /usr/local/bin/furros-control-center\n"
        checks += "test -s /usr/share/applications/furros-control-center.desktop\n"
        checks += "test -x /usr/lib/furros/update-center/center\n"
        checks += "test -x /usr/lib/furros/update-center/furros-update-dialog\n"
        checks += "test -s /usr/share/applications/furros-update-center.desktop\n"
        checks += "test -s /etc/pacman.d/hooks/05-furros-snapshot.hook\n"
        checks += "test -x /usr/lib/furros/snapshot-before-upgrade\n"
        checks += "/usr/local/bin/furros-update --verify-boot\n"
        checks += "test ! -e /etc/sudoers.d/99-furros-install\n"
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
