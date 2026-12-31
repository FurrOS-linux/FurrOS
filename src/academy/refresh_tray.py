#!/usr/bin/env python3
"""Start Lapa at login, on request, or after a successful package update."""
import os
import sys
from pathlib import Path
import re
import signal
import socket
import subprocess
import time

TRAY = "/usr/lib/furros/academy/furros_lapa.py"
CENTER = "/usr/local/bin/furros-control-center"
REFRESH = "/usr/lib/furros/academy/refresh_tray.py"


SESSION_VARS = ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_CURRENT_DESKTOP",
                "XDG_SESSION_TYPE", "XDG_SESSION_ID", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "LANG")


def session_id():
    value = os.environ.get("XDG_SESSION_ID", "")
    return value if re.fullmatch(r"[a-zA-Z0-9_-]{1,24}", value) else ""


def session_dir(runtime):
    sid = session_id()
    return runtime / ("furros-session-" + sid) if sid else runtime


def environment(path):
    data = {}
    for value in (path / "environ").read_bytes().split(b"\0"):
        key, sep, text = value.partition(b"=")
        if sep and os.fsdecode(key) in SESSION_VARS:
            data[os.fsdecode(key)] = os.fsdecode(text)
    return data


def same_display(data):
    sid = session_id()
    if data.get("XDG_SESSION_ID") and sid:
        return data["XDG_SESSION_ID"] == sid
    key = "WAYLAND_DISPLAY" if os.environ.get("WAYLAND_DISPLAY") else "DISPLAY"
    return bool(data.get(key) and data[key] == os.environ.get(key))


def existing():
    for path in Path("/proc").glob("[0-9]*"):
        fd = None
        try:
            if path.stat().st_uid != os.getuid():
                continue
            fd = os.pidfd_open(int(path.name))
            args = (path / "cmdline").read_bytes().split(b"\0")
            if (args[0] in (b"python3", b"/usr/bin/python3") and
                    args[1:] in ([TRAY.encode(), b""], [TRAY.encode(), b"--center-tray", b""]) and
                    same_display(environment(path))):
                yield fd
        except (OSError, ValueError):
            continue
        finally:
            if fd is not None:
                os.close(fd)


def disabled():
    # A user override may disable, replace or limit the desktop entry to specific sessions.
    config = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
    return os.path.lexists(config / "autostart/furros-lapa.desktop")


def probe(runtime):
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as channel:
            channel.settimeout(.3)
            channel.bind(b"")
            channel.sendto(b"ping", str(runtime / "furros-lapa-ready"))
            return channel.recv(16)
    except (FileNotFoundError, ConnectionRefusedError):
        return b"absent"
    except OSError:
        return b"unknown"


def start(runtime, mode):
    hidden = runtime / "furros-lapa-hidden"
    legacy_hidden = runtime.parent / "furros-lapa-hidden" if runtime.name.startswith("furros-session-") else hidden
    if mode == "refresh" and (hidden.exists() or legacy_hidden.exists() or disabled()):
        return 0
    if mode in ("show", "login"):
        hidden.unlink(missing_ok=True)
        legacy_hidden.unlink(missing_ok=True)
    state = probe(runtime)
    if state == b"unknown":
        return 1
    # An existing tray can be the owner of the responding socket.
    if state == b"ready":
        return 0
    legacy = any(True for _ in existing())
    if legacy and state == b"waiting":
        return 1
    if state == b"absent":
        base = runtime.parent if runtime.name.startswith("furros-session-") else runtime
        if not (base / "systemd/private").is_socket():
            if mode == "refresh":
                return 1
            os.execv(CENTER, [CENTER, "--tray"])
        suffix = "-" + session_id() if session_id() else ""
        cmd = ["/usr/bin/systemd-run", "--user", "--quiet", "--collect",
               "--unit=furros-lapa-center" + suffix, "--service-type=exec",
               "--property=Restart=on-failure", "--property=RestartSec=3s",
               "--property=PartOf=graphical-session.target"]
        missing = []
        for key in SESSION_VARS:
            if os.environ.get(key):
                cmd.append("--setenv=" + key)
            else:
                missing.append(key)
        if missing:
            cmd.append("--property=UnsetEnvironment=" + " ".join(missing))
        cmd.extend(["--", CENTER, "--tray"])
        if subprocess.run(cmd, check=False).returncode:
            return 1
    if not legacy:
        return 0
    # Retire the legacy process only after its replacement has a tray.
    for _ in range(40):
        if probe(runtime) == b"ready":
            for fd in existing():
                try:
                    signal.pidfd_send_signal(fd, signal.SIGTERM)
                except ProcessLookupError:
                    pass
            return 0
        time.sleep(.15)
    return 1


