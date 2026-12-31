#!/usr/bin/env bash
# No display, wallpaper or game is needed. A private config and unique sleep
# units exercise the same user manager, file locks and pause reasons.
set -euo pipefail
[[ ${FURROS_TEST_USER_UNITS:-} == 1 && -d ${XDG_RUNTIME_DIR:-} ]] || {
    echo 'Set FURROS_TEST_USER_UNITS=1 inside a test user session.' >&2
    exit 77
}
dir=$(mktemp -d)
id=${dir##*.}
x="test$id:74"
w="socket-$id"
export XDG_CONFIG_HOME=$dir
controller="$dir/controller"
mkdir -p "$dir/furros"
printf '%s\n' 'WALLPAPER=/dev/null' >"$dir/furros/wallpaper.conf"
sed 's|/usr/local/bin/furros-wallpaper --render|/usr/bin/sleep 120|' \
    "$(dirname "$0")/../profile/airootfs/usr/local/bin/furros-wallpaper" >"$controller"
unit() { systemd-escape --template=furros-wallpaper@.service -- "$1"; }
pid() { systemctl --user show -p MainPID --value "$(unit "$1")" || :; }
call() {
    local display=$1
    shift
    if [[ $display == "$x"* ]]; then
        WAYLAND_DISPLAY='' DISPLAY="$display" bash "$controller" "$@"
    else
        WAYLAND_DISPLAY="$display" DISPLAY="$x" bash "$controller" "$@"
    fi
}
aliases=("$x" "$x.0" "$x.1" "$w" "$XDG_RUNTIME_DIR/$w")
for d in "${aliases[@]}"; do
    tag=$(unit "$d")
    [[ $(systemctl --user show "$tag" -p LoadState --value) == not-found ]]
    [[ ! -e $XDG_RUNTIME_DIR/$tag.lock ]]
done
cleanup() {
    for d in "${aliases[@]}"; do
        tag=$(unit "$d")
        if systemctl --user is-active --quiet "$tag"; then
            systemctl --user thaw "$tag" || :
            systemctl --user stop "$tag" || :
        fi
        rm -f -- "$XDG_RUNTIME_DIR/$tag.lock" "$XDG_RUNTIME_DIR/$tag.hold-"{game,user}
    done
    rm -f -- "$controller" "$dir/furros/wallpaper.conf"
    rmdir "$dir/furros" "$dir"
}
trap cleanup EXIT
check() {
    local short=$1 long=$2 p a b
    call "$short" --start & a=$!
    call "$long" --start & b=$!
    wait "$a" && wait "$b" || return 1
    p=$(pid "$short")
    [[ $p -gt 0 && $(pid "$long") == 0 ]]
    call "$long" --game-start
    [[ $(call "$short" --status) == *PauseReason=game*"FreezerState=frozen"* ]]
    call "$short" --pause
    call "$short" --game-end
    [[ $(call "$long" --status) == *PauseReason=user*"FreezerState=frozen"* ]]
    call "$long" --resume
    [[ $(pid "$short") == "$p" && $(call "$short" --status) == *FreezerState=running* ]]
    call "$long" --stop
    [[ $(pid "$short") == 0 ]]
}
call "$x.1" --start
second=$(pid "$x.1")
[[ $second -gt 0 ]]
check "$x" "$x.0"
echo "Shared X11 state"
check "$w" "$XDG_RUNTIME_DIR/$w"
echo "Shared Wayland state"

prior() {
    local tag
    tag=$(unit "$x.0")
    : > "$XDG_RUNTIME_DIR/$tag.lock"
    systemd-run --user --quiet --collect --unit="$tag" --property=Type=exec /usr/bin/sleep 120
    systemctl --user freeze "$tag"
    : > "$XDG_RUNTIME_DIR/$tag.hold-game"
}
prior
old=$(pid "$x.0")
[[ $old -gt 0 && $(call "$x" --status) == *PauseReason=game* ]]
call "$x" --start
[[ $(pid "$x.0") == "$old" && $(pid "$x") == 0 ]]
call "$x" --game-end
[[ $(call "$x.0" --status) == *FreezerState=running* ]]
call "$x.0" --pause
call "$x" --apply
current=$(pid "$x")
[[ $current -gt 0 && $(pid "$x.0") == 0 ]]
[[ $(call "$x.0" --status) == *PauseReason=user*"FreezerState=frozen"* ]]
echo "Active legacy unit adopted and replaced on apply"
prior
call "$x.0" --start
[[ $(pid "$x") == "$current" && $(pid "$x.0") == 0 ]]
call "$x" --resume
[[ $(call "$x" --status) == *PauseReason=game*"FreezerState=frozen"* ]]
call "$x.0" --game-end
[[ $(call "$x" --status) == *FreezerState=running* ]]
call "$x.0" --stop
[[ $(pid "$x.1") == "$second" ]]
call "$x.1" --stop
echo "Duplicate legacy unit retired, other screen unchanged"
