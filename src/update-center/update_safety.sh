# shellcheck shell=bash
# Shared by the Arch and Ubuntu update commands.

update_journal=/usr/lib/furros/update-center/update_journal
update_lock=/run/furros-update

# Normalize channel arguments once. Only the dedicated selector may replace
# a source. Checks and plans pass the choice to the read-only helper.
update_parse_channel() {
    local base=$1 option mode action=
    shift
    (( $# <= 2 )) || return 2
    option=$1
    if [[ $option == --channel ]]; then
        if (( $# == 1 )); then
            channel_action=--channel
            return
        fi
        option="--channel=$2"
    elif (( $# == 2 )); then
        case $1 in
            --check|--plan|--list) action=$1; option=$2 ;;
            *) action=$2 ;;
        esac
        case "$base:$action" in
            arch:--check|arch:--plan|arch:--list|ubuntu:--check) ;;
            *) return 2 ;;
        esac
    fi
    case $option in
        --stable|--testing|--latest) mode=${option#--} ;;
        --beta) mode=testing ;;
        --channel=stable|--channel=testing|--channel=latest)
            mode=${option#*=}
            [[ -n $action ]] || action=--set-channel ;;
        *) return 2 ;;
    esac
    if [[ ! -x $release_channel || ${FURROS_KEEP_UPDATE_CHANNEL:-} == 1 ]]; then
        printf '%s\n' 'FurrOS: channel selection is unavailable for this installation or migration.' >&2
        return 1
    fi
    channel_args=("$mode")
    channel_action=$action
}

