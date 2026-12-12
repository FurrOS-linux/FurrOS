#!/usr/bin/env bash
# Deepin's window manager vs. today's KDE libraries: does every symbol deepin-kwin imports from kscreenlocker and
# kglobalacceld still exist? Catches the 18.11 breakage (Arch deepin-kwin 6.0.8-12 vs kscreenlocker 6.8:
# "symbol lookup error", DDE left without a window manager) before a user does. Runs in the builder as root,
# like check-packages.sh; downloads only the packages themselves (no dependencies) into a private pacman db.
#   bash tools/check-kwin-abi.sh /path/to/furros-deepin-kwin.pkg.tar.zst
# Checked:
#   * The supplied FurrOS package must pass.
#   * Arch's deepin-kwin                                      -> informational: once it passes again, Arch has
#     rebuilt it and packages/furros-deepin-kwin can be retired
set -uo pipefail
ours=$(realpath -e -- "${1:?Pass the path to the built FurrOS Deepin KWin package}") || exit 1
[[ -f $ours ]] || exit 1
W=$(mktemp -d) || exit 1
trap 'rm -rf -- "$W"' EXIT
DB=$W/db
mkdir -p "$DB" "$W/pkgs" || exit 1
# DownloadUser needs to traverse the temporary directories to reach its downloads.
chmod 0711 "$W" "$DB" || exit 1
chmod 0755 "$W/pkgs" || exit 1
pacman --dbpath "$DB" -Sy >/dev/null || { echo "FAIL pacman -Sy"; exit 1; }
pacman --dbpath "$DB" -Sw --cachedir "$W/pkgs" --noconfirm --nodeps --nodeps kscreenlocker kglobalacceld deepin-kwin >/dev/null 2>&1 \
    || { echo "FAIL download kscreenlocker/kglobalacceld/deepin-kwin"; exit 1; }
ver() { basename "$1" | sed -E 's/^(.*)-([^-]+-[^-]+)-x86_64\.pkg\.tar\.zst$/\1 \2/'; }

# what today's libraries export
mkdir -p "$W/x/libs"
for p in "$W"/pkgs/kscreenlocker-*.pkg.tar.zst "$W"/pkgs/kglobalacceld-*.pkg.tar.zst; do
    bsdtar -xf "$p" -C "$W/x/libs" || exit 1
    echo "lib: $(ver "$p")"
done
nm -D --defined-only "$W"/x/libs/usr/lib/libKScreenLocker.so.*.* "$W"/x/libs/usr/lib/libKGlobalAccelD.so.*.* 2>/dev/null \
    | awk '{print $3}' | sort -u > "$W/have" || exit 1
[[ -s $W/have ]] || exit 1

check() {  # check <label> <package file> -> 0 when every ScreenLocker/KGlobalAccelD import resolves
    local label=$1 pkg=$2 d
    d=$W/x/$label
    mkdir -p "$d" || return 1
    bsdtar -xf "$pkg" -C "$d" || return 1
    find "$d/usr" -type f \( -name 'libkwin*.so*' -o -name kwin_x11 -o -name kwin_wayland \) -print0 > "$d.elf" || return 1
    [[ -s $d.elf ]] || return 1
    xargs -0 -r nm -D --undefined-only < "$d.elf" 2>/dev/null \
        | awk '$2 ~ /ScreenLocker|KGlobalAccelD/ {print $2}' | sort -u > "$d.need" || return 1
    local miss
    miss=$(comm -23 "$d.need" "$W/have") || return 1
    if [[ -z $miss ]]; then
        echo "PASS $label ($(ver "$pkg")): $(wc -l < "$d.need") kscreenlocker/kglobalacceld symbols resolve"
        return 0
    fi
    echo "FAIL $label ($(ver "$pkg")): missing in today's libraries:"
    echo "$miss" | c++filt | sed 's/^/       /'
    return 1
}

RC=0
check furros-deepin-kwin "$ours" || RC=1
arch_packages=("$W"/pkgs/deepin-kwin-*.pkg.tar.zst)
if check arch-deepin-kwin "${arch_packages[0]}"; then
    echo "NOTE Arch's deepin-kwin loads with today's KDE libraries again: furros-deepin-kwin can be retired"
else
    echo "NOTE Arch's deepin-kwin is still broken: keep shipping furros-deepin-kwin"
fi
echo "KWIN ABI CHECK DONE: $([[ $RC == 0 ]] && echo ok || echo FAILED)"
exit $RC
