#!/usr/bin/env python3
"""FurrOS hardware detection: which graphics drivers a machine needs.

Used by the installer (to pick packages) and installed as `furros-drivers` (to check or install
drivers later, e.g. after changing the graphics card).

NVIDIA generations are told apart by PCI device id, which is reliable even when the pci.ids
database is too old to know the card's name:
    >= 0x1e00            Turing and newer (GTX 16xx, RTX 20xx+) -> open kernel modules (nvidia-open)
    0x1340 .. 0x1dff     Maxwell / Pascal / Volta (GTX 750 .. GTX 10xx) -> no longer in the Arch repos:
                         free nouveau driver now, the legacy proprietary one (nvidia-580xx) comes from [furros] or the AUR
    older                Kepler and before -> nouveau only
"""
import re
import shutil
import subprocess
import sys
from pathlib import Path

NVIDIA, AMD, INTEL = "10de", "1002", "8086"


def _lspci():
    try:
        return subprocess.run(["lspci", "-nn"], capture_output=True, text=True, check=False).stdout
    except FileNotFoundError:
        return ""


def gpus(lspci_text=None):
    """Display controllers (PCI class 03xx) as dicts: vendor, device (hex ids), name."""
    text = _lspci() if lspci_text is None else lspci_text
    res = []
    for line in text.splitlines():
        m = re.search(r"\[03[0-9a-f]{2}\]:\s*(.*?)\s*\[([0-9a-f]{4}):([0-9a-f]{4})\]", line)
        if m:
            name = re.sub(r"\s*\(rev [0-9a-f]+\)$", "", m.group(1)).strip()
            res.append({"vendor": m.group(2), "device": m.group(3), "name": pretty(m.group(2), name)})
    return res


# Only select the proprietary wl driver for this list. Its blacklist would disable
# the in-kernel drivers used by other Broadcom adapters.
BROADCOM_WL = {"4311", "4312", "4727", "4328", "432b", "4353", "4357", "4358", "4359", "4331", "43b1", "43a0",
               "4365"}


def broadcom_wl_wifi(lspci_text=None):
    """Names of Broadcom Wi-Fi controllers (PCI class 0280) selected for wl."""
    text = _lspci() if lspci_text is None else lspci_text
    res = []
    for line in text.splitlines():
        m = re.search(r"\[0280\]:\s*(.*?)\s*\[(14e4):([0-9a-f]{4})\]", line)
        if m and m.group(3) in BROADCOM_WL:
            res.append(re.sub(r"\s*\(rev [0-9a-f]+\)$", "", m.group(1)).strip())
    return res


# USB vendors of fingerprint readers that libfprint drives (Synaptics, Goodix, Validity, Upek, FPC, Egis,
# AuthenTec, Focaltech, Elan). Elan also makes USB touchscreens, so for it only its fingerprint product range 0cxx.
FINGERPRINT_VENDORS = {"06cb", "27c6", "138a", "147e", "10a5", "1c7a", "08ff", "2808"}


def fingerprint_reader(root="/sys/bus/usb/devices"):
    """Is there a USB fingerprint reader? Then fprintd goes in, and the reader works on the lock screen."""
    for d in Path(root).glob("*"):
        try:
            v = (d / "idVendor").read_text().strip().lower()
            p = (d / "idProduct").read_text().strip().lower()
        except OSError:
            continue
        if v in FINGERPRINT_VENDORS or (v == "04f3" and p.startswith("0c")):
            return True
    return False


def pretty(vendor, name):
    """'NVIDIA Corporation GA106 [GeForce RTX 3060]' -> 'NVIDIA GeForce RTX 3060'."""
    short = {NVIDIA: "NVIDIA", AMD: "AMD", INTEL: "Intel"}.get(vendor, "")
    inner = re.findall(r"\[([^\]]+)\]", name)
    model = inner[-1] if inner and inner[-1] not in ("AMD/ATI",) else re.sub(r"^.*?(Corporation|Inc\.)\s*", "", name)
    return f"{short} {model}".strip() if short and short.lower() not in model.lower() else model


def nvidia_family(device):
    d = int(device, 16)
    if d >= 0x1E00:
        return "open"
    if d >= 0x1340:
        return "legacy"
    return "nouveau"


def is_laptop():
    try:
        return Path("/sys/class/dmi/id/chassis_type").read_text().strip() in {"8", "9", "10", "14", "31", "32"}
    except OSError:
        return any(p.name.startswith("BAT") for p in Path("/sys/class/power_supply").glob("BAT*"))


