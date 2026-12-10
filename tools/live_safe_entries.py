"""Add safe graphics and text recovery entries to the live ISO boot menus.

The normal entry keeps hardware graphics enabled. Safe graphics starts an X11
session with software rendering, and the recovery console skips the display manager.
    python3 live_safe_entries.py <archiso profile dir>"""
import pathlib
import re
import sys

P = pathlib.Path(sys.argv[1])
ENTRIES = (
    ("safe", "safe graphics", "nomodeset furros.live=safe plymouth.enable=0"),
    ("console", "recovery console", "nomodeset plymouth.enable=0 systemd.unit=multi-user.target"),
)


def boot_line(line, options):
    line = re.sub(r"\s+(?:quiet|splash|loglevel=\d+)(?=\s|$)", "", line)
    return f"{line} {options}"

# UEFI: 01-archiso-linux.conf -> 03-archiso-linux-safe.conf
e = P / "efiboot/loader/entries/01-archiso-linux.conf"
if e.exists():
    original = e.read_text()
    for sort_key, (name, title, options) in enumerate(ENTRIES, 3):
        s = re.sub(r"^(title\s+.*)$", rf"\1 - {title}", original, count=1, flags=re.M)
        s = re.sub(r"^sort-key\s+.*$", f"sort-key {sort_key:02}", s, flags=re.M)
        s = re.sub(r"^(options\s+.*)$", lambda m: boot_line(m.group(1), options), s, count=1, flags=re.M)
        (e.parent / f"{sort_key:02}-archiso-linux-{name}.conf").write_text(s)

# BIOS: the first LABEL block of archiso_sys-linux.cfg, copied as LABEL archsafe
f = P / "syslinux/archiso_sys-linux.cfg"
if f.exists():
    s = f.read_text()
    m = re.search(r"^LABEL .*?(?=^LABEL |^# |\Z)", s, flags=re.M | re.S)
    if m:
        blocks = []
        for name, title, options in ENTRIES:
            b = re.sub(r"^LABEL \S+", f"LABEL arch{name}", m.group(0), count=1, flags=re.M)
            b = re.sub(r"^(\s*MENU LABEL .*)$", rf"\1 - {title}", b, count=1, flags=re.M)
            b = re.sub(r"^(\s*APPEND .*)$", lambda x: boot_line(x.group(1), options), b, count=1, flags=re.M)
            blocks.append(b.rstrip("\n"))
        s = s[:m.end()].rstrip("\n") + "\n\n" + "\n\n".join(blocks) + "\n\n" + s[m.end():]
        f.write_text(s)
        print("bios: safe and recovery entries")

# GRUB: the menuentry with --id 'archlinux', copied as 'archlinux-safe'
for g in (P / "grub/grub.cfg", P / "grub/loopback.cfg"):
    if not g.exists():
        continue
    s = g.read_text()
    m = re.search(r"^menuentry [^\n]*--id 'archlinux' \{\n.*?^\}\n", s, flags=re.M | re.S)
    if not m:
        continue
    blocks = []
    for name, title, options in ENTRIES:
        b = m.group(0).replace("--id 'archlinux'", f"--id 'archlinux-{name}'", 1)
        b = re.sub(r'^menuentry "([^"]*)"', rf'menuentry "\1 - {title}"', b, count=1, flags=re.M)
        b = re.sub(r"^(\s*linux(?:efi)? .*)$", lambda x: boot_line(x.group(1), options), b, count=1, flags=re.M)
        blocks.append(b)
    s = s[:m.end()] + "\n" + "\n".join(blocks) + s[m.end():]
    g.write_text(s)
    print(f"grub: safe and recovery entries in {g.name}")
