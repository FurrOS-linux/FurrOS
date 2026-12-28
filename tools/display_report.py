#!/usr/bin/env python3
"""Read-only graphics report. Run in a desktop terminal or TTY, without sudo."""
import argparse
import os
from pathlib import Path
import re
import stat
import subprocess
import time


def run(*args):
    try:
        p = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, timeout=8,
                           env={**os.environ, "LC_ALL": "C"}, text=True, errors="replace")
        return p.stdout.strip() if p.returncode == 0 else ""
    except (OSError, subprocess.TimeoutExpired):
        return ""


def read(path):
    try:
        return Path(path).read_text(errors="replace").strip()
    except OSError:
        return ""


def token(value):
    return value if re.fullmatch(r"[a-zA-Z0-9._:+@~-]{1,96}", value) else "?"


def packages(raw):
    for line in raw.splitlines():
        pair = line.split()
        if len(pair) == 2 and re.fullmatch(
                r"(?:lib32-)?(?:nvidia(?:-.*)?|egl-wayland|mesa|vulkan-nouveau)|"
                r"linux(?:-zen|-lts|-cachyos|-furros)?(?:-headers)?|kwin|plasma-workspace|"
                r"hyprland|aquamarine|sddm|xorg-server(?:-common)?|xf86-input-libinput|xfce4-session|xfwm4|kitty|waybar|dkms", pair[0]):
            yield token(pair[0]), token(pair[1])


def recovery_hint(pkgs, flags):
    if "systemd.volatile=overlay" in flags:
        return ("Temporary snapshot. Save files elsewhere and boot the regular FurrOS entry "
                "before changing packages.")
    if (pkgs.get("nvidia-580xx-utils") == "580.196.11-1"
            and pkgs.get("xorg-server") == pkgs.get("xorg-server-common") == "26.1.0-4"
            and pkgs.get("xf86-input-libinput") == "1.5.0-3"):
        return "X11 driver mismatch. Check recovery options with furros-drivers --repair-x11 --check."
    return ""


def events(raw):
    # Report counts only. Journal lines can contain usernames, paths and hardware identifiers.
    for pattern in (r"NVRM: Xid", "API mismatch", "failed to modeset", "flip event timeout",
                    "pageflip timed out", "atomic commit failed", "GPU has fallen off the bus",
                    "failed to create a drm framebuffer", "llvmpipe", "kwin_wayland.*segfault",
                    "Hyprland.*(?:crash|segfault)", "failed to initialize EGL"):
        n = len(re.findall(pattern, raw, re.I))
        if n:
            yield pattern, n


def outputs(raw):
    # Keep logical mode, refresh rate and feature states. Never emit EDID or monitor names.
    for line in re.sub(r"\x1b\[[0-9;]*m", "", raw).splitlines():
        if line.strip().startswith("Output:"):
            yield "output"
        for mode in re.findall(r"(\d{3,5}x\d{3,5}@[\d.]+)[!]*\*", line):
            yield "mode " + mode
        for key, value in re.findall(r"\b(Vrr|HDR|Scale|enabled|disabled):?\s+([\w.]+)", line, re.I):
            if key.lower() in ("vrr", "hdr", "scale"):
                yield key + " " + token(value)


# Print fixed labels only. Never copy log messages, usernames, PCI paths or EDID.
BOOT_EVENTS = {
    "nvidia-signature-warning": r"nvidia: module verification failed:.*tainting",
    "nvidia-drm-ready": r"Initialized nvidia-drm\b",
    "nvidia-framebuffer": r"nvidia-drmdrmfb.*frame buffer device",
    "kernel-rejected-key": r"Key was rejected by service|Loading of unsigned module is rejected",
    "no-screens": r"no screens found|no devices detected",
    "xorg-failed": r"Failed to read display number|Could not start Display server|Display server failed",
    "greeter-started": r"Greeter session started successfully|Greeter started successfully",
    "greeter-failed": r"Greeter failed|Could not start greeter|greeter.*segfault",
    "theme-failed": r"Failed to load theme|QQmlApplicationEngine failed to load component",
    "session-started": r"Session started successfully",
    "session-failed": r"Failed to start session|Session failed to start|Auth: sddm-helper exited with [1-9]",
    "hdmi-link-error": r"HDMI.*(?:link training failed|link failure|EDID.*invalid)",
}


XORG_ERRORS = {
    "no-screens": r"no screens found|no devices detected|no usable configuration",
    "nvidia-init": r"failed to (?:initialize|load) the NVIDIA kernel module|failed to initialize the NVIDIA GPU",
    "nvidia-version": r"API mismatch|driver/library version mismatch",
    "nvidia-module": r'failed to load module "nvidia"|unable to load (?:the )?nvidia driver',
    "gpu-unavailable": r"no GPUs found|failed to open DRM device|cannot open /dev/dri|open /dev/dri/.*failed",
    "server-permission": r"cannot open virtual console|xf86OpenConsole:|permission denied",
    "configuration": r"parse error on line|problem parsing the config file|error parsing the config file",
    "nvidia-xorg-abi": (
        r'NVIDIA:\s*(?:Use the -ignoreABI option|This server has a video driver ABI version)'
        r'|failed to load module "nvidia"\s*\(module requirement mismatch'
    ),
    "screen-init": r"AddScreen/ScreenInit failed",
    "driver-abi": r"module ABI major version|module requirement mismatch|undefined symbol",
    "server-crash": r"segmentation fault|caught signal",
}