def virt():
    try:
        v = subprocess.run(["systemd-detect-virt", "--vm"], capture_output=True, text=True).stdout.strip()
        return "" if v == "none" else v
    except FileNotFoundError:
        return ""


def plan(cards=None, multilib=False, laptop=None, vm=None):
    """What to install for these cards. Returns a dict:
        packages     list of standard driver packages
        broadcom     detected Wi-Fi adapters selected for the optional wl driver
        nvidia       "open" | "legacy" | "nouveau" | None (the NVIDIA card's driver, if any)
        early_kms    kernel modules to load from the initramfs (proprietary NVIDIA)
        drop_kms     True when the initramfs `kms` hook must go (it would pull in nouveau)
        notes        list of (level, text_key, args) for the UI ("ok" / "warn")
    """
    cards = gpus() if cards is None else cards
    laptop = is_laptop() if laptop is None else laptop
    vm = virt() if vm is None else vm
    pk = ["mesa", "vulkan-icd-loader", "mesa-utils"]
    if multilib:
        pk += ["lib32-mesa", "lib32-vulkan-icd-loader"]
    res = {"packages": pk, "nvidia": None, "early_kms": [], "drop_kms": False, "notes": []}
    vendors = {c["vendor"] for c in cards}
    families = {nvidia_family(card["device"]) for card in cards if card["vendor"] == NVIDIA}
    mixed_nvidia = len(families) > 1
    if mixed_nvidia:
        res["notes"].append(("warn", "Для установленных карт NVIDIA нужны разные ветки драйвера. "
                                     "Для установки использую nouveau.", []))

    for c in cards:
        if c["vendor"] == NVIDIA:
            fam = "nouveau" if mixed_nvidia else nvidia_family(c["device"])
            res["nvidia"] = fam
            if fam == "open":
                pk += ["nvidia-open", "nvidia-utils", "nvidia-settings"]
                if multilib:
                    pk.append("lib32-nvidia-utils")
                res["early_kms"] = ["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"]
                res["drop_kms"] = True
                res["notes"].append(("ok", "{0}: драйвер NVIDIA (открытые модули)", [c["name"]]))
            else:
                pk.append("vulkan-nouveau")
                # Steam needs a 32-bit Vulkan driver too: without this one pacman picks lib32-nvidia-utils, whose
                # nvidia-utils blacklists nouveau while no NVIDIA kernel module is installed -> no GPU at all
                if multilib:
                    pk.append("lib32-vulkan-nouveau")
                if fam == "legacy":
                    # nouveau often finds no monitor on these cards (GP107 over HDMI: "Cannot find any crtc or sizes")
                    # and leaves a black screen. The installer adds the proprietary 580xx driver from [furros] once that
                    # repository is set up; nouveau above stays as the fallback if that fails
                    res["repo_packages"] = ["linux-headers", "nvidia-580xx-dkms", "nvidia-580xx-utils"]
                    if multilib:
                        res["repo_packages"].append("lib32-nvidia-580xx-utils")
                    res["repo_card"] = c["name"]
                    res["notes"].append(("warn", "{0}: NVIDIA 580 требует проверки совместимости с Xorg. "
                                         "Запасной драйвер — Nouveau.", [c["name"]]))
                elif not mixed_nvidia:
                    res["notes"].append(("warn", "{0}: свободный драйвер nouveau для старой NVIDIA.", [c["name"]]))
        elif c["vendor"] == AMD:
            pk.append("vulkan-radeon")
            if multilib:
                pk.append("lib32-vulkan-radeon")
            res["notes"].append(("ok", "{0}: драйвер AMD зависит от поколения карты.", [c["name"]]))
        elif c["vendor"] == INTEL:
            pk += ["vulkan-intel", "intel-media-driver", "libva-intel-driver"]
            if multilib:
                pk.append("lib32-vulkan-intel")
            res["notes"].append(("ok", "{0}: драйвер Intel", [c["name"]]))
        else:
            res["notes"].append(("ok", "{0}: стандартный драйвер", [c["name"]]))

    # no Vulkan driver for this card (VMs, unknown GPUs): when a desktop needs vulkan-driver (COSMIC does),
    # pacman --noconfirm would take the first provider, nvidia-utils, which also blacklists nouveau
    if res["nvidia"] != "open" and not {"vulkan-nouveau", "vulkan-radeon", "vulkan-intel"} & set(pk):
        pk.append("vulkan-swrast")
        if multilib:
            pk.append("lib32-vulkan-swrast")

    # laptops with a discrete NVIDIA card next to the built-in one: run apps on it with `prime-run`
    # nvidia-prime would pull in nvidia-utils and disable the nouveau fallback on Pascal.
    if res["nvidia"] == "open" and laptop and vendors & {AMD, INTEL}:
        pk.append("nvidia-prime")
        res["notes"].append(("ok", "Две видеокарты: игры можно запускать на NVIDIA через prime-run", []))

    if fingerprint_reader():
        pk.append("fprintd")
        res["notes"].append(("ok", "Сканер отпечатков пальцев: вход по пальцу (fprintd)", []))

    res["broadcom"] = broadcom_wl_wifi()
    for name in res["broadcom"]:
        res["notes"].append(("ok", "{0}: драйвер Wi-Fi Broadcom (DKMS)", [name]))

    if vm == "oracle":
        pk.append("virtualbox-guest-utils")
    elif vm in ("kvm", "qemu"):
        pk += ["qemu-guest-agent", "spice-vdagent"]
    elif vm == "vmware":
        pk.append("open-vm-tools")
    elif vm == "microsoft":
        pk.append("hyperv")
    if not cards:
        res["notes"].append(("warn", "Видеокарту определить не удалось, поставлю универсальный драйвер", []))

    seen, out = set(), []
    for p in pk:
        if p not in seen:
            seen.add(p)
            out.append(p)
    res["packages"] = out
    return res


