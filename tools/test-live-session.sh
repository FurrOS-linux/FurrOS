#!/usr/bin/env bash
# Injected over QEMU fw_cfg, never installed on the user's system.
set -euo pipefail
export LC_ALL=C
case $1 in
    ubuntu)
        cmp /usr/share/furros/ubuntu-live /usr/share/furros/build-version
        test "$(findmnt -no FSTYPE /)" = overlay
        audit=$(dpkg --audit)
        test -z "$audit"
        ;;
    arch)
        test -d /run/archiso
        test ! -e /usr/share/furros/ubuntu-live
        ;;
    *) exit 2 ;;
esac
/usr/lib/furros/installer/furros-installer-backend --version | grep -F 'protocol=1'
test -x /usr/lib/furros/update-center/center
test -x /usr/lib/furros/update-center/furros-update-dialog
test -x /usr/local/bin/furros-control-center
pattern='^(/usr/(local/bin|lib/furros/installer)/)?furros-installer( |$)'
for ((i=0;i<90;i++)); do
    if systemctl is-active --quiet display-manager && id furry >/dev/null 2>&1 &&
       pgrep -u furry -x xfce4-session >/dev/null && pid=$(pgrep -u furry -of "$pattern"); then
        break
    fi
    sleep 2
done
test -n "${pid:-}"
# Check the binary Xfce actually started, including launches via a wrapper.
cmp "/proc/$pid/exe" /usr/lib/furros/installer/furros-installer
# Exercise the same language and desktop integration as a launch from Xfce.
# Don't forward the serial QA shell's locale or its root environment.
session=(runuser -u furry -- env -i HOME=/home/furry USER=furry LOGNAME=furry PATH=/usr/local/bin:/usr/bin:/bin)
while IFS= read -r -d '' item; do
    case "$item" in
        DISPLAY=*|XAUTHORITY=*|XDG_RUNTIME_DIR=*|DBUS_SESSION_BUS_ADDRESS=*) session+=("$item");;
        XDG_CURRENT_DESKTOP=*|XDG_SESSION_TYPE=*|XDG_DATA_DIRS=*|LANG=*|LANGUAGE=*|LC_MESSAGES=*|LC_ALL=*)
            session+=("$item");;
    esac
done < "/proc/$pid/environ"
# Use the X11 client list on both Xfce desktops. Confirm that the windows belong to
# the unprivileged user and fit on screen after the window manager settles.
cd /home/furry
# Query the settings in the actual Live session. Xfce applies the branding
# asynchronously on first login, so inspecting files alone misses fallbacks.
for _ in {1..20}; do
    theme=$("${session[@]}" xfconf-query -c xsettings -p /Net/ThemeName 2>/dev/null || :)
    icons=$("${session[@]}" xfconf-query -c xsettings -p /Net/IconThemeName 2>/dev/null || :)
    [[ $theme == adw-gtk3-dark && $icons == Papirus-Dark ]] && break
    sleep 1
done
printf 'XFCE_THEME %s %s\n' "$theme" "$icons"
[[ $theme == adw-gtk3-dark && $icons == Papirus-Dark ]]
test -s /usr/share/themes/adw-gtk3-dark/gtk-3.0/gtk.css
test -s /usr/share/icons/Papirus-Dark/index.theme
"${session[@]}" python3 -I - "$pid" <<'PY'
import os
import re
import subprocess
import sys
import time
import gi
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Gdk, GdkX11

display = Gdk.Display.get_default()
if not display or os.geteuid() == 0:
    raise SystemExit("Missing unprivileged X11 session")
root = Gdk.get_default_root_window()


def xprop(*args):
    return subprocess.run(["xprop", *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          text=True, timeout=4).stdout.strip()


def mapped(pid, name):
    settled = time.monotonic() + 4
    timeout = time.monotonic() + 45
    while time.monotonic() < timeout:
        os.kill(pid, 0)
        for wid in re.findall(r"0x[0-9a-fA-F]+", xprop("-root", "_NET_CLIENT_LIST")):
            if not xprop("-id", wid, "_NET_WM_PID").endswith(f"= {pid}"):
                continue
            if time.monotonic() < settled:
                continue
            window = GdkX11.X11Window.foreign_new_for_display(display, int(wid, 16))
            if not window or not window.is_viewable():
                continue
            sw, sh = root.get_width(), root.get_height()
            _, x, y = window.get_origin()
            width, height = window.get_width(), window.get_height()
            print(f"{name} {width}x{height}+{x}+{y} on {sw}x{sh}", flush=True)
            if width < 320 or height < 240 or x < 0 or y < 0 or x + width > sw or y + height > sh:
                raise SystemExit(f"{name} window does not fit on screen")
            return
        time.sleep(0.5)
    raise SystemExit(f"{name} has no visible window")


mapped(int(sys.argv[1]), "Installer")
print("Live session", os.getenv("XDG_CURRENT_DESKTOP"), os.getenv("XDG_SESSION_TYPE"), os.getenv("LANG"))
for label, command in (
    ("ControlCenter", ["/usr/local/bin/furros-control-center", "--section", "system"]),
    ("Academy", ["/usr/local/bin/furros-academy"]),
):
    with subprocess.Popen(command) as app:
        try:
            mapped(app.pid, label)
            if app.poll() is not None:
                raise SystemExit(f"{label} exited unexpectedly")
        finally:
            app.terminate()
            try:
                app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                app.kill()
PY
pgrep -u furry -x xfce4-session
test "$(pgrep -u furry -f "$pattern")" = "$pid"
echo FURROS_LIVE_UI_OK
