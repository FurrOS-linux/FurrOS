#!/usr/bin/env bash
# Run with bash tools/archiso/test-boot-order.sh. No mounts or privileges.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
source "$here/profile.sh"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"

reject() {
    if "$@" >/dev/null 2>&1; then
        printf 'Unexpected success: %s\n' "$*" >&2
        exit 1
    fi
}

mkdir -p firmware/{amd,intel}-ucode early
sed 's|firmware=/usr/lib/firmware|firmware=firmware|' "$here/furros-live-microcode" > hook
source ./hook
error() { printf '%s\n' "$*" >&2; }
add_file_early() {
    [[ $1 == - && $3 == 644 && $2 == /kernel/x86/microcode/*.bin ]] || return 1
    cat > "early/${2##*/}"
}
printf b > firmware/amd-ucode/second.bin
printf a > firmware/amd-ucode/first.bin
reject build
printf y > firmware/intel-ucode/06-0a-02
printf x > firmware/intel-ucode/06-0a-01
build
[[ $(<early/AuthenticAMD.bin) == ab && $(<early/GenuineIntel.bin) == xy ]]
mv firmware/amd-ucode amd
shopt -s nullglob
reject build
mv amd firmware/amd-ucode
: > firmware/intel-ucode/06-0a-02
reject build

mkdir -p modules/{lts,standard}
printf 'linux-lts\n' > modules/lts/pkgbase
printf 'other' > modules/lts/modules.alias
reject furros_hdt_modalias modules
printf 'linux\n' > modules/standard/pkgbase
printf 'regular' > modules/standard/modules.alias
furros_hdt_modalias modules > index.gz
gzip -dc index.gz | cmp - modules/standard/modules.alias
cp -r modules/standard modules/other
reject furros_hdt_modalias modules
reject furros_prepare_mkarchiso /dev/null dummy
mkdir -p live/etc/mkinitcpio.conf.d
conf=live/etc/mkinitcpio.conf.d/archiso.conf
printf 'HOOKS=(base udev microcode modconf)\n' > "$conf"
furros_live_profile live "$here"
grep -Fxq 'HOOKS=(base udev plymouth furros-live-microcode modconf)' "$conf"
cmp "$here/furros-live-microcode" live/etc/initcpio/install/furros-live-microcode
reject furros_live_profile live "$here"
echo 'Live boot order checks passed'