KERNELS = ("linux", "linux-zen", "linux-lts", "linux-cachyos", "linux-furros")


def broadcom_packages(kernels):
    headers = [f"{kernel}-headers" for kernel in dict.fromkeys(kernels) if kernel in KERNELS]
    return ["broadcom-wl-dkms", *headers]


CHECK_MODULES = "/usr/lib/furros/drivers/check-modules"


def verify_modules(kernels, kind, repair=False, sudo=False):
    """Retry DKMS for installed releases only, then verify every selected kernel."""
    cmd = [CHECK_MODULES, kind, *kernels]
    try:
        if subprocess.run(cmd).returncode == 0:
            return True
        if not repair or kind == "nvidia":
            return False
        for base in sorted(Path("/usr/lib/modules").glob("*/pkgbase")):
            if base.read_text().strip() in kernels and (base.parent / "vmlinuz").is_file():
                subprocess.run([*(["sudo"] if sudo else []), "/usr/bin/dkms", "autoinstall", "-k", base.parent.name])
        return subprocess.run(cmd).returncode == 0
    except OSError as error:
        print(f"Driver verification failed: {error}", file=sys.stderr)
        return False


def installed_modules():
    if any(_installed(n) for n in ("nvidia-open-dkms", "nvidia-dkms", "nvidia-580xx-dkms")):
        yield "nvidia-dkms"
    elif _installed("nvidia-open") or _installed("nvidia"):
        yield "nvidia"
    if _installed("broadcom-wl-dkms"):
        yield "wl"


def for_kernels(res, kernels, dkms=False):
    """Fit a plan() to the installed kernels. Prebuilt nvidia-open is built for the stock `linux` only: with zen, lts
    or the CachyOS kernel (including the legacy package) the module comes from nvidia-open-dkms, built for every kernel,
    which needs each kernel's headers."""
    kernels = [k for k in kernels if k in KERNELS] or ["linux"]
    headers = [k + "-headers" for k in kernels]
    if "nvidia-open" in res["packages"] and (dkms or kernels != ["linux"]):
        i = res["packages"].index("nvidia-open")
        res["packages"][i:i + 1] = ["nvidia-open-dkms", *headers]
    if res.get("repo_packages"):
        res["repo_packages"] = headers + [p for p in res["repo_packages"] if p != "linux-headers"]
    # AMD GCN 1.0/1.1 cards (Radeon HD 7000, R7/R9 200, 2012-2014) get the old radeon driver, with no Vulkan
    # (no Steam/Proton), on kernels before 6.19; 6.19 moved the dedicated cards to amdgpu. linux-lts is older:
    # hand them to amdgpu there too (kernel module options si_support/cik_support; newer GCN ignores them)
    if "vulkan-radeon" in res["packages"] and "linux-lts" in kernels:
        res["modprobe"] = {"20-furros-amdgpu.conf": "options amdgpu si_support=1 cik_support=1\n"
                                                    "options radeon si_support=0 cik_support=0\n"}
    return res