update_select_channel() {
    local base=$1
    (( ${#channel_args[@]} == 1 )) || return 2
    update_acquire || return
    update_root "$release_channel" "$base" apply "${channel_args[@]}" || return
    "$release_channel" "$base" show
}

update_channel_help() {
    case ${LANGUAGE:-${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}} in
        ru*) printf '%s\n' \
          '  --stable    Только стабильные выпуски FurrOS' \
          '  --testing   Только тестовые выпуски, включая беты и RC' \
          '  --latest    Самый новый проверенный выпуск из обоих каналов' \
          '  --channel   Показать выбранный канал' \
          '  --channel stable|testing|latest   Сменить канал без установки пакетов' \
          '  --check --testing   Проверить другой канал без сохранения выбора' \
          'Выбор при обновлении сохраняется после проверки источника. Отката пакетов нет.' ;;
        *) printf '%s\n' \
          '  --stable    Stable FurrOS releases only' \
          '  --testing   Test releases only, including betas and release candidates' \
          '  --latest    Newest verified release across both channels' \
          '  --channel   Show the selected channel' \
          '  --channel stable|testing|latest   Change channel without installing packages' \
          '  --check --testing   Preview another channel without saving it' \
          'An update saves your choice after source verification. Packages are never downgraded.' ;;
    esac
}

update_root() {
    if (( $(id -u) == 0 )); then "$@"; else sudo "$@"; fi
}

update_center_user() {
    local user=${PKEXEC_UID:-}
    [[ $user =~ ^[1-9][0-9]*$ && -d /run/user/$user ]] || {
        printf '%s\n' 'FurrOS: the desktop user session is unavailable.' >&2
        return 1
    }
    local login
    login=$(getent passwd "$user") || return
    login=${login%%:*}
    runuser -u "$login" -- env "XDG_RUNTIME_DIR=/run/user/$user" \
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$user/bus" "$@"
}

update_status() {
    "$update_journal" status
}

update_acquire() {
    update_root "$update_journal" init || return
    if [[ -n ${FURROS_UPDATE_FD:-} ]]; then
        # The migration launcher already owns this same directory lock. Verify
        # the descriptor and take flock again, even for an inherited handle.
        [[ $FURROS_UPDATE_FD =~ ^[0-9]{1,6}$ && /proc/self/fd/$FURROS_UPDATE_FD -ef $update_lock ]] || return 1
        update_lock_fd=$FURROS_UPDATE_FD
        unset FURROS_UPDATE_FD
    else
        exec {update_lock_fd}<"$update_lock" || return
    fi
    if ! flock -n "$update_lock_fd"; then
        printf '%s\n' 'FurrOS: another system update is in progress.' >&2
        return 1
    fi
}

update_acknowledge() {
    update_acquire && update_root "$update_journal" acknowledge
}

update_start() {
    update_acquire || return
    # Keep the repository selection fixed through the last package transaction.
    # Only the channel helper receives this read-only descriptor on stdin.
    exec {update_channel_fd}</run/furros-release-channel.lock || return
    if ! flock -n "$update_channel_fd"; then
        printf '%s\n' 'FurrOS: a release channel change is in progress.' >&2
        return 1
    fi
    update_id="$(date -u +%s)-$$"
    update_root "$update_journal" begin "$update_id" "$1" || return
    trap 'update_finish "$?"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
}

update_finish() {
    local status=$1
    trap - EXIT INT TERM
    if ! update_root "$update_journal" finish "$update_id" "$status"; then
        printf '%s\n' 'FurrOS: could not finalize the update journal.' >&2
        if (( status == 0 )); then status=1; fi
    fi
    exit "$status"
}

update_stage() {
    update_root "$update_journal" stage "$update_id" "$@" || exit 1
}

update_space() {
    local path available minimum
    for path in / /boot /boot/efi /efi; do
        [[ -d $path ]] || continue
        if [[ $path != / ]] && ! mountpoint -q "$path"; then continue; fi
        available=$(df -B1 --output=avail -- "$path") || return
        available=${available##*$'\n'}
        # A small preflight floor. The package manager also checks transaction space.
        minimum=$((64 * 1024 * 1024))
        if [[ $path == / ]]; then minimum=$((256 * 1024 * 1024)); fi
        if [[ ! $available =~ ^[[:space:]]*[0-9]+$ ]] || (( available < minimum )); then
            printf 'FurrOS: insufficient free space on %s.\n' "$path" >&2
            return 1
        fi
    done
}

update_snapshot() {
    local snapshot
    if [[ -s /etc/snapper/configs/root ]] && command -v snapper >/dev/null &&
            [[ $(findmnt -rn -o FSTYPE --target /) == btrfs ]]; then
        snapshot=$(update_root snapper --no-dbus -c root create --print-number -c number -d "FurrOS update $update_id") || return
        if [[ ! $snapshot =~ ^[1-9][0-9]*$ ]] ||
                ! update_root test -d "/.snapshots/$snapshot/snapshot"; then
            printf '%s\n' 'FurrOS: could not verify the root snapshot.' >&2
            return 1
        fi
        printf 'FurrOS: root snapshot %s. Separate boot filesystems are outside this snapshot.\n' "$snapshot"
        update_stage snapshot "$snapshot"
    else
        printf '%s\n' 'FurrOS: no verified rollback snapshot is available.' >&2
        update_stage snapshot unavailable
    fi
}

update_kernel_state() {
    local base=$1 dir marker package version initrd
    for dir in /usr/lib/modules/*; do
        [[ -d $dir ]] || continue
        if [[ $base == arch ]]; then
            [[ -f $dir/pkgbase ]] || continue
            IFS= read -r package < "$dir/pkgbase" || continue
            [[ $package =~ ^[a-zA-Z0-9@._+-]+$ ]] || return 1
            version=$(pacman -Q "$package" 2>/dev/null) || continue
            pacman -Ql "$package" | grep -Fx -- "$package $dir/pkgbase" >/dev/null || continue
            marker="$dir/vmlinuz"
            initrd="/boot/initramfs-$package.img"
        else
            package=${dir##*/}
            version=$(dpkg-query -W -f='${db:Status-Status} ${Version}' "linux-image-$package" 2>/dev/null) ||
                version=$(dpkg-query -W -f='${db:Status-Status} ${Version}' "linux-image-unsigned-$package" 2>/dev/null) || continue
            [[ $version == 'installed '* ]] || continue
            marker="/boot/vmlinuz-$package"
            initrd="/boot/initrd.img-$package"
        fi
        printf '%s\t%s\t%s\t%s\n' "${dir##*/}" "$package" "$version" "$(stat -Lc '%s:%y:%i' -- "$marker" "$initrd" 2>/dev/null | paste -sd ',' -)"
    done
}

# A missing modules tree vanishes from the filesystem scan. Check the package
# database after the transaction so a repair can still start on a damaged tree.
update_arch_kernel_inventory() {
    local installed package found count
    if ! installed=$(pacman -Qq) || [[ -z $installed ]]; then
        printf '%s\n' 'FurrOS: cannot read the installed kernel package list.' >&2
        return 1
    fi
    for package in linux linux-zen linux-lts linux-cachyos; do
        [[ $'\n'$installed$'\n' == *$'\n'"$package"$'\n'* ]] || continue
        count=0
        while IFS=$'\t' read -r _ found _; do
            if [[ $found == "$package" ]]; then (( count += 1 )); fi
        done <<< "$1"
        if (( count != 1 )); then
            printf 'FurrOS: expected one kernel modules tree for %s, found %d. Check pacman -Qk %s.\n' \
                "$package" "$count" "$package" >&2
            return 1
        fi
    done
    return 0
}

update_boot_tools_state() {
    local base=$1 package
    if [[ $base == arch ]]; then
        for package in furrboot limine grub mkinitcpio dracut dkms nvidia nvidia-open \
                nvidia-dkms nvidia-open-dkms nvidia-580xx-dkms; do
            pacman -Q "$package" 2>/dev/null || true
        done
    else
        { dpkg-query -W -f='${db:Status-Status} ${Package} ${Version}\n' \
            furrboot 'grub-*' 'initramfs-tools*' dkms 'nvidia-dkms-*' 2>/dev/null || true; } |
            awk '$1=="installed" {print}'
    fi
}

# An installed FurrBoot package is also present on GRUB systems. Its hook
# intentionally returns success without doing anything in that case.
update_grub_entry() {
    awk -v kernel="vmlinuz-$1" -v initrd="initramfs-$1.img" '
        $1 == "menuentry" { in_entry = 1; match_kernel = 0; next }
        $1 == "}" { in_entry = match_kernel = 0; next }
        in_entry && ($1 == "linux" || $1 == "linuxefi") {
            sub(/^.*\//, "", $2)
            match_kernel = ($2 == kernel)
        }
        in_entry && match_kernel && ($1 == "initrd" || $1 == "initrdefi") {
            for (i = 2; i <= NF; i++) {
                if ($i ~ /^#/) break
                sub(/^.*\//, "", $i)
                if ($i == initrd) found = 1
            }
        }
        END { exit !found }
    '
}

update_arch_grub() {
    # The Arch installer always leaves a GRUB fallback on UEFI. Leave BIOS
    # (Limine), Ubuntu and custom configurations to their own boot tooling.
    [[ -d /sys/firmware/efi && -f /etc/default/grub ]] || return 0
    grep -Fxq 'GRUB_DISTRIBUTOR="FurrOS"' /etc/default/grub || return 0
    local bits kind image path esp="" menu package
    IFS= read -r bits < /sys/firmware/efi/fw_platform_size || bits=""
    case "$bits" in
        32) kind=--is-i386-efi; image=grubia32.efi ;;
        64) kind=--is-x86_64-efi; image=grubx64.efi ;;
        *) printf '%s\n' 'FurrOS: cannot identify the EFI firmware width.' >&2; return 1 ;;
    esac
    for path in /boot/efi /efi /boot; do
        if findmnt -rn -o FSTYPE --mountpoint "$path" | grep -Fx vfat >/dev/null; then
            esp=$path
            break
        fi
    done
    if [[ -z $esp ]] || ! update_root grub-file "$kind" "$esp/EFI/FurrOS/$image"; then
        printf 'FurrOS: missing or incompatible EFI/FurrOS/%s on the mounted ESP.\n' "$image" >&2
        return 1
    fi
    if ! update_root grub-script-check /boot/grub/grub.cfg ||
            ! menu=$(update_root cat /boot/grub/grub.cfg) || [[ -z $menu ]]; then
        printf '%s\n' 'FurrOS: missing or invalid /boot/grub/grub.cfg.' >&2
        return 1
    fi
    while IFS=$'\t' read -r _ package _; do
        case "$package" in
            linux|linux-lts|linux-zen|linux-cachyos)
                if ! update_grub_entry "$package" <<< "$menu"; then
                    printf 'FurrOS: no matching GRUB kernel and initramfs entry for %s.\n' "$package" >&2
                    return 1
                fi ;;
        esac
    done <<< "$1"
    return 0
}

