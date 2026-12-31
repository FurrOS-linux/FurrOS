#!/usr/bin/env bash
# Run as an ordinary user in a disposable Ubuntu system with the built DEBs,
# xvfb, xauth, xdotool and dbus-daemon. No active desktop is required.
set -euo pipefail
if (( EUID == 0 )); then echo 'Use a non-root account.' >&2; exit 2; fi

if [[ $# == 0 ]]; then
    tmp=$(mktemp -d)
    trap 'rm -rf -- "$tmp"' EXIT
    unset WAYLAND_DISPLAY DISPLAY DBUS_SESSION_BUS_ADDRESS XAUTHORITY
    export HOME="$tmp" XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config"
    export XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state"
    export XDG_SESSION_TYPE=x11 QT_QPA_PLATFORM=xcb LIBGL_ALWAYS_SOFTWARE=1
    export QTWEBENGINE_CHROMIUM_FLAGS="--disable-gpu --disable-gpu-compositing"
    mkdir -m 700 "$XDG_RUNTIME_DIR"
    timeout -k 3s 90s dbus-run-session -- xvfb-run -a -e /dev/stderr \
        -s '-screen 0 640x480x24 -noreset -nolisten tcp' bash "$0" --display
    exit 0
fi
[[ $# == 1 && $1 == --display && -n ${DISPLAY:-} ]]
furros-de --list > "$XDG_RUNTIME_DIR/desktops"
grep -Eq '^xfce[[:space:]]+' "$XDG_RUNTIME_DIR/desktops"

pid=
stop_app() {
    if [[ -n $pid ]]; then
        kill -- "-$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=
    fi
}
trap stop_app EXIT
check_app() {
    local owner=$1 id title client log="$XDG_RUNTIME_DIR/launch.log"
    shift
    setsid "$@" >"$log" 2>&1 &
    pid=$!
    for _ in {1..100}; do
        kill -0 "$pid" 2>/dev/null || break
        # The default Academy reader runs in a child of the launcher.
        for id in $(xdotool search --onlyvisible --name . 2>/dev/null || true); do
            client=$(xdotool getwindowpid "$id" 2>/dev/null) || continue
            [[ $client =~ ^[0-9]+$ && -r /proc/$client/stat ]] || continue
            [[ $(awk '{print $5}' "/proc/$client/stat") == "$pid" ]] || continue
            [[ $(readlink "/proc/$client/exe") == "$(readlink -f "$(command -v "$owner")")" ]] || continue
            title=$(xdotool getwindowname "$id") || continue
            [[ -n $title ]] || continue
            sleep .5
            kill -0 "$client"
            local ready
            ready=$(xdotool getwindowname "$id")
            if [[ $owner == */academy/furros-web-reader && $title != "$ready" ]]; then
                echo "School title changed during startup ($title -> $ready)" >&2
                exit 1
            fi
            printf '%s  %s\n' "$owner" "$ready"
            xdotool getwindowgeometry --shell "$id" | awk -F= '
                /^X=/{x=$2} /^Y=/{y=$2} /^WIDTH=/{w=$2} /^HEIGHT=/{h=$2}
                END {
                    printf "%dx%d at %d,%d\n",w,h,x,y
                    if (x<0 || y<0 || w<1 || h<1 || x+w>640 || y+h>480) exit 1
                }'
            stop_app
            return
        done
        sleep .12
    done
    cat "$log" >&2
    echo "$owner did not open a window" >&2
    exit 1
}
check_app furros-control-center furros-control-center
check_app furros-report-gui furros-report-gui
check_app /usr/lib/furros/academy/furros-welcome furros-welcome
reader=furros-web-reader
# Some Ubuntu installations restrict unprivileged user namespaces. In that case
# the desktop launcher deliberately selects the native reader.
if [[ -f /usr/share/furros/ubuntu-live || -d /run/archiso ]] ||
   grep -qsx 1 /proc/sys/kernel/apparmor_restrict_unprivileged_userns ||
   grep -qsx 0 /proc/sys/kernel/unprivileged_userns_clone /proc/sys/user/max_user_namespaces; then
    reader=furros-academy
fi
check_app "/usr/lib/furros/academy/$reader" furros-academy
check_app /usr/lib/furros/academy/furros-academy furros-academy --native
