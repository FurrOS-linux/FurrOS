#!/usr/bin/env python3
"""Refresh only a running legacy tray. Never enable a hidden tray or run Qt as root."""
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import time

TRAY = "/usr/lib/furros/academy/furros_lapa.py"
CENTER = "/usr/local/bin/furros-control-center"
REFRESH = "/usr/lib/furros/academy/refresh_tray.py"


def existing():
    for path in Path("/proc").glob("[0-9]*"):
        fd = None
        try:
            if path.stat().st_uid != os.getuid():
                continue
            fd = os.pidfd_open(int(path.name))
            args = (path / "cmdline").read_bytes().split(b"\0")
            if args[0] in (b"python3", b"/usr/bin/python3") and args[1:] == [TRAY.encode(), b""]:
                yield fd
        except (OSError, ValueError):
            continue
        finally:
            if fd is not None:
                os.close(fd)


def main():
    if Path("/run/archiso").exists() or Path("/usr/share/furros/ubuntu-live").exists():
        return
    if not os.access(CENTER, os.X_OK) or not Path(TRAY).is_file():
        return
    if os.getuid() == 0:
        if not Path("/run/systemd/system").is_dir():
            return
        for bus in Path("/run/user").glob("[0-9]*/bus"):
            uid = bus.parent.name
            if uid.isdecimal() and int(uid) >= 1000 and bus.is_socket():
                subprocess.run(["/usr/bin/systemd-run","--quiet","--collect","--no-block","--user",
                                f"--machine={uid}@.host","--unit=furros-refresh-tray",
                                "/usr/bin/python3","-I","-B",REFRESH], check=False)
        return
    if not os.environ.get("WAYLAND_DISPLAY") and not os.environ.get("DISPLAY"):
        return
    # The original process stays alive until its replacement has entered Qt.
    import fcntl
    lock = open(Path(os.environ["XDG_RUNTIME_DIR"]) / "furros-tray-refresh.lock", "a")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        return
    if not any(True for _ in existing()):
        return
    result = subprocess.run(["/usr/bin/systemd-run","--user","--quiet","--collect",
                             "--unit=furros-lapa-center","/usr/bin/python3",TRAY,"--center-tray"])
    if result.returncode:
        return
    for _ in range(40):
        time.sleep(.15)
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as probe:
                probe.settimeout(.3)
                probe.bind(b"")
                probe.sendto(b"ping", str(Path(os.environ["XDG_RUNTIME_DIR"], "furros-lapa-ready")))
                if probe.recv(8) != b"ready":
                    continue
        except OSError:
            continue
        for fd in existing():
            try:
                signal.pidfd_send_signal(fd,signal.SIGTERM)
            except ProcessLookupError:
                pass
        return


if __name__ == "__main__":
    main()