update_postflight() {
    local base=$1 before=$2 tools_before=$3 after row kernel package image initrd listing changed=0 force=0
    local mode=${4:-upgrade} tools_after dkms_expected=0
    if [[ $mode == upgrade ]]; then update_stage boot-check-start || return; fi
    after=$(update_kernel_state "$base") || return
    if [[ $base == arch ]]; then update_arch_kernel_inventory "$after" || return; fi
    tools_after=$(update_boot_tools_state "$base") || return
    if [[ $tools_after != "$tools_before" ]]; then force=1; fi
    if [[ $base == arch ]] && grep -Eq '^nvidia(-open|-580xx)?-dkms ' <<< "$tools_after"; then
        dkms_expected=1
        if ! command -v dkms >/dev/null; then
            printf '%s\n' 'FurrOS: NVIDIA DKMS is installed but the DKMS command is missing.' >&2
            return 1
        fi
    fi
    if [[ -z $after ]]; then
        printf '%s\n' 'FurrOS: no installed bootable kernel could be found after updating.' >&2
        return 1
    fi
    while IFS= read -r row; do
        [[ -n $row ]] || continue
        IFS=$'\t' read -r kernel package _ <<< "$row"
        image="/boot/vmlinuz-$package"
        initrd="/boot/initramfs-$package.img"
        if [[ $base == ubuntu ]]; then initrd="/boot/initrd.img-$kernel"; fi
        if [[ ! -s $image || ! -s $initrd ]] ||
                { [[ $base == arch ]] && ! cmp -s "/usr/lib/modules/$kernel/vmlinuz" "$image"; }; then
            printf 'FurrOS: boot image or initramfs for %s is missing or inconsistent.\n' "$kernel" >&2
            return 1
        fi
        # A failed post-transaction hook can leave the old image and timestamps intact.
        if (( force )) || [[ $'\n'$before$'\n' != *$'\n'"$row"$'\n'* ]]; then
            changed=1
        elif [[ $base != arch && $mode != verify ]]; then
            continue
        fi
        if [[ $mode == upgrade ]]; then update_stage initramfs "$kernel" || return; fi
        if [[ $base == arch ]]; then
            listing=$(update_root lsinitcpio -l "$initrd") || return
        else
            listing=$(update_root lsinitramfs "$initrd") || return
        fi
        if ! grep -F -- "lib/modules/$kernel/" <<< "$listing" >/dev/null; then
            printf 'FurrOS: initramfs %s has no modules for %s.\n' "$initrd" "$kernel" >&2
            return 1
        fi
        if command -v dkms >/dev/null; then
            if [[ $mode == upgrade ]]; then update_stage dkms "$kernel" || return; fi
            update_dkms "$kernel" "$dkms_expected" || return
        fi
    done <<< "$after"
    if [[ $base == arch || $changed == 1 || $force == 1 ]] && command -v furrboot-update >/dev/null; then
        if [[ $mode == upgrade ]]; then update_stage furrboot || return; fi
        if [[ $mode == verify || $changed == 0 ]]; then
            update_root furrboot-update --dry-run >/dev/null || return
        else
            update_root furrboot-update || return
        fi
    fi
    if [[ $base == arch ]]; then update_arch_grub "$after" || return; fi
    if [[ $mode == upgrade ]]; then update_stage boot-check "$changed" || return; fi
    return 0
}

