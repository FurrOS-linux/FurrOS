#!/usr/bin/env bash
# Stage identical native commands for the installed packages and the Live image.
set -euo pipefail

src=$(realpath "$(dirname "$0")/..")
base=$1
air=$(realpath "$2")
target=$(realpath -m "$3")
bash "$src/tools/build-session-tools.sh" "$base" "$air" "$target"

stage_bins() {
    local manifest=$1 dir=$2 program
    local -a bins=()
    shift 2
    if [[ $manifest == academy/rust ]]; then bins+=(--features web); fi
    for program in "$@"; do bins+=(--bin "$program"); done
    cargo build --manifest-path "$src/src/$manifest/Cargo.toml" --locked --release \
        --target-dir "$target" "${bins[@]}"
    for program in "$@"; do
        install -Dm755 "$target/release/$program" "$air/usr/lib/furros/$dir/$program"
    done
}

drivers=(furros-hardware furros-display-report)
wallpapers=(furros-wallpaper-assets furros-wallpaper-guard)
updates=(center furros-update-dialog release_channel update_journal)
if [[ $base == arch ]]; then
    drivers+=(furros-repair-x11)
    wallpapers+=(furros-profiles)
    stage_bins system-tools . furros-deepin-lock
    stage_bins academy/rust . ssh-setup
    rm -f -- "$air/usr/lib/furros/deepin_lock.py"
    updates+=(update_sources update_keys xorg_guard repair_mirrors)
else
    # The wizard targets Arch's sshd.service and factory configuration only.
    rm -f -- "$air/usr/lib/furros/ssh-setup" "$air/usr/local/bin/furros-ssh-setup" \
        "$air/usr/share/applications/furros-ssh-setup.desktop" \
        "$air/usr/share/polkit-1/actions/xyz.furros.ssh-setup.policy"
fi
stage_bins academy/rust . furros-artists
rm -f -- "$air/usr/share/furros/artists.py"
stage_bins academy/rust academy furros-academy furros-web-reader furros-welcome furros-lapa \
    furros-ssh-setup furros-tray-refresh furros-achievements
stage_bins update-center/rust update-center "${updates[@]}"
stage_bins system-tools drivers "${drivers[@]}"
stage_bins system-tools wallpapers "${wallpapers[@]}"
if [[ $base == ubuntu ]]; then
    printf '%s\n' ubuntu > "$air/usr/lib/furros/drivers/ubuntu"
fi
