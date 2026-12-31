#!/usr/bin/env bash
# X11 can expose a usable firmware framebuffer without assigning a mode.
# Only repair a blank layout. Never rearrange a working set of monitors.
furros_enable_output() {
    local state
    state=$(LC_ALL=C timeout 3 xrandr --query 2>/dev/null) || return 0
    if grep -q ' connected ' <<<"$state" &&
        ! grep -Eq ' [0-9]+x[0-9]+[+-][0-9]+[+-][0-9]+' <<<"$state"; then
        timeout 3 xrandr --auto || :
    fi
}

furros_safe_session() {
    [[ -n ${DISPLAY:-} && ${XDG_SESSION_TYPE:-x11} == x11 && -z ${WAYLAND_DISPLAY:-} ]] || return 0
    [[ ! -d /run/archiso && ! -f /usr/share/furros/ubuntu-live ]] || return 0
    [[ " $1 " == *" nomodeset "* ]] || return 0
    # Xfce and the VirtualBox display client can apply the layout twice.
    # Check only during login. Stop well before normal display power saving.
    local delay
    furros_enable_output
    for delay in 2 4 6 8; do
        sleep "$delay"
        furros_enable_output
    done
}