update_dkms() {
    local kernel=$1 current all module entry status vermagic driver expected
    all=$(dkms status) || return
    if [[ ${2:-0} == 1 ]] && ! grep -Eq '^nvidia/[^,]+, .*: installed' <<< "$all"; then
        printf 'FurrOS: NVIDIA DKMS did not install a module for %s.\n' "$kernel" >&2
        return 1
    fi
    if [[ $all != *": installed"* ]]; then
        if [[ $all == *": built"* || $all == *": added"* || $all == *": broken"* ]]; then
            printf 'FurrOS: no registered DKMS module is installed for %s.\n' "$kernel" >&2
            return 1
        fi
        return 0
    fi
    if [[ ! -s /usr/lib/modules/$kernel/build/Makefile ]]; then
        printf 'FurrOS: missing kernel headers for %s.\n' "$kernel" >&2
        return 1
    fi
    current=$(dkms status -k "$kernel") || return
    while IFS= read -r entry; do
        [[ $entry == *": installed"* ]] || continue
        module=${entry%%,*}
        module=${module%%/*}
        [[ $module =~ ^[a-zA-Z0-9_.+-]+$ ]] || return 1
        # Only require modules which were installed for at least one kernel.
        status=$(awk -v prefix="$module/" 'index($0,prefix)==1 && /: installed/ {print}' <<< "$current")
        if [[ $status != *": installed"* ]]; then
            printf 'FurrOS: DKMS module %s is missing for %s.\n' "$module" "$kernel" >&2
            return 1
        fi
        if [[ $module == nvidia* ]]; then
            local component
            expected=${status%%,*}
            expected=${expected#*/}
            for component in nvidia nvidia_modeset nvidia_uvm nvidia_drm; do
                vermagic=$(modinfo -k "$kernel" -F vermagic "$component") || return
                driver=$(modinfo -k "$kernel" -F version "$component") || return
                if [[ ${vermagic%% *} != "$kernel" ||
                      ( $component == nvidia && -z $driver ) ||
                      ( -n $driver && $driver != "$expected" ) ]]; then
                    printf 'FurrOS: %s could not be verified for %s.\n' "$component" "$kernel" >&2
                    return 1
                fi
            done
        fi
    done <<< "$all"
}
