#!/usr/bin/env bash
# Exercise the installer against an ordinary directory, without a disk or UEFI.
set -euo pipefail
# shellcheck source=/dev/null
source <(sed -n '/^install_efi_menu() {$/,/^}$/p' "$(dirname "$0")/target.sh")
box=$(mktemp -d)
trap 'rm -rf -- "$box"' EXIT
esp=/boot/efi
inside() {
    [[ $1 == furrboot-install && $2 == --esp && $3 == "$esp" ]] || exit 99
    echo "$*" >> "$root/log"
    if [[ $# == 3 ]]; then
        [[ $fault != nvram && $fault != both ]]
    else
        [[ $4 == --no-nvram && $mode == whole && $fault != both ]]
    fi
}
check() {
    mode=$1 fault=$2
    local expected=$3 calls=$4 result=0
    root="$box/$mode-$fault"
    mkdir -p "$root$esp"/{EFI/BOOT,EFI/FurrOS,loader/entries}
    echo loader > "$root$esp/EFI/FurrOS/furrboot.efi"
    echo 'linux /vmlinuz' > "$root$esp/loader/entries/furros.conf"
    if [[ $mode == whole ]]; then
        echo loader > "$root$esp/EFI/BOOT/BOOTX64.EFI"
    else
        echo foreign > "$root$esp/EFI/BOOT/BOOTX64.EFI"
    fi
    case $fault in
        fallback) echo mismatch > "$root$esp/EFI/BOOT/BOOTX64.EFI";;
        missing) : > "$root$esp/EFI/FurrOS/furrboot.efi";;
        menu) : > "$root$esp/loader/entries/furros.conf";;
    esac
    install_efi_menu 2>"$root/log.err" || result=$?
    [[ $result == "$expected" && $(wc -l < "$root/log") == "$calls" ]]
    if [[ $mode == whole && $fault == nvram ]]; then
        grep -q '^@@W .*BOOTX64.EFI' "$root/log.err"
    else
        ! grep -q '^@@W' "$root/log.err" || exit 1
    fi
    if [[ $mode != whole ]]; then
        grep -qx foreign "$root$esp/EFI/BOOT/BOOTX64.EFI"
    fi
    echo "$mode $fault OK"
}
check whole success 0 1
check whole nvram 0 2
check whole both 1 2
check whole fallback 1 1
check whole missing 1 1
check whole menu 1 1
for how in manual alongside; do
    check "$how" success 0 1
    check "$how" nvram 1 1
    check "$how" menu 1 1
done