def active_sessions():
    try:
        result = subprocess.run(["/usr/bin/loginctl", "list-sessions", "--no-legend", "--no-pager"],
                                capture_output=True, text=True, timeout=5, check=True)
        for row in result.stdout.splitlines():
            fields = row.split()
            if len(fields) < 2:
                continue
            sid, uid = fields[:2]
            if not (re.fullmatch(r"[a-zA-Z0-9_-]{1,24}", sid) and uid.isdecimal() and int(uid) >= 1000):
                continue
            state = subprocess.run(["/usr/bin/loginctl", "show-session", sid, "-p", "Type", "-p", "Class",
                                    "-p", "Active", "-p", "Remote", "-p", "User"],
                                   capture_output=True, text=True, timeout=4)
            props = set(state.stdout.splitlines())
            if (state.returncode == 0 and {"Active=yes", "Remote=no", "Class=user", "User=" + uid} <= props
                    and props & {"Type=x11", "Type=wayland"}):
                yield uid, sid
    except (OSError, subprocess.SubprocessError):
        return


def adopt_session(sid):
    # Inspect processes as their owner. The root hook never consumes a desktop environment.
    for path in Path("/proc").glob("[0-9]*"):
        try:
            if path.stat().st_uid != os.getuid():
                continue
            data = environment(path)
            if data.get("XDG_SESSION_ID") != sid or not (data.get("DISPLAY") or data.get("WAYLAND_DISPLAY")):
                continue
            for key in SESSION_VARS:
                os.environ.pop(key, None)
            os.environ.update(data)
            return True
        except OSError:
            continue
    return False


def main():
    mode = {(): "refresh", ("--show",): "show", ("--login",): "login"}.get(tuple(sys.argv[1:]))
    if (os.getuid() != 0 and len(sys.argv) == 3 and sys.argv[1] == "--refresh-session"
            and re.fullmatch(r"[a-zA-Z0-9_-]{1,24}", sys.argv[2])):
        if not adopt_session(sys.argv[2]):
            return 0
        mode = "refresh"
    if not mode:
        return 2
    if Path("/run/archiso").exists() or Path("/usr/share/furros/ubuntu-live").exists():
        return
    if not os.access(CENTER, os.X_OK) or not Path(TRAY).is_file():
        return
    if os.getuid() == 0:
        if mode != "refresh":
            return 1
        if not Path("/run/systemd/system").is_dir():
            return
        for uid, sid in active_sessions():
            if (Path("/run/user") / uid / "bus").is_socket():
                # Older updaters also invoke this helper after the pacman hook.
                # Give each short-lived request its own transient name. Session
                # locking below and the stable tray service coalesce both calls.
                subprocess.run(["/usr/bin/systemd-run", "--quiet", "--collect", "--no-block", "--user",
                                f"--machine={uid}@.host",
                                "/usr/bin/python3", "-I", "-B", REFRESH, "--refresh-session", sid],
                               check=False, timeout=8)
        return
    if not os.environ.get("WAYLAND_DISPLAY") and not os.environ.get("DISPLAY"):
        return
    import fcntl
    if not os.environ.get("XDG_RUNTIME_DIR"):
        return 1
    runtime = session_dir(Path(os.environ["XDG_RUNTIME_DIR"]))
    runtime.mkdir(mode=0o700, exist_ok=True)
    with (runtime / "furros-tray-refresh.lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return 0 if mode == "refresh" else 1
        return start(runtime, mode)


if __name__ == "__main__":
    sys.exit(main())
