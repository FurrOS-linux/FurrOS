#!/usr/bin/env bash
# Build the kernel once, outside the live filesystem, for both Arch editions.
set -euo pipefail
if (( $# != 1 || EUID == 0 )); then
    echo "Usage (as an unprivileged user): $0 OUTPUT_DIR | --verify-source" >&2
    exit 2
fi
root=$(realpath -- "$(dirname -- "$0")/..")
if [[ $1 == --verify-source ]]; then
    parent=/var/tmp
else
    output=$(realpath -m -- "$1")
    if [[ -e $output || -L $1 ]]; then
        echo "Output path already exists: $output" >&2
        exit 1
    fi
    parent=$(dirname -- "$output")
    mkdir -p -- "$parent"
fi

umask 022
work=$(mktemp -d -- "$parent/.cachyos.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir -m 700 -- "$work/home" "$work/gpg"
mkdir -- "$work/build" "$work/packages" "$work/sources"
cp -- "$root/kernel/linux-cachyos/"{PKGBUILD,config,0001-sched_ext-keep-scx_bpf_error_bstr-in-BTF.patch} "$work/build/"
cache=$(realpath -e -- "${FURROS_CACHYOS_SOURCES:-$work/sources}")
[[ -d $cache ]]

# Pin the release signer without modifying the developer's personal keyring.
key=FA8F4EED8E0A3C02E087A18E886DC30D41BCA90F
curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 --max-time 60 \
    "https://keys.openpgp.org/vks/v1/by-fingerprint/$key" -o "$work/signer.asc"
gpg=(gpg --no-options --homedir "$work/gpg" --batch)
"${gpg[@]}" --import "$work/signer.asc"
[[ $("${gpg[@]}" --with-colons --fingerprint --list-keys |
    awk -F: '$1=="pub" {primary=1} primary && $1=="fpr" {print $10; primary=0}') == "$key" ]] ||
    { echo "Unexpected CachyOS source signer" >&2; exit 1; }

cd -- "$work/build"
# Ignore local CachyOS build overrides and personal makepkg configuration.
build=(env -i HOME="$work/home" PATH=/usr/bin:/bin LANG=C.UTF-8
       GNUPGHOME="$work/gpg" SRCDEST="$cache" PKGDEST="$work/packages" BUILDDIR="$work"
       PACKAGER='FurrOS <community-build@furros.invalid>')
if [[ -n ${SOURCE_DATE_EPOCH:-} ]]; then
    [[ $SOURCE_DATE_EPOCH =~ ^[0-9]+$ ]]
    build+=(SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH")
fi
if [[ $1 == --verify-source ]]; then
    "${build[@]}" makepkg --verifysource
    exit 0
fi
"${build[@]}" makepkg --cleanbuild --noconfirm
cargo run --quiet --locked --manifest-path "$root/tools/rust-tools/Cargo.toml" \
    --target-dir "$work/check" --bin cachyos_packages -- "$work/packages"
mv -Tn -- "$work/packages" "$output"
[[ ! -e $work/packages ]]
