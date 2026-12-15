#!/usr/bin/env python3
"""Read-only graphics report. Run in a desktop terminal or TTY, without sudo."""
import os
from pathlib import Path
import re
import subprocess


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
                r"linux(?:-zen|-lts|-furros)?(?:-headers)?|kwin|plasma-workspace|"
                r"hyprland|aquamarine|sddm|kitty|waybar|dkms", pair[0]):
            yield token(pair[0]), token(pair[1])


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


def main():
    print("FurrOS", token(read("/usr/share/furros/build-version")), "kernel", token(os.uname().release))
    print("session", token(os.getenv("XDG_SESSION_TYPE", "")), token(os.getenv("XDG_CURRENT_DESKTOP", "")))
    pkgs = dict(packages(run("pacman", "-Q")))
    for name in sorted(pkgs):
        print(name, pkgs[name])
    for card in sorted(Path("/sys/class/drm").glob("card[0-9]*")):
        if "-" in card.name:
            if read(card / "status") == "connected":
                print(token(card.name), "connected", token(read(card / "enabled")))
        else:
            driver = card / "device/driver"
            print(token(card.name), token(read(card / "device/vendor")), token(read(card / "device/device")),
                  token(driver.resolve().name) if driver.is_symlink() else "?")
    loaded = read("/sys/module/nvidia/version")
    disk = run("modinfo", "-F", "version", "nvidia")
    print("nvidia loaded", token(loaded), "disk", token(disk))
    if loaded and disk and disk != loaded:
        print("WARNING: loaded NVIDIA module differs from module on disk")
    for option in ("modeset", "fbdev"):
        print("nvidia_drm." + option, token(read("/sys/module/nvidia_drm/parameters/" + option)))
    for flag in read("/proc/cmdline").split():
        if re.fullmatch(r"nomodeset|nvidia[-_]drm\.(modeset|fbdev)=[01YNyn]", flag):
            print("cmdline", flag)
    for name in ("KWIN_DRM_DEVICES", "AQ_DRM_DEVICES", "GBM_BACKEND", "LIBGL_ALWAYS_SOFTWARE",
                 "__GLX_VENDOR_LIBRARY_NAME", "WLR_DRM_DEVICES"):
        if name in os.environ:
            print("override present", name)
    if os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"):
        for item in outputs(run("kscreen-doctor", "-o")):
            print(item)
    for scope in ("--user", "--system"):
        raw = run("journalctl", scope, "-b", "--no-pager", "-o", "cat", "-n", "4000")
        print(scope, "journal", "available" if raw and raw != "-- No entries --" else "unavailable")
        for event, count in events(raw):
            print(event, count)


if __name__ == "__main__":
    main()
