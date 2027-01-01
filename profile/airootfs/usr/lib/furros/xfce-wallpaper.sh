#!/usr/bin/env bash
# One row per active connector. A compositor may omit the current mode.
_xfce_outputs() {
    awk -v wayland="$1" '
        function emit() { if (name && enabled) print name, geometry }
        wayland == "true" {
            if (/^[^[:space:]]/) { emit(); name=$1; enabled=0; geometry="" }
            if ($1 == "Enabled:") enabled=($2 == "yes")
            if ($1 ~ /^[0-9]+x[0-9]+$/ && /current/) geometry=$1
            next
        }
        $2 == "connected" && match($0, / [0-9]+x[0-9]+[+-][0-9]+[+-][0-9]+/) {
            geometry=substr($0, RSTART + 1, RLENGTH - 1)
            sub(/[+-].*/, "", geometry)
            print $1, geometry
        }
        END { if (wayland == "true") emit() }'
}

# Xfdesktop stores one image per connector and workspace, even for the same display.
# first replaces untouched defaults, extend follows output changes, select is explicit.
xfce_wallpaper() {
    local mode=$1 wall=$2 config=$3 saved line managed=false
    local backdrops monitors='' workspaces=4 screen=0 output property value prefix ws
    local wayland=false output_query_available=true wallpaper_changed=false
    local image style status=0 deadline=$((SECONDS + 3))
    local stock_wall=/usr/share/backgrounds/xfce/xfce-x.svg
    local share=${4:-/usr/share} family='' geometry width aspect variant
    local -A settings=() targets=() configured=() sized=()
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
    # current.png is a symlink. Match only the bundled artwork, never a similarly
    # named personal photo. Reuse the same uncropped images as Plasma.
    if [[ $wall -ef $share/backgrounds/furros/furros-yuki.png ]]; then
        family=$share/wallpapers/FurrOS-Yuki/contents/images
    elif [[ $wall -ef $share/backgrounds/furros/furros-yuki-danyok.png ]]; then
        family=$share/wallpapers/FurrOS-YukiDanyok/contents/images
    fi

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
                monitors=$(_xfce_outputs true <<< "$output")
            else
                output=$(LC_ALL=C timeout 1s xrandr --query 2>/dev/null) || output=''
                monitors=$(_xfce_outputs false <<< "$output")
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
                if [[ $value != "$wall" && ! $value -ef $wall ]]; then
                    [[ -n $family && ( $value == "$family/1350x1080.png" ||
                        $value == "$family/1440x1080.png" || $value == "$family/1728x1080.png" ) ]] || return 0
                fi
                managed=true
            fi
            [[ $property != */backdrop-cycle-enable || $value != true ]] || return 0
        elif [[ $property == */last-image ]]; then
            targets[$prefix]=$wall
        fi
    done <<< "$backdrops"
    [[ $mode != extend || $managed == true ]] || return 0

    # Include active outputs as well as existing paths, including additional compositor workspaces.
    while read -r output geometry; do
        [[ -n $output ]] || continue
        [[ $output =~ ^[A-Za-z0-9_.-]+$ ]] || return 1
        image=$wall
        if [[ -n $family && $geometry =~ ^([1-9][0-9]{0,4})x([1-9][0-9]{0,4})$ ]]; then
            # Width at a common height of 1080. Prefer the narrower composition
            # on in-between screens, allowing 1% for display mode rounding.
            aspect=$((BASH_REMATCH[1] * 1080 / BASH_REMATCH[2]))
            if (( aspect * 100 < 1920 * 99 )); then
                width=1350
                if (( aspect * 100 >= 1728 * 99 )); then width=1728
                elif (( aspect * 100 >= 1440 * 99 )); then width=1440
                fi
                variant=$family/${width}x1080.png
                if [[ -f $variant && -s $variant && -r $variant ]]; then image=$variant; fi
            fi
        fi
        for ((ws = 0; ws < workspaces; ws++)); do
            prefix=/backdrop/screen$screen/monitor$output/workspace$ws
            targets[$prefix]=$image
            if [[ -n $geometry && -n $family ]]; then sized[$prefix]=1; fi
        done
    done <<< "$monitors"

    if [[ $mode == select && ${#targets[@]} == 0 ]]; then
        return 1
    fi
    for prefix in "${!targets[@]}"; do
        if [[ $mode == extend && ${configured[$prefix]+set} ]]; then
            # A normal boot and a safe-graphics boot can keep the connector
            # name but change its geometry. Only refit a managed zoomed image.
            [[ ${sized[$prefix]+set} && ${settings[$prefix/image-style]-5} == 5 ]] || continue
            image=${settings[$prefix/last-image]-}
            [[ -n $image && $image != "${targets[$prefix]}" && ! $image -ef ${targets[$prefix]} ]] || continue
        elif [[ $mode == first ]]; then
            image=${settings[$prefix/last-image]-$stock_wall}
            style=${settings[$prefix/image-style]-5}
            [[ $image == "$stock_wall" ]] || continue
            [[ $style == 5 && ${settings[$prefix/backdrop-cycle-enable]-false} != true ]] || continue
        fi
        image=${targets[$prefix]}
        timeout 1s xfconf-query -c xfce4-desktop -p "$prefix/last-image" -n -t string -s "$image" \
            >/dev/null 2>&1 || return 1
        wallpaper_changed=true
    done
    if [[ $wallpaper_changed == true ]]; then
        timeout 1s xfdesktop --reload >/dev/null 2>&1 || :
    fi
    # Without output discovery, do not mark the first run complete.
    [[ $mode != first ]] || return "$status"
}
