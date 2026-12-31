#!/usr/bin/env python3
"""Track visibility separately from the player's frozen cgroup."""
import os
from pathlib import Path
import re
import subprocess
import time

CONTROLLER = "/usr/local/bin/furros-wallpaper"


def read(*cmd):
    try:
        job = subprocess.run(cmd, capture_output=True, text=True, timeout=2, env=dict(os.environ, LC_ALL="C"))
        return job.stdout if job.returncode == 0 else None
    except (OSError, UnicodeError, subprocess.TimeoutExpired):
        return None


def session_hidden(text):
    if text is None:
        return None
    fields = dict(line.split("=", 1) for line in text.splitlines() if "=" in line)
    return fields.get("Active") == "no" or fields.get("LockedHint") == "yes"


def session_visibility(sid):
    hidden = None
    if sid:
        info = read("loginctl", "show-session", sid, "-p", "Active", "-p", "LockedHint")
        hidden = session_hidden(info)
    if hidden:
        return True
    # Xfce can engage its screensaver without updating logind's LockedHint.
    if "xfce" in os.environ.get("XDG_CURRENT_DESKTOP", "").lower().split(":"):
        status = read("xfce4-screensaver-command", "-q")
        if status:
            first = status.splitlines()[0].strip().rstrip(".")
            if first == "The screensaver is active":
                return True
            if first == "The screensaver is inactive":
                return False
    return hidden


def x_hidden(states):
    return bool(states and ("_NET_WM_STATE_FULLSCREEN" in states or
                all("_NET_WM_STATE_MAXIMIZED_" + dim in states for dim in ("HORZ", "VERT"))))


def x_cover():
    root = read("xprop", "-root", "_NET_ACTIVE_WINDOW")
    if root is None:
        return None
    match = re.search(r"\b0x[0-9a-fA-F]+\b", root)
    if not match or int(match.group(), 16) == 0:
        return False
    return x_hidden(read("xprop", "-id", match.group(), "_NET_WM_STATE"))


def x_monitors(text):
    if text is None or not text.startswith("Monitors:"):
        return None
    return tuple(sorted(line.strip() for line in text.splitlines()[1:] if line.strip()))


def outputs(root=Path("/sys/class/drm")):
    """Distinguish unavailable connector information from all displays being off."""
    ports = []
    observed = False
    for status in sorted(root.glob("card*-*/status")):
        try:
            connected = status.read_text().strip()
            if connected not in ("connected", "disconnected"):
                continue
            observed = True
            if connected == "connected":
                power = status.with_name("dpms")
                if not power.is_file() or power.read_text().strip().lower() not in ("off", "standby", "suspend"):
                    ports.append(status.parent.name)
        except OSError:
            return None
    return tuple(ports) if observed else None


def visibility(wayland, sid):
    state = {}
    state["session"] = session_visibility(sid)
    if wayland:
        # mpvpaper tracks frame callbacks and compositor toplevel events.
        monitors = outputs()
        state["display"] = None if monitors is None else not monitors
    else:
        monitors = x_monitors(read("xrandr", "--listactivemonitors"))
        power = read("xset", "-q")
        state["display"] = None if monitors is None else (
            not monitors or bool(power and re.search(r"Monitor is (Off|Standby|Suspend)", power)))
        state["covered"] = x_cover()
    return state, monitors


def reconcile(previous, desired, request):
    pause_failed = False
    for hidden in (True, False):
        if not hidden and pause_failed:
            break
        # Apply every new hold before releasing any old one.
        for reason, value in desired.items():
            if value is hidden and previous.get(reason) != hidden:
                if request("--pause" if hidden else "--resume", reason):
                    previous[reason] = hidden
                elif hidden:
                    pause_failed = True


def control(*args):
    try:
        return subprocess.run([CONTROLLER, *args], timeout=20).returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def main():
    sid = os.environ.get("XDG_SESSION_ID")
    wayland = bool(os.environ.get("WAYLAND_DISPLAY"))
    previous, attached = {}, None
    while True:
        state, monitors = visibility(wayland, sid)
        reconcile(previous, state, control)
        if monitors:
            # xwinwrap needs a new geometry. Wayland handles new outputs itself.
            if not wayland and attached is not None and attached != monitors:
                # Stopping the old service also stops this observer. Place the
                # reconfiguration in its own, short-lived unit first.
                names = ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_CURRENT_DESKTOP",
                         "XDG_SESSION_TYPE", "XDG_SESSION_ID", "XDG_CONFIG_HOME", "LIBGL_ALWAYS_SOFTWARE")
                read("systemd-run", "--user", "--quiet", "--collect",
                     *(f"--setenv={name}={os.environ.get(name, '')}" for name in names),
                     "--", CONTROLLER, "--reflow")
            attached = monitors
        time.sleep(3)


if __name__ == "__main__":
    main()
