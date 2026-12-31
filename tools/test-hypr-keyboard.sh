#!/usr/bin/env bash
# Upgrade an old Hyprland profile in a temporary home. Never run the system hook.
set -euo pipefail
root=$(realpath "$(dirname "$0")/../profile/airootfs")
hook=$root/usr/local/bin/furros-hypr-lua
skel=/usr/share/furros/skel/hyprland/.config/hypr/hyprland.lua
if ((EUID == 0)); then echo 'Run as an ordinary user.' >&2; exit 2; fi
bwrap --die-with-parent --new-session --unshare-all --clearenv \
    --ro-bind /usr/bin /usr/bin --ro-bind /usr/lib /usr/lib \
    --symlink usr/bin bin --symlink usr/lib lib --symlink usr/lib lib64 \
    --tmpfs /tmp --tmpfs /etc --dev /dev --proc /proc --ro-bind "$root$skel" "$skel" \
    --ro-bind "$hook" /upgrade --setenv PATH /usr/bin --setenv HOME /tmp/test \
    --chdir /tmp bash -e -s <<'INSIDE'
(( EUID != 0 )) || exit 2
mkdir -p /etc/furros
for mode in custom default existing; do
    export HOME=/tmp/user-$mode
    mkdir -p "$HOME/.config/"{furros,hypr}
    cd "$HOME/.config"
    echo original >hypr/hyprland.conf
    if [[ $mode == custom ]]; then
        printf 'LAYOUTS=us,ru,pl\nVARIANTS=,phonetic,\nTOGGLE=grp:win_space_toggle\n' >/etc/furros/keyboard.conf
    else
        rm -f /etc/furros/keyboard.conf
    fi
    if [[ $mode == existing ]]; then echo custom >furros/keyboard-hypr.lua; fi
    bash /upgrade
    grep -Fxq original hypr/hyprland.conf
    case $mode in
        custom)
            grep -Fq 'kb_layout = "us,ru,pl", kb_variant = ",phonetic,", kb_options = "grp:win_space_toggle"' furros/keyboard-hypr.lua
            if grep -Fq 'hl.bind(mod .. " + Space"' hypr/hyprland.lua; then exit 3; fi ;;
        default)
            grep -Fq 'kb_layout = "us,ru", kb_variant = "", kb_options = "grp:alt_shift_toggle"' furros/keyboard-hypr.lua ;;
        existing) grep -Fxq custom furros/keyboard-hypr.lua ;;
    esac
    echo '-- custom settings' >>hypr/hyprland.lua
    sha256sum hypr/hyprland.{lua,conf} furros/keyboard-hypr.lua >before
    bash /upgrade
    sha256sum -c before
done
INSIDE
