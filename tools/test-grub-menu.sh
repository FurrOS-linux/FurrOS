#!/usr/bin/env bash
# Use Arch's real generator with disposable kernels and simulated filesystem probes.
set -euo pipefail
root=$(realpath "$(dirname "$0")/..")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
[[ -x /etc/grub.d/10_linux && -r /usr/share/grub/grub-mkconfig_lib ]]
bwrap --die-with-parent --new-session --unshare-all --clearenv \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/bin sbin \
    --symlink usr/lib lib --symlink usr/lib lib64 --dev /dev --proc /proc \
    --tmpfs /tmp --tmpfs /boot --tmpfs /etc --bind "$work" /out \
    --ro-bind /etc/grub.d/10_linux /etc/grub.d/10_linux \
    --ro-bind "$root/profile/airootfs/etc/grub.d/11_furros_safe_graphics" /recovery \
    --setenv PATH /tmp:/usr/bin --setenv LC_ALL C --setenv HOME /tmp \
    --chdir /tmp bash -e -s <<'INSIDE'
export pkgdatadir=/usr/share/grub GRUB_DEVICE=/dev/fixture GRUB_DEVICE_BOOT=/dev/boot
export GRUB_DISTRIBUTOR=FurrOS GRUB_DISABLE_RECOVERY=true
export GRUB_CMDLINE_LINUX_DEFAULT="loglevel=3 quiet splash zswap.enabled=0"
export grub_probe=/tmp/probe grub_mkrelpath=/tmp/relative
cat >/tmp/probe <<'SH'
#!/bin/sh
case "$*" in
    *target=partmap*) echo gpt ;;
    *target=fs_uuid*) echo ABCD-1234 ;;
    *target=fs*) echo "$GRUB_FS" ;;
    *target=compatibility_hint*) echo hd0,gpt1 ;;
esac
SH
cat >/tmp/relative <<'SH'
#!/bin/sh
if [ "$GRUB_FS" = btrfs ]; then
    printf '/@%s\n' "${1%/}"
else
    printf '%s\n' "${1%/}"
fi
SH
chmod +x /tmp/probe /tmp/relative
kernels=(linux linux-lts linux-zen linux-cachyos)
for k in "${kernels[@]}"; do
    echo test >"/boot/vmlinuz-$k"
    echo test >"/boot/initramfs-$k.img"
done
mkdir -p /etc/furros /boot/EFI/FurrOS /boot/efi/EFI/FurrOS
for layout in ia32 encrypted x64 bios; do
    export GRUB_FS=ext4 GRUB_CMDLINE_LINUX=""
    rm -f /boot/{,efi/}EFI/FurrOS/grubia32.efi
    case $layout in
        ia32) echo test >/boot/EFI/FurrOS/grubia32.efi ;;
        encrypted)
            echo test >/boot/efi/EFI/FurrOS/grubia32.efi
            export GRUB_FS=btrfs GRUB_CMDLINE_LINUX="rd.luks.name=123=cryptroot root=/dev/mapper/cryptroot" ;;
        x64) echo test >/boot/EFI/FurrOS/grubx64.efi ;;
        bios) rm -f /boot/EFI/FurrOS/grubx64.efi ;;
    esac
    for k in "${kernels[@]}"; do
        export GRUB_TOP_LEVEL="/boot/vmlinuz-$k"
        file="/out/$layout-$k.cfg"
        /etc/grub.d/10_linux >"$file"
        sh /recovery >>"$file"
        grub-script-check "$file"
    done
done
INSIDE
FURROS_GRUB_MENUS="$work" cargo test --offline --locked --manifest-path "$root/src/installer/rust/Cargo.toml" \
    loader::arch_grub_output -- --ignored --exact
