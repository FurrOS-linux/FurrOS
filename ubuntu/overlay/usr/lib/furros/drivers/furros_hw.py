#!/usr/bin/env python3
"""FurrOS hardware detection (Ubuntu LTS edition): which graphics, Wi-Fi and VM drivers a machine needs.

Used by the installer (to pick packages) and installed as `furros-drivers` (to check or install
drivers later, e.g. after changing the graphics card).
"""
import os
import re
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


BROADCOM_WL = {"4311", "4312", "4727", "4328", "432b", "4353", "4357", "4358", "4359", "4331", "43b1", "43a0",
               "4365"}


def broadcom_wl_wifi(lspci_text=None):
    """Names of network controllers (PCI class 0280) that need bcmwl-kernel-source."""
    text = _lspci() if lspci_text is None else lspci_text
    res = []
    for line in text.splitlines():
        m = re.search(r"\[0280\]:\s*(.*?)\s*\[(14e4):([0-9a-f]{4})\]", line)
        if m and m.group(3) in BROADCOM_WL:
            res.append(re.sub(r"\s*\(rev [0-9a-f]+\)$", "", m.group(1)).strip())
    return res


FINGERPRINT_VENDORS = {"06cb", "27c6", "138a", "147e", "10a5", "1c7a", "08ff", "2808"}


def fingerprint_reader(root="/sys/bus/usb/devices"):
    """Is there a USB fingerprint reader? Then fprintd goes in."""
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


def _apt_has(pkg):
    try:
        query = subprocess.run(["apt-cache", "policy", pkg], env={**os.environ, "LC_ALL": "C"},
                               capture_output=True, text=True, check=False)
        if query.returncode:
            return False
        out = query.stdout
        m = re.search(r"Candidate:\s*(\S+)", out)
        return bool(m and m.group(1) != "(none)")
    except FileNotFoundError:
        return False


def _pick_nvidia_pkg(fam):
    candidates = (
        ["nvidia-driver-580-open", "nvidia-driver-570-open", "nvidia-driver-580", "nvidia-driver-570"]
        if fam == "open"
        else ["nvidia-driver-580", "nvidia-driver-550", "nvidia-driver-535"]
    )
    for c in candidates:
        if _apt_has(c):
            return c
    return None


def plan(cards=None, multilib=False, laptop=None, vm=None):
    """What to install for these cards on Ubuntu LTS."""
    cards = gpus() if cards is None else cards
    laptop = is_laptop() if laptop is None else laptop
    vm = virt() if vm is None else vm
    pk = ["libgl1-mesa-dri", "mesa-vulkan-drivers", "mesa-utils", "vulkan-tools"]
    res = {"packages": pk, "nvidia": None, "early_kms": [], "drop_kms": False, "notes": []}
    vendors = {c["vendor"] for c in cards}

    # Handle multi-GPU NVIDIA safely: pick highest-capability non-conflicting driver once
    nv_cards = [c for c in cards if c["vendor"] == NVIDIA]
    if nv_cards:
        fams = [nvidia_family(c["device"]) for c in nv_cards]
        chosen_fam = "nouveau" if "nouveau" in fams else ("legacy" if "legacy" in fams else "open")
        res["nvidia"] = chosen_fam
        names = ", ".join(c["name"] for c in nv_cards)
        if chosen_fam in ("open", "legacy"):
            drv = _pick_nvidia_pkg(chosen_fam)
            if drv:
                pk += [drv, "nvidia-settings"]
                res["early_kms"] = ["nvidia", "nvidia_modeset", "nvidia_uvm", "nvidia_drm"]
                res["notes"].append(("ok", "{0}: {1}", [names, drv]))
            else:
                res["notes"].append(("warn", "{0}: нет доступного пакета NVIDIA. Проверь ubuntu-drivers devices.", [names]))
                res["missing_driver"] = True
        else:
            pk.append("xserver-xorg-video-nouveau")
            res["notes"].append(("warn", "{0}: старая карта NVIDIA (Kepler/Fermi) — используется свободный драйвер nouveau", [names]))

    for c in cards:
        if c["vendor"] == NVIDIA:
            continue
        elif c["vendor"] == AMD:
            pk += ["mesa-va-drivers"]
            res["notes"].append(("ok", "{0}: драйвер AMD зависит от поколения карты.", [c["name"]]))
        elif c["vendor"] == INTEL:
            pk += ["intel-media-va-driver"]
            if _apt_has("i965-va-driver"):
                pk.append("i965-va-driver")
            res["notes"].append(("ok", "{0}: драйвер Intel", [c["name"]]))
        else:
            res["notes"].append(("ok", "{0}: стандартный драйвер", [c["name"]]))

    if res["early_kms"] and laptop and vendors & {AMD, INTEL}:
        pk.append("nvidia-prime")
        res["notes"].append(("ok", "Две видеокарты: игры можно запускать на NVIDIA через prime-select / offload", []))

    if fingerprint_reader():
        pk.append("fprintd")
        res["notes"].append(("ok", "Сканер отпечатков пальцев: вход по пальцу (fprintd)", []))

    for name in broadcom_wl_wifi():
        pk.append("bcmwl-kernel-source")
        res["notes"].append(("ok", "{0}: драйвер Wi-Fi Broadcom (bcmwl-kernel-source)", [name]))

    if vm == "oracle":
        pk += ["virtualbox-guest-utils", "virtualbox-guest-x11"]
    elif vm in ("kvm", "qemu"):
        pk += ["qemu-guest-agent", "spice-vdagent"]
    elif vm == "vmware":
        pk += ["open-vm-tools", "open-vm-tools-desktop"]
    elif vm == "microsoft":
        if _apt_has("linux-cloud-tools-generic"):
            pk.append("linux-cloud-tools-generic")
    if not cards:
        res["notes"].append(("warn", "Видеокарту определить не удалось, поставлю универсальный драйвер", []))

    seen, out = set(), []
    for p in pk:
        if p not in seen:
            seen.add(p)
            out.append(p)
    res["packages"] = out
    return res