# ------------------------------------------------------------------ furros-drivers (CLI)
def _installed(p):
    return subprocess.run(["pacman", "-Q", p], capture_output=True).returncode == 0


def installed_kernels():
    return [k for k in KERNELS if _installed(k)] or ["linux"]


def multilib_enabled():
    result = subprocess.run(["pacman-conf", "--repo-list"], capture_output=True, text=True, check=True)
    return "multilib" in result.stdout.splitlines()


XORG_GUARD = "/usr/lib/furros/update-center/xorg_guard.py"


def xorg_hooks():
    result = subprocess.run(["/usr/bin/python3", "-I", XORG_GUARD, "--hook-dirs"],
                            stdout=subprocess.PIPE, text=True)
    if result.returncode:
        raise SystemExit(result.returncode)
    return result.stdout.splitlines()


def main(argv):
    kernels = installed_kernels()
    if argv == ["--verify"]:
        checks = [verify_modules(kernels, kind) for kind in installed_modules()]
        if not checks:
            print("No managed external kernel modules are installed.")
        return 0 if all(checks) else 1
    if argv not in ([], ["--install"], ["--install", "--noconfirm"], ["--noconfirm", "--install"]):
        print("furros-drivers [--verify | --install [--noconfirm] | --nvidia-legacy | --display-report [--previous] | --repair-x11 [--check]]", file=sys.stderr)
        return 2
    p = for_kernels(plan(multilib=multilib_enabled()), kernels)
    print("🐾 FurrOS: видеокарты / graphics cards\n")
    for level, text, args in p["notes"]:
        print(("  ✓ " if level == "ok" else "  ! ") + text.format(*args))
    packages = p["packages"]
    if p["broadcom"]:
        packages = list(dict.fromkeys(packages + broadcom_packages(kernels)))
    missing = [x for x in packages if not _installed(x)]
    print("\nНужные пакеты / packages:", " ".join(packages))
    if not missing:
        print("✓ Всё уже установлено / everything is installed")
    else:
        print("Не хватает / missing:", " ".join(missing))
    if "--install" not in argv:
        if missing:
            print("\nПоставить: sudo furros-drivers --install")
        if p["nvidia"] == "legacy":
            print("Фирменный драйвер для старой NVIDIA: furros-drivers --nvidia-legacy")
        if any(not (Path("/etc/modprobe.d") / n).exists() for n in (p.get("modprobe") or {})):
            print("Старая AMD на ядре LTS: включить драйвер amdgpu (Vulkan) — sudo furros-drivers --install")
        if p["nvidia"] in ("legacy", "nouveau") and _installed("nvidia-utils") and not _installed("nvidia-580xx-utils"):
            print("! nvidia-utils отключает nouveau. Проверь, какой пакет драйвера установлен для этой видеокарты.")
            if p["nvidia"] == "legacy":
                print("Для поддерживаемых карт: furros-drivers --nvidia-legacy")
        return 0
    if missing:
        hooks = xorg_hooks() if _installed("nvidia-580xx-utils") else []
        r = subprocess.run(["pacman", "-Syu", *hooks, "--needed", *(["--noconfirm"] if "--noconfirm" in argv else []), *missing])
        if r.returncode:
            return r.returncode
    for kind in installed_modules():
        if not verify_modules(installed_kernels(), kind, repair=True):
            print("Incomplete driver installation. Check the kernel headers and dkms status.", file=sys.stderr)
            return 1
    rebuild = bool(p["early_kms"])
    for name, text in (p.get("modprobe") or {}).items():
        f = Path("/etc/modprobe.d") / name
        if not f.exists() or f.read_text() != text:
            f.write_text(text)
            rebuild = True
    if p["early_kms"]:
        Path("/etc/mkinitcpio.conf.d").mkdir(parents=True, exist_ok=True)
        Path("/etc/mkinitcpio.conf.d/furros-nvidia.conf").write_text(
            f"MODULES=({' '.join(p['early_kms'])})\n")
        conf = Path("/etc/mkinitcpio.conf.d/furros.conf")
        if conf.exists():
            conf.write_text(re.sub(r"\bkms ", "", conf.read_text()))
        subprocess.run(["sh", "-c", NVIDIA_SLEEP_FIX])
    if rebuild:
        result = subprocess.run(["mkinitcpio", "-P"])
        if result.returncode:
            return result.returncode
    print("✓ Готово. Перезагрузи компьютер / Done, please reboot")
    return 0


