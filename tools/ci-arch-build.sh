#!/usr/bin/env bash
# Single-use Arch container. Never switch from a requested release to a development key.
set -euo pipefail
[[ -e /.dockerenv && $EUID = 0 && -d /packages && -f /src/VERSION && -d /out ]]
[[ $FURROS_ARCH_SNAPSHOT =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}$ ]]
[[ $FURROS_ISO_EDITION == lite || $FURROS_ISO_EDITION == offline ]]
printf 'Server = https://archive.archlinux.org/repos/%s/$repo/os/$arch\n' "$FURROS_ARCH_SNAPSHOT" > /etc/pacman.d/mirrorlist
pacman-key --init
pacman-key --populate archlinux
pacman -Syyuu --needed --noconfirm archiso git gettext python python-fonttools rust base-devel
case "$1" in
    signed)
        export FURROS_SIGNED_REPO_DIR=/packages
        export FURROS_REPO_SIGNER=5F0751FABFB70AB57362FFB4B72F620D0762C85A
        ;;
    development)
        # This repository is signed with a disposable key. Only the packages
        # embedded in this CI image belong to that trust domain.
        export FURROS_REPO_OFFLINE=1
        useradd -m builder
        keydir=$(mktemp -d)
        export FURROS_REPO_SIGNING_HOME="$keydir"
        gpg --homedir "$keydir" --batch --pinentry-mode loopback --passphrase '' \
            --quick-generate-key 'FurrOS CI, development builds only <ci@furros.invalid>' ed25519 sign 1d
        signer=$(gpg --homedir "$keydir" --batch --with-colons --list-secret-keys |
            awk -F: '$1=="fpr" && !found { print $10; found=1 }')
        [[ $signer =~ ^[0-9A-F]{40}$ ]]
        export FURROS_REPO_SIGNER="$signer"
        export FURROS_FURRBOOT_EFI=/src/bootloader/furrboot/target/x86_64-unknown-uefi/release/furrboot.efi
        export FURROS_NVIDIA_580_DIR=/packages
        ;;
    *) exit 2 ;;
esac
bash /src/tools/build.sh /src /out
