#!/usr/bin/env python3
"""Build the x86-64 GRUB Live launcher inside the R4 live environment."""
from pathlib import Path
import tempfile
import hashlib
import subprocess
import sys

CONFIG = """set fid=11111111-2222-3333-4444-555555555555
search --no-floppy --file --set=win /FurrOS/live.iso
loopback live ($win)/FurrOS/live.iso
linux (live)/arch/boot/x86_64/vmlinuz-linux archisobasedir=arch img_dev=/dev/disk/by-partuuid/$fid img_loop=FurrOS/live.iso copytoram=y furros_keep_windows=$fid
initrd (live)/arch/boot/x86_64/initramfs-linux.img
boot
echo "FurrOS Live failed. Select Windows Boot Manager."
sleep 6
exit
"""
MODULES = "part_gpt ntfs ntfscomp fat iso9660 search search_fs_file loopback linux normal boot echo sleep test"
EXPECTED = "d9ff7b709a21629022195f8d79ad01dcfc1317bf7f524d4c2c499d65b9b38662"


UBUNTU = """set fid=11111111-2222-3333-4444-555555555555
search --no-floppy --file --set=win /FurrOS/live.iso
loopback live ($win)/FurrOS/live.iso
linux (live)/casper/vmlinuz boot=casper furros_ram=$fid quiet splash ---
initrd (live)/casper/initrd
boot
echo "FurrOS Live failed. Select Windows Boot Manager."
sleep 6
exit
"""


def main():
    edition = sys.argv[2] if len(sys.argv) > 2 else "r4"
    config = {"r4": CONFIG, "ubuntu": UBUNTU, "arch": CONFIG}[edition]
    with tempfile.TemporaryDirectory() as work:
        cfg = Path(work) / "boot.cfg"
        out = Path(work) / "live.efi"
        cfg.write_bytes(config.encode().ljust(475, b" "))
        subprocess.run(["grub-mkimage", "-O", "x86_64-efi", "-C", "none", "-p", "/EFI/FurrOS-Live",
                        "-c", str(cfg), "-o", str(out), *MODULES.split()], check=True)
        data = out.read_bytes()
        if edition == "r4" and hashlib.sha256(data).hexdigest() != EXPECTED:
            raise SystemExit("Unexpected GRUB build. Use the GRUB package from R4.")
        if data.count(b"11111111-2222-3333-4444-555555555555") != 1 or data[:2] != b"MZ":
            raise SystemExit("Invalid GRUB template")
        Path(sys.argv[1]).write_bytes(data)


if __name__ == "__main__":
    main()
