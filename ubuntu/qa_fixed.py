"""Reproduce the Windows downloader's NTFS + EFI boot on an isolated guest."""
import hashlib
from pathlib import Path

import qemu_smoke


TEMPLATE_SHA256 = "9486c819957ad7439410589731bfcd53e2abbbebe7179bcc7fc7aa256a1a0ee2"
MARKER = b"11111111-2222-3333-4444-555555555555"


def stage(template: Path, size: int) -> str:
    data = template.read_bytes()
    if (hashlib.sha256(data).hexdigest() != TEMPLATE_SHA256 or data.count(MARKER) != 1
            or data.count(b"boot=casper furros_ram=$fid") != 1):
        raise ValueError("Unrecognized Ubuntu EFI template")
    # Use an unmodified boot template except for the same GUID that the EXE sets.
    return r"""
test -f /usr/share/furros/ubuntu-live
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(blockdev --getsize64 /dev/vda)" = 42949672960
test "$(lsblk -nr -o NAME /dev/vda)" = vda
test -z "$(wipefs -n /dev/vda)"
test "$(findmnt -no SOURCE /cdrom)" = /dev/sr0
""" + qemu_smoke.NTFS_SETUP.replace("NTFS_END", "+14G").replace("+512M", "+100M") + r"""
test "$(lsblk -dn -o SERIAL /dev/vdb)" = FURROSEFI
test "$(blockdev --getro /dev/vdb)" = 1
echo FURROS_ESP_STAGING
mount -t vfat /dev/vda1 /run/qa-data
mkdir -p /run/qa-data/EFI/BOOT
python3 - "$uuid" <<'PY'
from pathlib import Path
from uuid import UUID
import sys
src = Path("/dev/vdb").read_bytes()
guid = str(UUID(sys.argv[1])).encode("ascii")
dst = Path("/run/qa-data/EFI/BOOT/BOOTX64.EFI")
dst.write_bytes(src.replace(b"11111111-2222-3333-4444-555555555555", guid))
PY
umount /run/qa-data
ntfs-3g /dev/vda3 /run/qa-data
mkdir /run/qa-data/FurrOS
echo FURROS_ISO_COPY
dd if=/dev/sr0 of=/run/qa-data/FurrOS/live.iso bs=1M count=ISO_BYTES iflag=count_bytes,fullblock conv=fsync
test "$(stat -c %s /run/qa-data/FurrOS/live.iso)" = ISO_BYTES
umount /run/qa-data
echo FURROS_NTFS_STAGED
""".replace("ISO_BYTES", str(size))


def install_from_ram(tmp: Path, script: Path, observer: str) -> list[str]:
    """Inject test checks over fw_cfg, leaving the ISO and the EFI boot path intact."""
    check = qemu_smoke.live_session("ubuntu")
    plan = qemu_smoke.install(True, alongside="free", fixed_iso=True, ubuntu=True)
    command = (qemu_smoke.HEADER + "(\n" + check + "\n)\n" + plan + observer
               + "\necho FURROS_RAM_INSTALL_OK\nsystemctl --no-block poweroff\n")
    script.write_text(command, encoding="utf-8")
    extra = ["-fw_cfg", f"name=opt/furros/check,file={script}"]
    for key, value in qemu_smoke.TEST_UNITS:
        file = tmp / key
        file.write_text(f"io.systemd.credential:{key}={value}", encoding="utf-8")
        extra.extend(["-smbios", f"type=11,path={file}"])
    return extra
