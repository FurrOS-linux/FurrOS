#!/usr/bin/env bash
# Small read-only report for old and current Live images. No upload or disk changes.
set -uo pipefail
export LC_ALL=C PATH=/usr/bin:/bin
backend=/usr/lib/furros/installer/furros-installer-backend
printf 'FurrOS boot and disk report 1\n'
kernel=$(uname -r)
[[ $kernel =~ ^[[:alnum:].+_-]+$ ]] && printf 'Kernel %s\n' "$kernel"
if [[ -d /sys/firmware/efi ]]; then
    echo UEFI
    if [[ -e /run/furros-ia32-runtime-error ]]; then
        echo 'EFI variable enumeration failed. Try 32-bit UEFI compatibility. No shared ESP in that mode.'
    fi
    if read -r width < /sys/firmware/efi/fw_platform_size && [[ $width == 32 || $width == 64 ]]; then
        printf 'EFI width %s bits\n' "$width"
    fi
else
    echo BIOS
fi
if [[ -d /run/archiso ]]; then
    echo 'Arch Live'
elif [[ -f /usr/share/furros/ubuntu-live ]]; then
    echo 'Ubuntu Live'
else
    echo 'Installed system or unknown Live environment'
fi
# Include only known flags. Command lines can contain credentials and filesystem IDs.
if [[ -r /proc/cmdline ]]; then
    read -ra flags < /proc/cmdline || :
    for flag in "${flags[@]}"; do
        case "$flag" in
            nomodeset|furros.live=safe|efi=noruntime|copytoram=y|toram|splash|quiet|systemd.unit=multi-user.target)
                printf 'Boot %s\n' "$flag" ;;
            img_dev=*|img_loop=*|iso-scan/filename=*|furros_keep_windows=*|archisodevice=*|archisosearchuuid=*)
                printf 'Boot %s set\n' "${flag%%=*}" ;;
        esac
    done
fi
printf '\nStorage (kernel names, no serials, labels, UUIDs or user paths)\n'
timeout 12s lsblk -e 7 -o KNAME,MAJ:MIN,SIZE,TYPE,FSTYPE,TRAN,RO,RM 2>/dev/null || echo 'lsblk failed'
for mount in /run/archiso/bootmnt /run/archiso/img_dev /run/archiso/copytoram /run/archiso/airootfs \
    /cdrom /isodevice /run/live/medium; do
    if detail=$(findmnt -rn -o MAJ:MIN,FSTYPE --mountpoint "$mount" 2>/dev/null); then
        printf 'Mount %s %s\n' "$mount" "$detail"
    fi
done
# Only query the shipped Live backend. Never fall back to an installation command.
if [[ -x $backend && ( -d /run/archiso || -f /usr/share/furros/ubuntu-live ) ]]; then
    "$backend" --version 2>/dev/null | head -c 100
    scan=("$backend" --scan)
    if (( EUID != 0 )); then scan=(sudo -n "${scan[@]}"); fi
    if result=$(printf '{"diagnostics":true,"quick":true}\n' | timeout -k 5s 45s "${scan[@]}" 2>&1); then
        # The full response contains private partition labels and UUIDs.
        if [[ $result == *'"disks":['* ]]; then
            if [[ $result == *'"disks":[]'* ]]; then echo 'Candidates none'; else echo 'Candidates present'; fi
            # These flags describe excluded disks, not the Live mount or candidate disk.
            [[ $result == *'"live_media":true'* ]] && echo 'Excluded Live disk'
            [[ $result == *'"read_only":true'* ]] && echo 'Excluded read-only disk'
            [[ $result == *'"unavailable":true'* ]] && echo 'Some disks unavailable'
            printf '%s\n' "$result" | grep -Eo '"recovery":(null|"(audited|verified|downloading|windows-resize|interrupted)")' | tr -d '"' || :
            if [[ $result == *'"furros_signatures":true'* ]]; then
                echo 'FurrOS labels found. Installation status unknown from labels alone.'
            fi
        else
            echo 'Unexpected scan response'
        fi
    else
        code=$?
        printf 'Scan exit %s\n' "$code"
        case "$result" in
            *"Live medium unavailable"*|*"cannot identify live medium"*) echo 'Cannot identify Live source' ;;
            *"lsblk failed"*|*"invalid disk inventory"*|*"missing disk inventory"*) echo 'Cannot read disk inventory' ;;
            *"invalid device"*) echo 'Unsupported device name' ;;
            *"sudo:"*) echo 'Live scan permission unavailable' ;;
            *"protected Windows"*|*"must run from RAM"*) echo 'Windows Live boot safety check failed' ;;
            *"storage journal"*) echo 'Check recovery journal' ;;
            *) if (( code == 124 || code == 137 )); then echo 'Scan timed out'; fi ;;
        esac
    fi
fi
printf '\nDisplay\n'
if command -v lspci >/dev/null; then
    timeout 6s lspci -nnk 2>/dev/null | awk '
        /^[^[:space:]]/ { gpu=($0 ~ /VGA compatible controller|Display controller|3D controller/); if (gpu) print }
        gpu && /Kernel driver in use:/ { print }'
fi
for state in /sys/class/drm/card*-*/status; do
    [[ -r $state ]] || continue
    connector=${state%/status}
    read -r status < "$state" && printf '%s %s\n' "${connector##*/}" "$status"
done
timeout 6s systemctl show -p Id -p ActiveState -p SubState -p Result display-manager.service 2>/dev/null || :
if command -v pacman >/dev/null; then
    pacman -Q linux linux-cachyos linux-furros linux-zen linux-lts nvidia-open nvidia-open-dkms nvidia-dkms nvidia-utils \
        nvidia-580xx-dkms nvidia-580xx-utils furrboot 2>/dev/null || :
    pacman -Qql linux 2>/dev/null | grep -E '^/usr/lib/modules/[0-9][A-Za-z0-9+._-]*/(pkgbase|vmlinuz)$' || :
fi
printf 'Report complete. Review before sharing.\n'
