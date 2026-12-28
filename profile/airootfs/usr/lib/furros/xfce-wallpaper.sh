#!/usr/bin/env bash
# Xfdesktop stores one image per connector and workspace, even for the same display.
# first replaces untouched defaults, extend fills gaps, and select follows a user action.
xfce_wallpaper() {
    local mode=$1 wall=$2 config=$3 saved line managed=false
    local backdrops monitors='' workspaces=4 screen=0 output property value prefix ws
    local wayland=false output_query_available=true wallpaper_changed=false
    local image style status=0 deadline=$((SECONDS + 3))
    local stock_wall=/usr/share/backgrounds/xfce/xfce-x.svg
    local -A settings=() targets=() configured=()
    [[ $mode == first || $mode == extend || $mode == select ]] || return 1
    if [[ $mode == extend && -e $config ]]; then
        [[ -f $config && ! -L $config && -r $config ]] || return 0
        # The file stores literal paths. Never evaluate wallpaper names as shell input.
        saved=''
        while IFS= read -r line; do
            if [[ $line == WALLPAPER=* ]]; then
                saved=${line#WALLPAPER=}
                break
            fi
        done < "$config"
        [[ $saved == /* ]] || return 0
        wall=$saved
    fi
    [[ -f $wall && -r $wall ]] || return 1

    if [[ ${XDG_SESSION_TYPE:-} == wayland || ( -z ${XDG_SESSION_TYPE:-} && -n ${WAYLAND_DISPLAY:-} ) ]]; then
        wayland=true
        command -v wlr-randr >/dev/null || output_query_available=false
    fi
    while :; do
        if backdrops=$(timeout 1s xfconf-query -c xfce4-desktop -l -v 2>/dev/null); then
            if [[ $output_query_available == false ]]; then
                status=1
                break
            elif [[ $wayland == true ]]; then
                # Xwayland reports synthetic outputs. Ask the compositor for its real connectors.
                output=$(LC_ALL=C timeout 1s wlr-randr 2>/dev/null) || output=''
                monitors=$(awk '/^[^[:space:]]/ { name=$1 } $1 == "Enabled:" && $2 == "yes" { print name }' <<< "$output")
            else
                output=$(LC_ALL=C timeout 1s xrandr --query 2>/dev/null) || output=''
                monitors=$(awk '$2 == "connected" && / [0-9]+x[0-9]+[+-][0-9]+[+-][0-9]+/ {print $1}' <<< "$output")
                [[ ${DISPLAY:-} =~ \.([0-9]+)$ ]] && screen=${BASH_REMATCH[1]}
            fi
            [[ -n $monitors ]] && break
            if (( SECONDS >= deadline )); then
                status=1
                break
            fi
        fi
        (( SECONDS < deadline )) || return 1
        sleep 0.2
    done
    if [[ $wayland == false && -n $monitors ]]; then
        value=$(timeout 1s xfconf-query -c xfwm4 -p /general/workspace_count 2>/dev/null) || value=''
        # Match the range of Xfwm's Workspaces settings dialog.
        [[ $value =~ ^([1-9][0-9]?|100)$ ]] && workspaces=$value
    fi

    while read -r property value; do
        [[ $property =~ ^(/backdrop/screen[0-9]+/monitor[A-Za-z0-9_.-]+/workspace[0-9]+)/[A-Za-z0-9_-]+$ ]] || continue
        prefix=${BASH_REMATCH[1]}
        settings[$property]=$value
        configured[$prefix]=1
        if [[ $mode == extend ]]; then
            # Mirror the choice only when earlier outputs share one managed image.
            if [[ $property == */last-image ]]; then
                [[ $value == "$wall" || $value -ef $wall ]] || return 0
                managed=true
            fi
            [[ $property != */backdrop-cycle-enable || $value != true ]] || return 0
        elif [[ $property == */last-image ]]; then
            targets[$prefix]=1
        fi
    done <<< "$backdrops"
    [[ $mode != extend || $managed == true ]] || return 0

    # Include active outputs as well as existing paths, including additional compositor workspaces.
    while read -r output; do
        [[ -n $output ]] || continue
        [[ $output =~ ^[A-Za-z0-9_.-]+$ ]] || return 1
        for ((ws = 0; ws < workspaces; ws++)); do
            targets[/backdrop/screen$screen/monitor$output/workspace$ws]=1
        done
    done <<< "$monitors"

    if [[ $mode == select && ${#targets[@]} == 0 ]]; then
        return 1
    fi
    for prefix in "${!targets[@]}"; do
        if [[ $mode == extend ]]; then
            [[ ! ${configured[$prefix]+set} ]] || continue
        elif [[ $mode == first ]]; then
            image=${settings[$prefix/last-image]-$stock_wall}
            style=${settings[$prefix/image-style]-5}
            [[ $image == "$stock_wall" ]] || continue
            [[ $style == 5 && ${settings[$prefix/backdrop-cycle-enable]-false} != true ]] || continue
        fi
        timeout 1s xfconf-query -c xfce4-desktop -p "$prefix/last-image" -n -t string -s "$wall" \
            >/dev/null 2>&1 || return 1
        wallpaper_changed=true
    done
    if [[ $wallpaper_changed == true ]]; then
        timeout 1s xfdesktop --reload >/dev/null 2>&1 || :
    fi
    # Without output discovery, do not mark the first run complete.
    [[ $mode != first ]] || return "$status"
}
