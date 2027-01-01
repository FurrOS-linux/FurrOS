#!/usr/bin/env bash
# Single-use Arch container. Never switch from a requested release to a development key.
set -euo pipefail
[[ -e /.dockerenv && $EUID = 0 && -f /src/VERSION && -d /out ]]
[[ $FURROS_ARCH_SNAPSHOT =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}$ ]]
case "$1" in
    inspect|inspect-development) [[ -d /images && $FURROS_ISO_EDITION =~ ^(lite|offline|both)$ ]] ;;
    kernel|package) ;;
    signed|development) [[ -d /packages && $FURROS_ISO_EDITION =~ ^(lite|offline)$ ]] ;;
    *) exit 2 ;;
esac
printf "Server = https://archive.archlinux.org/repos/%s/\$repo/os/\$arch\n" "$FURROS_ARCH_SNAPSHOT" > /etc/pacman.d/mirrorlist
pacman-key --init
pacman-key --populate archlinux
if [[ $1 == inspect || $1 == inspect-development ]]; then
    boot_check=()
    if [[ $1 == inspect-development ]]; then
        boot_check=(--local-furrboot --furrboot-efi /src/bootloader/furrboot/target/x86_64-unknown-uefi/release/furrboot.efi)
    fi
    pacman -Syyuu --needed --noconfirm libisoburn rust gcc squashfs-tools gettext libarchive
    pacman -Q squashfs-tools libisoburn gettext libarchive rust
    workspace=$(runuser -u nobody -- mktemp -d /var/tmp/inspect.XXXXXXXX)
    runuser -u nobody -- env CARGO_HOME="$workspace/cargo" cargo build --locked --release \
        --manifest-path /src/tools/rust-tools/Cargo.toml --target-dir "$workspace/target" --bin verify_release_payload
    version=$(tr -d '\r\n' < /src/VERSION)
    editions=("$FURROS_ISO_EDITION")
    if [[ $FURROS_ISO_EDITION == both ]]; then editions=(lite offline); fi
    for edition in "${editions[@]}"; do
        images=("/images/$edition/"*.iso)
        [[ ${#images[@]} == 1 && -f ${images[0]} && ! -L ${images[0]} ]]
        runuser -u nobody -- "$workspace/target/release/verify_release_payload" --checkout /src \
            --iso "${images[0]}" --version "$version" --repository signed \
            --require-furrboot --against-checkout "${boot_check[@]}" > "/out/$edition.json"
    done
    exit 0
fi
if [[ $1 == kernel ]]; then
    pacman -Syyuu --needed --noconfirm base-devel curl bc binutils cpio gettext glibc libelf libgcc \
        openssl pahole perl python rust rust-bindgen rust-src tar xxhash xz zlib zstd
    useradd -m builder
    runuser -u builder -- env SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
        bash /src/tools/build_cachyos.sh /home/builder/kernels
    cargo run --quiet --locked --manifest-path /src/tools/rust-tools/Cargo.toml \
        --target-dir /var/tmp/furros-kernel-check --bin cachyos_packages -- /home/builder/kernels --stage /out
    exit 0
fi
probe_deps=()
if [[ $1 == signed && $FURROS_ISO_EDITION == offline ]]; then
    probe_deps=(xorg-server bubblewrap)
fi
# Use the same x11-dl build inputs for standalone packages and Live images.
pacman -Syyuu --needed --noconfirm archiso mkinitcpio grub git gettext python python-fonttools rust base-devel \
    libx11 libxext libglvnd libxcursor libxxf86vm libxft libxinerama libxi \
    libxmu libxrandr libxtst libxrender libxpresent libxss libxt qt6-base qt6-declarative qt6-webengine qt6-webchannel "${probe_deps[@]}"
case "$1" in
    package)
        useradd -m builder
        FURROS_STAGE_PACKAGES=1 bash /src/tools/build.sh /src /stage
        exit 0
        ;;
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
