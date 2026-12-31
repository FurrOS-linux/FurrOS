#!/usr/bin/env bash
# Called only by the Rust installer. No passwords or disk recipes cross this interface.
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C DEBIAN_FRONTEND=noninteractive
root=/mnt/furros
phase=${1:?}
shift
desktop_source() {
    local target=$1 desktop=$2
    case "$desktop" in
        cosmic|niri)
            local path="$target/usr/share/furros/apt/$desktop"
            install -m644 "$path/pin" "$target/etc/apt/preferences.d/furros-$desktop"
            install -m644 "$path/source.list" "$target/etc/apt/sources.list.d/furros-$desktop.list"
            ;;
    esac
}
split_apps() {
    debs=() apps=() remove_firefox=0 enable_snapper=0
    for item in "$@"; do
        case "$item" in
            fp:*) apps+=("${item#fp:}");;
            no-firefox) remove_firefox=1;;
            enable-snapper) enable_snapper=1;;
            *) debs+=("$item");;
        esac
    done
}
fetch_with_fallback() {
    local sources=$1
    shift
    apt_opts+=(-o "Dir::Etc::sourcelist=$sources")
    fetch_debs() {
        apt-get "${apt_opts[@]}" -o APT::Update::Error-Mode=any update &&
            apt-get "${apt_opts[@]}" -y --download-only --no-remove install "$@"
    }
    if ! fetch_debs "$@"; then
        # A mirror may still serve a signed index after dropping a package.
        # Refresh the indexes as well as retrying the download. Leave third
        # party entries and all apt signature checks in place.
        echo 'Retrying the Ubuntu package download with alternate archives.' >&2
        sed -E -i '
            /^deb https?:\/\/[^ ]+ resolute-security /s|https?://[^ ]+|https://security.ubuntu.com/ubuntu|
            /^deb https?:\/\/[^ ]+ resolute(-updates|-backports)? /s|https?://[^ ]+|https://archive.ubuntu.com/ubuntu|
        ' "$sources"
        fetch_debs "$@" || return 1
    fi
}
if [[ $phase == fetch ]]; then
    session=$1
    shift
    split_apps "$@"
    # Flatpaks are installed by furros-apps.service on the first online boot.
    # Probing Flathub here would block an otherwise fully offline Xfce install.
    set -- "${debs[@]}"
    (( $# )) || exit 0
    # Keep a cancelled attempt from changing the live session's APT sources.
    temp=$(mktemp -d)
    trap 'rm -rf -- "$temp"' EXIT
    chmod 755 "$temp"
    mkdir "$temp/etc"
    cp -a /etc/apt "$temp/etc/"
    ln -s /usr "$temp/usr"
    desktop_source "$temp" "$session"
    # Plasma Discover and apt timers may refresh the Live lists mid-install.
    install -d -m755 /var/cache/furros-apt /var/cache/furros-apt/{lists,archives}
    install -d -m700 -o _apt -g root /var/cache/furros-apt/{lists,archives}/partial
    apt_opts=(-o Dir::State::lists=/var/cache/furros-apt/lists -o Dir::Cache::archives=/var/cache/furros-apt/archives
              -o "Dir::Etc::sourceparts=$temp/etc/apt/sources.list.d" -o "Dir::Etc::preferencesparts=$temp/etc/apt/preferences.d")
    sources=$temp/etc/apt/sources.list
    fetch_with_fallback "$sources" "$@"
    install -m644 "$sources" /var/cache/furros-apt/sources.list
    exit 0
fi
mountpoint -q "$root"
esp=$1
shift
[[ $esp == /boot/efi || $esp == /boot ]]
mountpoint -q "$root$esp"
inside() { chroot "$root" "$@"; }
# The caller creates a private mount namespace for each invocation.
for dir in dev proc sys; do
    mkdir -p "$root/$dir"
    mount --rbind "/$dir" "$root/$dir"
    mount --make-rslave "$root/$dir"
done
mkdir -p "$root/run"
mount -t tmpfs tmpfs "$root/run"
cd "$root"
if [[ $phase == configure ]]; then
    raw=$1 host=$2 zone=$3 locale=$4 desktop=$5 swap=$6 size=$7 wall=$8 lang=$9
    layouts=${10} toggle=${11}
    shift 11
    rm -f etc/sudoers.d/00-furros-live etc/polkit-1/rules.d/49-furros-live.rules \
        etc/systemd/system/multi-user.target.wants/furros-liveuser.service \
        etc/systemd/system/furros-liveuser.service usr/local/bin/furros-liveuser \
        usr/share/applications/furros-installer.desktop usr/local/bin/furros-installer \
        usr/share/furros/ubuntu-live etc/casper.conf etc/sddm.conf.d/furros.conf \
        etc/sddm.conf etc/sddm.conf.d/99-furros-live-safe.conf usr/share/xsessions/furros-safe.desktop
    rm -rf usr/lib/furros/installer
    : > etc/machine-id
    rm -f var/lib/dbus/machine-id etc/ssh/ssh_host_* etc/resolv.conf
    ln -s /etc/machine-id var/lib/dbus/machine-id
    ln -s /run/systemd/resolve/stub-resolv.conf etc/resolv.conf
    printf '%s\n' "$host" > etc/hostname
    printf '127.0.0.1 localhost\n127.0.1.1 %s\n::1 localhost ip6-localhost\n' "$host" > etc/hosts
    ln -sf "/usr/share/zoneinfo/$zone" etc/localtime
    printf '%s\n' "$zone" > etc/timezone
    printf 'LANG=%s\n' "$locale" > etc/default/locale
    [[ etc/default/locale -ef etc/locale.conf ]] || cp etc/default/locale etc/locale.conf
    echo FURROS_CONFIG_LOCALE
    inside locale-gen "$locale"
    mapfile -t keys < <(tr , '\n' <<< "$layouts")
    codes=() variants=()
    for key in "${keys[@]}"; do
        codes+=("${key%%(*}")
        variant=''
        if [[ $key == *'('* ]]; then variant=${key#*(}; variant=${variant%)}; fi
        variants+=("$variant")
    done
    (IFS=,; printf 'XKBLAYOUT="%s"\nXKBVARIANT="%s"\nXKBOPTIONS="%s"\n' "${codes[*]}" "${variants[*]}" "$toggle") > etc/default/keyboard
    mkdir -p etc/furros etc/kernel etc/skel/.config/furros
    printf 'UI_LANG=%s\nDESKTOP=%s\n' "$lang" "$desktop" > etc/furros/settings.conf
    if [[ -d usr/share/furros/skel/$desktop ]]; then cp -a "usr/share/furros/skel/$desktop/." etc/skel/; fi
    kb=$(IFS=,; echo "${codes[*]}")
    var=$(IFS=,; echo "${variants[*]}")
    printf 'LAYOUTS=%s\nVARIANTS=%s\nTOGGLE=%s\n' "$kb" "$var" "$toggle" > etc/furros/keyboard.conf
    case "$desktop" in
        hyprland|sway|niri)
            if [[ $desktop == niri ]] && compgen -G '/dev/dri/renderD*' >/dev/null; then
                # Niri rejects software EGL. Keep the guest's accelerated driver.
                :
            elif virt=$(systemd-detect-virt --vm); then
                printf '%s\n' "$virt" > etc/furros/vm-software-gl
            fi
            ;;
    esac
    case "$desktop" in
        hyprland)
            conf=etc/skel/.config/hypr/hyprland.conf
            printf '\ninput {\n    kb_layout = %s\n' "$kb" >> "$conf"
            if [[ -n ${var//,/} ]]; then printf '    kb_variant = %s\n' "$var" >> "$conf"; fi
            printf '    kb_options = %s\n}\n' "$toggle" >> "$conf"
            if [[ $toggle == grp:win_space_toggle ]]; then sed -i '/^bind = SUPER, Space,/d' "$conf"; fi
            ;;
        sway)
            {
                printf 'input type:keyboard {\n    xkb_layout "%s"\n' "$kb"
                if [[ -n ${var//,/} ]]; then printf '    xkb_variant "%s"\n' "$var"; fi
                printf '    xkb_options "%s"\n}\n' "$toggle"
            } > etc/skel/.config/furros/keyboard-sway.conf
            if [[ $toggle == grp:win_space_toggle ]]; then sed -i '/^bindsym [$]mod+space /d' etc/skel/.config/sway/config; fi
            ;;
        niri)
            conf=etc/skel/.config/niri/config.kdl
            # Niri's systemd session also runs the XDG autostart entries.
            sed -i '/^spawn-at-startup "furros-firstrun"$/d' "$conf"
            if [[ -x usr/libexec/polkit-mate-authentication-agent-1 && -f etc/xdg/autostart/polkit-mate-authentication-agent-1.desktop ]]; then
                sed -i '/polkit-gnome-authentication-agent-1/d' "$conf"
            fi
            # VMSVGA needs hardware EGL for Niri itself, but GL clients
            # such as Alacritty render black unless launched with Mesa software GL.
            if [[ $(systemd-detect-virt --vm || :) == oracle ]]; then
                printf '\nenvironment {\n    LIBGL_ALWAYS_SOFTWARE "1"\n}\n' >> "$conf"
            fi
            # Use the same user units as graphical-session.target. Direct
            # spawns can create two bars and race for the notification bus.
            sed -i -E 's/^spawn-at-startup "(waybar|mako)"$/spawn-at-startup "systemctl" "--user" "--no-block" "start" "\1.service"/' "$conf"
            sed -i -e "s/layout \"us,ru\"/layout \"$kb\"/" -e "s/options \"grp:alt_shift_toggle\"/options \"$toggle\"/" "$conf"
            if [[ -n ${var//,/} ]]; then sed -i "/^            layout /a\\            variant \"$var\"" "$conf"; fi
            if [[ $toggle == grp:win_space_toggle ]]; then sed -i '/Mod+Space /d' "$conf"; fi
            ;;
    esac
    if [[ -n $wall && -f usr/share/backgrounds/furros/$wall ]]; then
        ln -sfn -- "$wall" usr/share/backgrounds/furros/current.png
    fi
    : > etc/fstab
    for mp in / /home /var/log /var/cache/apt/archives /.snapshots /swap /boot /boot/efi; do
        path=$root${mp%/}
        mountpoint -q "$path" || continue
        uuid=$(findmnt -rn -o UUID --mountpoint "$path")
        fs=$(findmnt -rn -o FSTYPE --mountpoint "$path")
        [[ -n $uuid ]]
        opts=defaults
        case "$fs" in
            btrfs) sub=$(findmnt -rn -o FSROOT --mountpoint "$path")
                   opts="noatime,compress=zstd:1,subvol=${sub#/}" ;;
            vfat) opts=umask=0077 ;;
            ext4) opts=noatime ;;
            *) exit 1 ;;
        esac
        printf 'UUID=%s %s %s %s 0 0\n' "$uuid" "$mp" "$fs" "$opts" >> etc/fstab
        if [[ $mp == / ]]; then
            printf 'root=UUID=%s rw quiet splash\n' "$uuid" > etc/kernel/cmdline
        fi
    done
    [[ -s etc/kernel/cmdline && -s etc/fstab ]]
    if [[ $(findmnt -rn -o SOURCE --mountpoint "$root") == /dev/mapper/cryptroot* ]]; then
        printf 'cryptroot UUID=%s none luks,initramfs\n' "$(cryptsetup luksUUID "$raw")" > etc/crypttab
    fi
    if [[ $swap != zram ]]; then rm -f etc/systemd/zram-generator.conf; fi
    if [[ $swap == file ]]; then
        if mountpoint -q "$root/swap"; then
            btrfs filesystem mkswapfile --size "${size}M" swap/swapfile
            file=/swap/swapfile
        else
            file=/swapfile
            (umask 077; dd if=/dev/zero of=swapfile bs=1M count="$size" status=none)
            mkswap swapfile
        fi
        printf '%s none swap defaults 0 0\n' "$file" >> etc/fstab
    fi
    printf '#!/bin/sh\nexit 101\n' > usr/sbin/policy-rc.d
    chmod 755 usr/sbin/policy-rc.d
    split_apps "$@"
    if (( ${#apps[@]} )); then
        install -d -m755 var/lib/furros
        printf '%s\n' "${apps[@]}" > var/lib/furros/flatpak-queue
        inside systemctl enable furros-apps.service
    fi
    echo FURROS_CONFIG_DEBS
    if (( remove_firefox )); then
        inside apt-get -y --no-download purge firefox firefox-l10n-ru firefox-l10n-pl firefox-l10n-es-es firefox-l10n-de
    fi
    set -- "${debs[@]}"
    if (( $# )); then
        desktop_source "$root" "$desktop"
        install -m644 /var/cache/furros-apt/sources.list etc/apt/sources.list
        cp -a /var/cache/furros-apt/lists/. var/lib/apt/lists/
        mount --bind /var/cache/furros-apt/archives var/cache/apt/archives
        # Keep the FurrOS policy files when a desktop ships a different default.
        inside apt-get -o Dpkg::Options::=--force-confold -y --no-download --no-remove install "$@"
        umount var/cache/apt/archives
    fi
    # The X11 LightDM locker crashes under Plasma Wayland and GNOME.
    if [[ -f etc/xdg/autostart/light-locker.desktop ]]; then
        sed -i '/^OnlyShowIn=/d; /^\[Desktop Entry\]$/a OnlyShowIn=XFCE;' etc/xdg/autostart/light-locker.desktop
    fi
    echo FURROS_CONFIG_SYSTEM
    inside apt-get -y --no-download purge casper
    rm -f usr/sbin/policy-rc.d
    if (( enable_snapper )) && mountpoint -q "$root/.snapshots"; then
        install -Dm640 usr/share/snapper/config-templates/default etc/snapper/configs/root
        printf 'SNAPPER_CONFIGS="root"\n' > etc/default/snapper
        inside snapper --no-dbus -c root set-config TIMELINE_LIMIT_HOURLY=5 TIMELINE_LIMIT_DAILY=7 \
            TIMELINE_LIMIT_WEEKLY=2 TIMELINE_LIMIT_MONTHLY=0 TIMELINE_LIMIT_YEARLY=0 \
            NUMBER_LIMIT=10 NUMBER_LIMIT_IMPORTANT=5 ALLOW_GROUPS=sudo SYNC_ACL=yes
        inside systemctl enable snapper-timeline.timer snapper-cleanup.timer
    fi
    # Configure the new system without applying any rules to the Live kernel.
    # Existing installations keep their own policy during package updates.
    test -x usr/sbin/ufw
    sed -i 's/^ENABLED=.*/ENABLED=yes/' etc/ufw/ufw.conf
    grep -qx ENABLED=yes etc/ufw/ufw.conf
    inside systemctl enable ufw.service
    inside /usr/local/bin/furros-brand
    echo FURROS_CONFIG_BOOT
    inside update-initramfs -u -k all
    exit 0
fi
[[ $phase == boot ]]
session=$1 user=$2 auto=$3 disk=$4 mode=$5
if [[ $session == console ]]; then
    inside systemctl set-default multi-user.target
elif [[ $session == gnome ]]; then
    # GNOME Shell requires a GDM-managed login for screen locking.
    test -x usr/sbin/gdm3
    test -s usr/share/wayland-sessions/gnome.desktop
    printf '/usr/sbin/gdm3\n' > etc/X11/default-display-manager
    inside systemctl disable sddm.service
    inside systemctl enable --force gdm.service
    inside systemctl is-enabled gdm.service
    install -d -m755 etc/gdm3 var/lib/AccountsService/users
    printf '[User]\nSession=gnome\nXSession=gnome\nSystemAccount=false\n' > "var/lib/AccountsService/users/$user"
    chmod 600 "var/lib/AccountsService/users/$user"
    if [[ $auto == yes ]]; then
        sed -i '/^AutomaticLoginEnable[[:space:]]*=/d; /^AutomaticLogin[[:space:]]*=/d' etc/gdm3/custom.conf
        grep -qx '\[daemon\]' etc/gdm3/custom.conf
        sed -i "/^\[daemon\]$/a AutomaticLoginEnable=true\nAutomaticLogin=$user" etc/gdm3/custom.conf
    fi
else
    # Third-party desktops can install their own greeter. Retain the FurrOS SDDM theme.
    printf '/usr/bin/sddm\n' > etc/X11/default-display-manager
    inside systemctl enable --force sddm.service
    [[ -f usr/share/xsessions/$session.desktop || -f usr/share/wayland-sessions/$session.desktop ]]
    printf '[Theme]\nCurrent=furros\n' > etc/sddm.conf.d/furros.conf
    if [[ $session == niri ]] && ! compgen -G '/dev/dri/renderD*' >/dev/null; then
        echo 'Niri requires a render device. Keeping the session chooser available for Xfce.' >&2
        auto=no
    fi
    if [[ $auto == yes ]]; then
        printf '[Autologin]\nUser=%s\nSession=%s.desktop\nRelogin=false\n' "$user" "$session" >> etc/sddm.conf.d/furros.conf
    fi
fi
install_efi_menu() {
    local primary="$root$esp/EFI/FurrOS/furrboot.efi" fallback="$root$esp/EFI/BOOT/BOOTX64.EFI"
    local retry=0
    if ! inside furrboot-install --esp "$esp"; then
        [[ $mode == whole ]] || return 1
        inside furrboot-install --esp "$esp" --no-nvram || return 1
        retry=1
    fi
    test -s "$primary" || return 1
    grep -qs '^linux ' "$root$esp"/loader/entries/*.conf || return 1
    if [[ $mode == whole ]]; then
        cmp -s "$primary" "$fallback" || return 1
        if (( retry )); then
            echo '@@W FurrBoot: firmware entry unavailable. Use EFI/BOOT/BOOTX64.EFI on the installation disk.' >&2
        fi
    fi
}
if [[ -d /sys/firmware/efi ]]; then
    install_efi_menu
    printf '%s\n' "$esp" > etc/furros/furrboot-esp
else
    [[ $mode == whole && -b $disk ]]
    mkdir -p boot/grub/themes etc/default/grub.d
    cp -aT usr/share/grub/themes/furros boot/grub/themes/furros
    printf '%s\n' 'GRUB_THEME=/boot/grub/themes/furros/theme.txt' 'GRUB_DISABLE_OS_PROBER=true' > etc/default/grub.d/99-furros.cfg
    inside grub-install --target=i386-pc "$disk"
    inside update-grub
    test -s boot/grub/grub.cfg
fi
test ! -e etc/sudoers.d/00-furros-live
test ! -e etc/polkit-1/rules.d/49-furros-live.rules
audit=$(inside dpkg --audit)
[[ -z $audit ]] || { echo "$audit" >&2; exit 1; }
sync
