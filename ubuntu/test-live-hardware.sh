#!/usr/bin/env bash
# Run as the graphical Live user. Works on Ubuntu and Arch.
set -u

run() {
    printf '\n$'
    printf ' %q' "$@"
    printf '\n'
    if ! command -v "$1" >/dev/null; then
        printf 'Отсутствует команда %s\n' "$1"
        return
    fi
    timeout 15 "$@"
    local status=$?
    if (( status != 0 )); then
        printf 'Код выхода %s\n' "$status"
    fi
}

if [[ -f /usr/share/furros/ubuntu-live ]]; then
    printf 'Ubuntu Live\n'
elif [[ -d /run/archiso ]]; then
    printf 'Arch Live\n'
else
    printf 'Запустите из сеанса FurrOS Live\n' >&2
    exit 2
fi

printf 'Сеанс %s (%s)\n' "${XDG_CURRENT_DESKTOP:-unknown}" "${XDG_SESSION_TYPE:-unknown}"
run uname -r
run lspci -nnk
run glxinfo -B
run vulkaninfo --summary
run xrandr --current
run nmcli radio
run nmcli -f DEVICE,TYPE,STATE device status
run rfkill list
run bluetoothctl list
run wpctl status
run cat /sys/power/mem_sleep
run systemctl --failed --no-pager
run systemctl --user --failed --no-pager