def xorg_errors(raw):
    # The standard Xorg header itself contains "(EE) error". Ignore the legend.
    lines = "\n".join(line for line in raw.splitlines() if "(EE)" in line and "(WW) warning" not in line)
    return {key: count for key, pattern in XORG_ERRORS.items()
            if (count := len(re.findall(pattern, lines, re.I)))}


def xorg_logs(directories, since):
    # Xorg can put the cause in a file while SDDM only reports a broken pipe.
    # Limit reads to current, regular log files and emit counts, never paths or lines.
    total = 0
    for label, directory in directories:
        for index in range(8):
            path = directory / f"Xorg.{index}.log"
            try:
                fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
                try:
                    info = os.fstat(fd)
                    if not stat.S_ISREG(info.st_mode) or info.st_mtime < since:
                        continue
                    os.lseek(fd, max(info.st_size - 512 * 1024, 0), os.SEEK_SET)
                    raw = os.read(fd, 512 * 1024).decode("utf-8", "replace")
                finally:
                    os.close(fd)
            except OSError:
                continue
            total += 1
            problems = xorg_errors(raw)
            if "nvidia-xorg-abi" in problems:
                print("NVIDIA Xorg module rejected the server ABI. Check xorg-server and NVIDIA driver versions.")
            for event, count in problems.items():
                print("xorg", label, index, event, count)
    print("xorg readable logs since boot", total)


def journal(previous):
    boot = "-1" if previous else "0"
    print("journal boot", "previous" if previous else "current", boot)
    for label, args in (
        ("kernel", ("--system", "-k")),
        ("display-manager", ("--system", "-u", "sddm.service", "-u", "gdm.service",
                             "-u", "cosmic-greeter.service", "-u", "display-manager.service")),
        ("user", ("--user",)),
        ("system", ("--system",)),
    ):
        raw = run("journalctl", *args, "-b", boot, "--no-pager", "-q", "-o", "cat", "-n", "4000")
        if not raw or raw == "-- No entries --":
            print(label, "no readable entries")
            continue
        print(label, "journal available")
        for event, count in events(raw):
            print(event, count)
        if label != "system":  # do not count the same kernel and manager lines twice
            for event, pattern in BOOT_EVENTS.items():
                count = len(re.findall(pattern, raw, re.I))
                if count:
                    print(event, count)


def manager():
    print("default target", token(run("systemctl", "get-default")))
    fields = ("Id", "LoadState", "ActiveState", "SubState", "Result", "NRestarts")
    info = run("systemctl", "show", "display-manager.service", "--property=" + ",".join(fields))
    values = dict(line.split("=", 1) for line in info.splitlines() if "=" in line)
    for field in fields:
        print("display-manager", field, token(values.get(field, "")))


def connections(drm):
    for card in sorted(drm.glob("card[0-9]*")):
        if "-" in card.name:
            state = read(card / "status")
            if state == "connected" or "-HDMI-" in card.name:
                print(token(card.name), token(state), token(read(card / "enabled")))
        else:
            driver = card / "device/driver"
            print(token(card.name), token(read(card / "device/vendor")), token(read(card / "device/device")),
                  token(driver.resolve().name) if driver.is_symlink() else "?")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--previous", action="store_true", help="Only journal counts for the previous boot")
    args = parser.parse_args(argv)
    if args.previous:
        journal(True)
        return
    print("FurrOS", token(read("/usr/share/furros/build-version")), "kernel", token(os.uname().release))
    print("session", token(os.getenv("XDG_SESSION_TYPE", "")), token(os.getenv("XDG_CURRENT_DESKTOP", "")))
    pkgs = dict(packages(run("pacman", "-Q")))
    for name in sorted(pkgs):
        print(name, pkgs[name])
    manager()
    connections(Path("/sys/class/drm"))
    loaded = read("/sys/module/nvidia/version")
    disk = run("modinfo", "-F", "version", "nvidia")
    print("nvidia loaded", token(loaded), "disk", token(disk))
    if loaded and disk and disk != loaded:
        print("WARNING: loaded NVIDIA module differs from module on disk")
    for option in ("modeset", "fbdev"):
        print("nvidia_drm." + option, token(read("/sys/module/nvidia_drm/parameters/" + option)))
    flags = read("/proc/cmdline").split()
    if hint := recovery_hint(pkgs, flags):
        print(hint)
    for flag in flags:
        if re.fullmatch(r"nomodeset|furros\.live=safe|systemd\.unit=multi-user\.target|"
                        r"nvidia[-_]drm\.(modeset|fbdev)=[01YNyn]", flag):
            print("cmdline", flag)
    for name in ("KWIN_DRM_DEVICES", "AQ_DRM_DEVICES", "GBM_BACKEND", "LIBGL_ALWAYS_SOFTWARE",
                 "__GLX_VENDOR_LIBRARY_NAME", "WLR_DRM_DEVICES"):
        if name in os.environ:
            print("override present", name)
    if os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"):
        for item in outputs(run("kscreen-doctor", "-o")):
            print(item)
    xorg_logs([("system", Path("/var/log")), ("user", Path.home() / ".local/share/xorg")],
              time.time() - time.clock_gettime(time.CLOCK_BOOTTIME))
    journal(False)


if __name__ == "__main__":
    main()
