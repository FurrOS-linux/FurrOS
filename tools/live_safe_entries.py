"""Add safe graphics and text recovery entries to the live ISO boot menus.

The normal entry keeps hardware graphics enabled. Safe graphics starts an X11
session with software rendering, and the recovery console skips the display manager.
    python3 live_safe_entries.py <archiso profile dir>"""
import pathlib
import re
import sys

P = pathlib.Path(sys.argv[1])
ENTRIES = (
    ("software", "software graphics (KMS)", "furros.live=safe plymouth.enable=0"),
    ("safe", "safe graphics (nomodeset)", "nomodeset furros.live=safe plymouth.enable=0"),
    ("console", "recovery console", "nomodeset plymouth.enable=0 systemd.unit=multi-user.target"),
    ("lts", "LTS kernel", "plymouth.enable=0"),
)
BIOS_HELP = {
    "software": (
        "Keep the display driver and use software rendering.\n"
        "If the screen goes blank, restart and choose safe graphics."
    ),
    "safe": (
        "Use the BIOS display without kernel mode setting (nomodeset).\n"
        "No picture? Try software graphics or the recovery console."
    ),
    "console": (
        "Start in text mode without the graphical installer.\n"
        "Run furros-live-report for a diagnostic summary."
    ),
    "lts": (
        "Try the long-term support kernel if the normal entry freezes.\n"
        "Choose the kernel for your installed system in the installer."
    ),
}


def boot_line(line, options):
    line = re.sub(r"\s+(?:quiet|splash|loglevel=\d+)(?=\s|$)", "", line)
    return f"{line} {options}"


def select_kernel(entry, name):
    """Keep the supplied paths and UUID, changing kernel and initramfs together."""
    if name not in ("lts", "ia32-lts"):
        return entry
    entry, kernels = re.subn(r"/vmlinuz-linux(?=\s|$)", "/vmlinuz-linux-lts", entry)
    entry, images = re.subn(r"/initramfs-linux\.img(?=\s|$)", "/initramfs-linux-lts.img", entry)
    if kernels != 1 or images != 1:
        raise ValueError("unexpected kernel or initramfs path in the archiso profile")
    return entry


EFI_ENTRIES = ENTRIES + (
    ("ia32", "32-bit UEFI compatibility", "efi=noruntime plymouth.enable=0"),
    ("ia32-lts", "32-bit UEFI compatibility (LTS)", "efi=noruntime plymouth.enable=0"),
)

# UEFI: preserve the first two entries and add the fallback choices.
e = P / "efiboot/loader/entries/01-archiso-linux.conf"
if e.exists():
    original = e.read_text()
    for sort_key, (name, title, options) in enumerate(EFI_ENTRIES, 3):
        s = re.sub(r"^(title\s+.*)$", rf"\1 - {title}", original, count=1, flags=re.M)
        s = re.sub(r"^sort-key\s+.*$", f"sort-key {sort_key:02}", s, flags=re.M)
        s = re.sub(r"^(options\s+.*)$", lambda m: boot_line(m.group(1), options), s, count=1, flags=re.M)
        if name in ("ia32", "ia32-lts"):
            s = "architecture IA32\n" + re.sub(r"^architecture[^\S\n]+[^\n]*\n?", "", s, flags=re.M)
        (e.parent / f"{sort_key:02}-archiso-linux-{name}.conf").write_text(select_kernel(s, name))

# BIOS: the first LABEL block of archiso_sys-linux.cfg, copied as LABEL archsafe
f = P / "syslinux/archiso_sys-linux.cfg"
if f.exists():
    s = f.read_text()
    m = re.search(r"^LABEL .*?(?=^LABEL |^# |\Z)", s, flags=re.M | re.S)
    if m:
        blocks = []
        for name, title, options in ENTRIES:
            if name == "safe" and not any(arg.startswith("vga=") for arg in m.group().split()):
                title = "safe graphics (800x600)"
                options = "vga=0x314 " + options
            b = re.sub(r"^LABEL \S+", f"LABEL arch{name}", m.group(0), count=1, flags=re.M)
            b = re.sub(r"^(\s*MENU LABEL .*)$", rf"\1 - {title}", b, count=1, flags=re.M)
            b = re.sub(r"^(\s*APPEND .*)$", lambda x: boot_line(x.group(1), options), b, count=1, flags=re.M)
            b = re.sub(
                r"^[ \t]*TEXT HELP[ \t]*\n.*?^[ \t]*ENDTEXT[ \t]*$",
                lambda _: f"TEXT HELP\n{BIOS_HELP[name]}\nENDTEXT",
                b, count=1, flags=re.M | re.S,
            )
            blocks.append(select_kernel(b, name).rstrip("\n"))
        s = s[:m.end()].rstrip("\n") + "\n\n" + "\n\n".join(blocks) + "\n\n" + s[m.end():]
        f.write_text(s)
        print("bios: safe, recovery and LTS entries")

# GRUB: the menuentry with --id 'archlinux', copied as 'archlinux-safe'
for g in (P / "grub/grub.cfg", P / "grub/loopback.cfg"):
    if not g.exists():
        continue
    s = g.read_text()
    m = re.search(r"^menuentry [^\n]*--id 'archlinux' \{\n.*?^\}\n", s, flags=re.M | re.S)
    if not m:
        continue
    blocks = []
    for name, title, options in EFI_ENTRIES:
        b = m.group(0).replace("--id 'archlinux'", f"--id 'archlinux-{name}'", 1)
        b = re.sub(r'^menuentry "([^"]*)"', rf'menuentry "\1 - {title}"', b, count=1, flags=re.M)
        b = re.sub(r"^(\s*linux(?:efi)? .*)$", lambda x: boot_line(x.group(1), options), b, count=1, flags=re.M)
        if name in ("ia32", "ia32-lts"):
            b = 'if [ "$grub_platform" = efi -a "$grub_cpu" = i386 ]; then\n' + b + "fi\n"
        blocks.append(select_kernel(b, name))
    s = s[:m.end()] + "\n" + "\n".join(blocks) + s[m.end():]
    g.write_text(s)
    print(f"grub: safe, recovery and LTS entries in {g.name}")