KERNELS = ("linux-generic", "linux-lowlatency")


def for_kernels(res, kernels, dkms=False):
    """Ensure matching linux-headers-* packages are included when DKMS modules are needed."""
    kernels = [k for k in kernels if k in KERNELS] or ["linux-generic"]
    needs_headers = dkms or res.get("nvidia") in ("open", "legacy") or "bcmwl-kernel-source" in res["packages"]
    if needs_headers:
        for k in kernels:
            hdr = k.replace("linux-", "linux-headers-", 1)
            if hdr not in res["packages"]:
                res["packages"].insert(0, hdr)
    return res


def _installed(p):
    r = subprocess.run(["dpkg-query", "-W", "-f=${Status}", p], capture_output=True, text=True, check=False)
    return r.returncode == 0 and "install ok installed" in r.stdout


def installed_kernels():
    found = [k for k in KERNELS if _installed(k)]
    return found or ["linux-generic"]


def multilib_enabled():
    r = subprocess.run(["dpkg", "--print-foreign-architectures"], capture_output=True, text=True, check=False)
    return "i386" in r.stdout.split()


NVIDIA_SLEEP_FIX = (
    "printf 'options nvidia NVreg_PreserveVideoMemoryAllocations=1\\n' > /etc/modprobe.d/80-furros-nvidia-sleep.conf; "
    "systemctl enable nvidia-suspend.service nvidia-hibernate.service nvidia-resume.service 2>/dev/null; true"
)


def rebuild_initramfs(prefix):
    result = subprocess.run([*prefix, "update-initramfs", "-u", "-k", "all"], check=False)
    if result.returncode:
        print("Ошибка сборки initramfs. Исправь её до перезагрузки. / Fix initramfs before rebooting.",
              file=sys.stderr)
        return result.returncode
    print("✓ Готово. Перезагрузи компьютер / Done, please reboot")
    return 0


def main(argv):
    env = {**os.environ, "DEBIAN_FRONTEND": "noninteractive"}
    if "--install" in argv:
        update = subprocess.run(["apt-get", "update", "--error-on=any"], env=env, check=False)
        if update.returncode:
            return update.returncode
    p = for_kernels(plan(multilib=multilib_enabled()), installed_kernels())
    print("🐾 FurrOS (Ubuntu LTS): видеокарты / graphics cards\n")
    for level, text, args in p["notes"]:
        print(("  ✓ " if level == "ok" else "  ! ") + text.format(*args))
    missing = [x for x in p["packages"] if not _installed(x)]
    print("\nНужные пакеты / packages:", " ".join(p["packages"]))
    if p.get("missing_driver"):
        return 1
    if not missing:
        print("✓ Всё уже установлено / everything is installed")
    else:
        print("Не хватает / missing:", " ".join(missing))
    if "--install" not in argv:
        if missing:
            print("\nПоставить: sudo furros-drivers --install")
        return 0
    if missing:
        r = subprocess.run(["apt-get", "install", "-y", *missing], env=env)
        if r.returncode:
            return r.returncode
    for name, text in (p.get("modprobe") or {}).items():
        f = Path("/etc/modprobe.d") / name
        if not f.exists() or f.read_text() != text:
            f.write_text(text)
    if p["early_kms"]:
        subprocess.run(["sh", "-c", NVIDIA_SLEEP_FIX], check=False)
    return rebuild_initramfs([])


def legacy_nvidia(_argv):
    """Install legacy NVIDIA driver ONLY if the GPU is Maxwell/Pascal/Volta (never on Kepler < 0x1340)."""
    nv = [c for c in gpus() if c["vendor"] == NVIDIA]
    if not nv:
        print("Карта NVIDIA не обнаружена / No NVIDIA card detected.")
        return 1
    if any(nvidia_family(c["device"]) == "nouveau" for c in nv):
        print("! Эта видеокарта NVIDIA слишком старая (Kepler/Fermi) для драйверов 535+/580+.")
        print("  Оставляю свободный драйвер nouveau, чтобы экран не погас после перезагрузки.")
        return 1
    if not any(nvidia_family(c["device"]) == "legacy" for c in nv):
        print("Для этой карты проверь рекомендации ubuntu-drivers devices.", file=sys.stderr)
        return 1
    prefix = ["sudo"] if os.geteuid() != 0 else []
    update = subprocess.run([*prefix, "apt-get", "update", "--error-on=any"], check=False)
    if update.returncode:
        return update.returncode
    drv = _pick_nvidia_pkg("legacy")
    if not drv:
        print("Нет подходящего пакета NVIDIA. Проверь ubuntu-drivers devices.", file=sys.stderr)
        return 1
    hdrs = [k.replace("linux-", "linux-headers-", 1) for k in installed_kernels()]
    cmd = [*prefix, "apt-get", "install", "-y", *hdrs, drv, "nvidia-settings"]
    r = subprocess.run(cmd).returncode
    if r:
        return r
    subprocess.run([*prefix, "sh", "-c", NVIDIA_SLEEP_FIX], check=False)
    return rebuild_initramfs(prefix)


if __name__ == "__main__":
    args = sys.argv[1:]
    if "--nvidia-legacy" in args:
        sys.exit(legacy_nvidia(args))
    if "--install" in args and os.geteuid() != 0:
        sys.exit("Запусти через sudo: sudo furros-drivers --install")
    sys.exit(main(args))