# the classic "black screen after waking up" on NVIDIA: keep the video memory across suspend and run NVIDIA's own
# suspend/hibernate/resume helpers (the installer does the same; this covers cards added or switched later)
NVIDIA_SLEEP_FIX = ("printf 'options nvidia NVreg_PreserveVideoMemoryAllocations=1\\n' > /etc/modprobe.d/80-furros-nvidia-sleep.conf"
                    "; systemctl enable nvidia-suspend.service nvidia-hibernate.service nvidia-resume.service 2>/dev/null; true")


def legacy_nvidia(argv):
    """Proprietary driver for Maxwell/Pascal cards: prebuilt in [furros] when available, otherwise from the AUR."""
    families = {nvidia_family(card["device"]) for card in gpus() if card["vendor"] == NVIDIA}
    if not families:
        print("Карта NVIDIA не обнаружена. Проверь вывод lspci -nn. / No NVIDIA GPU detected.",
              file=sys.stderr)
        return 2
    if families != {"legacy"}:
        print("Обнаруженная конфигурация NVIDIA требует другой ветки драйвера. NVIDIA 580xx не установлен.",
              file=sys.stderr)
        return 2
    pkgs = [k + "-headers" for k in installed_kernels()] + ["nvidia-580xx-dkms", "nvidia-580xx-utils"]
    in_repo = subprocess.run(["pacman", "-Si", "furros/nvidia-580xx-dkms"], capture_output=True).returncode == 0
    if in_repo:
        if multilib_enabled():
            pkgs.append("lib32-nvidia-580xx-utils")
        print("Ставлю nvidia-580xx из репозитория FurrOS (вместе с обновлением системы).")
        print("Если спросят про конфликт с nvidia-utils / lib32-nvidia-utils — отвечай y: они заменятся на nvidia-580xx.")
        r = subprocess.run(["sudo", "pacman", "-Syu", *xorg_hooks(), "--needed", *pkgs]).returncode
    else:
        if subprocess.run(["/usr/bin/python3", "-I", XORG_GUARD, "--aur"]).returncode:
            return 1
        helper = shutil.which("yay") or shutil.which("paru")
        if not helper:
            print("Нужен помощник AUR (yay). Поставь набор «AUR» или: https://aur.archlinux.org/packages/yay-bin")
            return 1
        if multilib_enabled():
            pkgs.append("lib32-nvidia-580xx-utils")
        print("Ставлю nvidia-580xx-dkms из AUR. Это займёт несколько минут.")
        print("Если спросят про конфликт с nvidia-utils / lib32-nvidia-utils — отвечай y: они заменятся на nvidia-580xx.")
        r = subprocess.run([helper, "-Syu", "--needed", *pkgs, "nvidia-580xx-settings"]).returncode
    if r:
        return r
    if not verify_modules(installed_kernels(), "nvidia-dkms", repair=True, sudo=True):
        print("Incomplete NVIDIA 580xx modules. Check dkms status before rebooting.", file=sys.stderr)
        return 1
    # same as the open driver: load it from the initramfs and keep nouveau out of it
    conf = "/etc/mkinitcpio.conf.d/furros.conf"
    result = subprocess.run(["sudo", "sh", "-c",
                    "printf 'MODULES=(nvidia nvidia_modeset nvidia_uvm nvidia_drm)\\n' > /etc/mkinitcpio.conf.d/furros-nvidia.conf"
                    f" && {{ [ ! -f {conf} ] || sed -i 's/\\bkms //' {conf}; }} && {{ {NVIDIA_SLEEP_FIX}; }} && mkinitcpio -P"])
    if result.returncode:
        return result.returncode
    print("✓ Готово. Перезагрузи компьютер / Done, please reboot")
    return 0


if __name__ == "__main__":
    args = sys.argv[1:]
    if "--install" in args or args == ["--nvidia-legacy"]:
        if "systemd.volatile=overlay" in Path("/proc/cmdline").read_text().split():
            sys.exit("Временный снимок. Выбери обычный пункт FurrOS в меню загрузки перед установкой драйверов.")
    if args == ["--nvidia-legacy"]:
        sys.exit(legacy_nvidia(args))
    if "--install" in args and subprocess.run(["id", "-u"], capture_output=True, text=True).stdout.strip() != "0":
        sys.exit("Запусти через sudo: sudo furros-drivers --install")
    sys.exit(main(args))
