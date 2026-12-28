#!/usr/bin/env bash
# Single-use Arch container. Never switch from a requested release to a development key.
set -euo pipefail
[[ -e /.dockerenv && $EUID = 0 && ( $1 == kernel || -d /packages ) && -f /src/VERSION && -d /out ]]
[[ $FURROS_ARCH_SNAPSHOT =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}$ ]]
[[ $1 == kernel || ${FURROS_ISO_EDITION:-} == lite || ${FURROS_ISO_EDITION:-} == offline ]]
printf 'Server = https://archive.archlinux.org/repos/%s/$repo/os/$arch\n' "$FURROS_ARCH_SNAPSHOT" > /etc/pacman.d/mirrorlist
pacman-key --init
pacman-key --populate archlinux
if [[ $1 == kernel ]]; then
    pacman -Syyuu --needed --noconfirm base-devel curl bc binutils cpio gettext glibc libelf libgcc \
        openssl pahole perl python rust rust-bindgen rust-src tar xxhash xz zlib zstd
    useradd -m builder
    runuser -u builder -- env SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
        bash /src/tools/build_cachyos.sh /home/builder/kernels
    python3 -I /src/tools/cachyos_packages.py /home/builder/kernels --stage /out
    exit 0
fi
pacman -Syyuu --needed --noconfirm archiso git gettext python python-fonttools rust base-devel
case "$1" in
    signed)
        export FURROS_SIGNED_REPO_DIR=/packages
        export FURROS_REPO_SIGNER=5F0751FABFB70AB57362FFB4B72F620D0762C85A
        ;;
    development)
        # Exercise the same disposable signing path as a local build.
        useradd -m builder
        export FURROS_FURRBOOT_EFI=/src/bootloader/furrboot/target/x86_64-unknown-uefi/release/furrboot.efi
        export FURROS_CACHYOS_DIR=/packages
        export FURROS_WALLPAPER_PLAYERS_DIR=/packages
        for player in mpvpaper plasma6-wallpapers-smart-video-wallpaper-reborn xwinwrap-git; do
            packages=(/packages/"$player"-[0-9r]*.pkg.tar.zst)
            [[ ${#packages[@]} == 1 && -f ${packages[0]} ]]
            hash=$(sha256sum "/src/packages/wallpaper-players/$player/PKGBUILD")
            bsdtar -xOf "${packages[0]}" .BUILDINFO | grep -Fx "pkgbuild_sha256sum = ${hash%% *}"
        done
        export FURROS_NVIDIA_580_DIR=/packages
        ;;
    *) exit 2 ;;
esac
bash /src/tools/build.sh /src /out
