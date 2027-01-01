#!/usr/bin/env bash
# Local images use a one-build package key. Release keys are always explicit.
# Usage: sudo bash tools/build.sh <source-dir> <new-output-dir>
set -euo pipefail
export LC_ALL=C TZ=UTC PYTHONDONTWRITEBYTECODE=1
SRC=$(realpath "${1:-$(dirname "$0")/..}")
OUT=$(realpath -m "${2:-./out}")
BUILD_VERSION=${FURROS_BUILD_VERSION:-$(tr -d '\r' < "$SRC/VERSION")}
REPOSITORY_VERSION=${FURROS_REPOSITORY_VERSION:-$BUILD_VERSION}
ISO_EDITION=${FURROS_ISO_EDITION:-lite}
STAGE_PACKAGES=${FURROS_STAGE_PACKAGES:-0}
case "$STAGE_PACKAGES" in
    0|1) ;;
    *) echo 'FURROS_STAGE_PACKAGES must be 0 or 1.' >&2; exit 1 ;;
esac
case "$ISO_EDITION" in
    lite|offline) ;;
    *) echo 'Use lite or offline for FURROS_ISO_EDITION.' >&2; exit 1 ;;
esac
if [[ ! $BUILD_VERSION =~ ^[0-9]+(\.[0-9]+)+([+-][A-Za-z0-9]+([.+-][A-Za-z0-9]+)*)?$ ]]; then
    echo 'Invalid FurrOS build version.' >&2
    exit 1
fi
if [[ -n ${FURROS_REPO_PUBLIC_KEY:-} && -n ${FURROS_SIGNED_REPO_DIR:-} ]]; then
    echo 'Choose either package preparation or a signed repository to bundle.' >&2
    exit 1
fi
if [[ -n ${FURROS_REPO_PUBLIC_KEY:-}${FURROS_SIGNED_REPO_DIR:-} && -z ${FURROS_REPO_SIGNER:-} ]]; then
    echo 'Set FURROS_REPO_SIGNER to the independently known package-signing fingerprint.' >&2
    exit 1
fi
if [[ -n ${FURROS_REPO_SIGNER:-} && ! $REPOSITORY_VERSION =~ ^[a-zA-Z0-9][a-zA-Z0-9._-]{0,62}$ ]]; then
    echo 'Invalid FURROS_REPOSITORY_VERSION for a signed repository.' >&2
    exit 1
fi
if [[ $REPOSITORY_VERSION != "$BUILD_VERSION" && -z ${FURROS_SIGNED_REPO_DIR:-} ]]; then
    echo 'Set a different FURROS_REPOSITORY_VERSION only when reusing an existing signed repository for QA.' >&2
    exit 1
fi
if [[ -n ${FURROS_FURRBOOT_EFI:-} && -n ${FURROS_SIGNED_REPO_DIR:-} ]]; then
    echo 'Use FURROS_FURRBOOT_EFI when building a package repository. For a signed repository, include the signed FurrBoot package in that repository.' >&2
    exit 1
fi
# A disposable signer is local to the package build subshell below.
repo_signer=${FURROS_REPO_SIGNER:-}
local_repo=0
if [[ $STAGE_PACKAGES == 0 && -z ${FURROS_REPO_SIGNER:-} ]]; then
    # Never turn a partially configured release into a locally trusted ISO.
    if [[ -n ${FURROS_REPO_SIGNING_HOME:-}${FURROS_REPO_URL:-}${FURROS_REPO_MIRRORS:-} ||
          -n ${FURROS_ISO_SIGNER:-}${FURROS_ISO_SIGNING_HOME:-}${FURROS_PREVIOUS_REPO_DIR:-} ||
          ${FURROS_REPO_OFFLINE:-1} != 1 ]]; then
        echo 'Set FURROS_REPO_SIGNER for a release or unset the release settings for a local build.' >&2
        exit 1
    fi
    local_repo=1
    if [[ -z ${FURROS_BUILD_USER:-} ]]; then
        if id -u builder >/dev/null 2>&1; then
            export FURROS_BUILD_USER=builder
        elif [[ -n ${SUDO_USER:-} && $SUDO_USER != root ]]; then
            export FURROS_BUILD_USER=$SUDO_USER
        else
            export FURROS_BUILD_USER=nobody
        fi
    fi
    if ! uid=$(id -u -- "$FURROS_BUILD_USER") || [[ $uid == 0 ]]; then
        echo 'Set FURROS_BUILD_USER to an existing non-root account for makepkg.' >&2
        exit 1
    fi
fi
signing_homes=()
if [[ -n ${FURROS_REPO_SIGNER:-} && -z ${FURROS_REPO_PUBLIC_KEY:-}${FURROS_SIGNED_REPO_DIR:-} ]]; then
    signing_homes+=("${FURROS_REPO_SIGNING_HOME:-}")
fi
if [[ -n ${FURROS_ISO_SIGNER:-} && -z ${FURROS_REPO_PUBLIC_KEY:-} ]]; then
    signing_homes+=("${FURROS_ISO_SIGNING_HOME:-}")
fi
for signing_home in "${signing_homes[@]}"; do
    [[ -n $signing_home ]] || continue
    signing_home=$(realpath -e -- "$signing_home")
    case "$signing_home/" in
        "$SRC/"* | "$OUT/"*) echo 'Keep signing key material outside the sources and output.' >&2; exit 1 ;;
    esac
done
if [[ -n $(find "$SRC/profile/airootfs" \( -name private-keys-v1.d -o -name secring.gpg -o -name '*.key' \) -print -quit) ]]; then
    echo 'Found a private-key path in the image overlay.' >&2
    exit 1
fi
# The releng package list only installs GRUB inside the image. The build host
# checks both Live menus before that step, including in package-only builds.
command -v grub-script-check >/dev/null || {
    echo 'Install grub on the build host to check the Live menus.' >&2
    exit 1
}
# x11-dl embeds each optional library directory in its generated Rust code.
# Missing .pc files otherwise silently change the Control Center executable.
for pc in xext gl xcursor xxf86vm xft xinerama xi x11 x11-xcb xmu xrandr xtst xrender xpresent xscrnsaver xt; do
    if ! libdir=$(pkg-config --variable=libdir "$pc") || [[ $libdir != /usr/lib ]]; then
        printf 'Expected /usr/lib from pkg-config for %s. Install the Arch build dependencies in BUILD.md.\n' "$pc" >&2
        exit 1
    fi
done
umask 022
mkdir -p -- "$OUT"
[[ -z $(find "$OUT" -mindepth 1 -maxdepth 1 -print -quit) ]] || { echo 'Choose an empty output directory.' >&2; exit 1; }
WORK=$(mktemp -d /var/tmp/furros-build.XXXXXXXX)
cleanup() {
    local mounts mount
    if ! mounts=$(findmnt -rn -o TARGET); then
        printf 'Cannot check for mounts, keeping %s\n' "$WORK" >&2
        return
    fi
    while IFS= read -r mount; do
        if [[ $mount == "$WORK" || $mount == "$WORK/"* ]]; then
            printf 'Build mounts still active in %s\n' "$WORK" >&2
            return
        fi
    done <<< "$mounts"
    rm -rf --one-file-system -- "$WORK"
}
trap cleanup EXIT
if [[ $STAGE_PACKAGES == 0 && -z ${FURROS_SIGNED_REPO_DIR:-} ]]; then
    export FURROS_CACHYOS_DIR="${FURROS_CACHYOS_DIR:-$SRC/kernel/linux-cachyos}"
    cargo run --quiet --locked --manifest-path "$SRC/tools/rust-tools/Cargo.toml" \
        --target-dir "$WORK/check" --bin cachyos_packages -- "$FURROS_CACHYOS_DIR"
fi
PROFILE=$WORK/profile
AIR=$PROFILE/airootfs

log() { printf '%s\n' "$*"; }

download_arch_packages() {
    local config=$1 database=$2 attempt status
    shift 2
    for attempt in 1 2 3; do
        # The archive can stall temporarily between chunks. Bound the full download
        # while allowing individual transfers to recover past pacman's low-speed cutoff.
        if timeout --signal=INT --kill-after=20s 12m \
            pacman --disable-download-timeout --config "$config" --dbpath "$database" \
                -Syw --noconfirm "$@"; then
            return 0
        else
            status=$?
        fi
        if (( status == 124 || status == 137 )); then
            # This database is private to the build. A killed pacman can leave a lock behind.
            rm -f -- "$database/db.lck"
        fi
        (( attempt < 3 )) || return "$status"
        log "Arch package retrieval failed (exit $status). Retrying with the existing cache (attempt $((attempt + 1))/3)."
        sleep "$((attempt * 2))"
    done
}

if [[ -z ${SOURCE_DATE_EPOCH:-} ]]; then
    SOURCE_DATE_EPOCH=$(git -c "safe.directory=$SRC" -C "$SRC" log -1 --format=%ct 2>/dev/null || date -u +%s)
fi
[[ $SOURCE_DATE_EPOCH =~ ^[0-9]+$ ]] || { echo 'Invalid SOURCE_DATE_EPOCH' >&2; exit 1; }
export SOURCE_DATE_EPOCH

if [[ -n ${FURROS_ARCH_SNAPSHOT_CACHE:-} && -z ${FURROS_ARCH_SNAPSHOT:-} ]]; then
    echo 'Set FURROS_ARCH_SNAPSHOT when using a local Arch snapshot cache.' >&2
    exit 1
fi

log 'Preparing the Arch releng profile'
cp -a /usr/share/archiso/configs/releng "$PROFILE"
sed -i 's/^#\?ParallelDownloads.*/ParallelDownloads = 2/' "$PROFILE/pacman.conf"
if [[ -n ${FURROS_ARCH_SNAPSHOT:-} ]]; then
    [[ $FURROS_ARCH_SNAPSHOT =~ ^[0-9]{4}/[0-9]{2}/[0-9]{2}$ ]] || { echo 'Use YYYY/MM/DD for FURROS_ARCH_SNAPSHOT' >&2; exit 1; }
    archive="https://archive.archlinux.org/repos/$FURROS_ARCH_SNAPSHOT"
    if [[ -n ${FURROS_ARCH_SNAPSHOT_CACHE:-} ]]; then
        # The local cache must match both dated repository databases. Pacman
        # still verifies each package against the database and Arch keyring.
        snapshot=$(realpath -e -- "$FURROS_ARCH_SNAPSHOT_CACHE")
        [[ $snapshot =~ ^/[a-zA-Z0-9._/-]+$ ]] || exit 1
        for repo in core extra; do
            path="$repo/os/x86_64/$repo.db"
            curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
                --max-time 100 --retry 3 "$archive/$path" -o "$WORK/$repo.db"
            cmp -- "$WORK/$repo.db" "$snapshot/$path" || {
                echo "Local $repo does not match the Arch snapshot $FURROS_ARCH_SNAPSHOT." >&2
                exit 1
            }
        done
        archive="file://$snapshot"
    fi
    printf "Server = %s/\$repo/os/\$arch\n" "$archive" > "$WORK/mirrorlist"
    sed -i "s|^[[:space:]]*Include *= */etc/pacman.d/mirrorlist$|Include = $WORK/mirrorlist|" "$PROFILE/pacman.conf"
    expected="$archive/core/os/x86_64"
    [[ $(pacman-conf --config "$PROFILE/pacman.conf" --repo core Server) == "$expected" ]] || {
        echo 'Arch snapshot was not selected by the releng configuration.' >&2
        exit 1
    }
fi

log "Overlay FurrOS files"
cp -RT "$SRC/profile/airootfs" "$AIR"
install -Dm755 "$SRC/tools/live-graphics.sh" "$AIR/usr/local/bin/furros-live-graphics"
install -Dm755 "$SRC/tools/live-diagnostics.sh" "$AIR/usr/local/bin/furros-live-report"
# Use the same vendor defaults in the Live system and on upgrades from 4.6.
core_defaults=()
for file in "$SRC/packages/core/usr/lib/systemd/"{*.conf.d,system/*.d,user/*.d}/20-furros*.conf; do
    item=${file#"$SRC/packages/core/"}
    install -Dm644 "$file" "$AIR/$item"
    core_defaults+=("$item")
done
# Keep the boot chime separate from the desktop sound theme's login and logout events.
sounds="$AIR/usr/share/sounds/furros/stereo"
test -s "$sounds/boot.ogg"
for event in desktop-login desktop-logout; do
    test -s "$sounds/$event.ogg"
    ln -sf "$event.ogg" "$sounds/$event.oga"
done
cargo run --quiet --locked --manifest-path "$SRC/tools/rust-tools/Cargo.toml" \
    --target-dir "$WORK/check" --bin stage_update_center -- "$AIR"
for helper in update_safety.sh 03-furros-xorg.hook; do
    cmp "$AIR/usr/lib/furros/update-center/$helper" "$SRC/src/update-center/$helper"
done
cmp "$AIR/usr/lib/furros/update-center/update_journal.py" "$SRC/src/update-center/legacy_journal.py"
install -Dm755 "$AIR/usr/local/bin/furros-update" "$AIR/usr/lib/furros/update-center/furros-update-v1"
# Archiso queues this local operation behind time-sync.target even without a network.
# Keep the keyring mount and verification intact. Only change ordering in the Live image.
key_unit="$AIR/etc/systemd/system/pacman-init.service"
sed -i -E '/^After=/s/(^After=|[[:space:]])time-sync\.target([[:space:]]|$)/\1\2/g' "$key_unit"
grep -Eq '^After=.*etc-pacman\.d-gnupg\.mount' "$key_unit" || {
    echo 'Missing archiso keyring mount dependency' >&2
    exit 1
}
mkdir -p "$AIR/usr/lib/furros"
printf '%s\n' "$BUILD_VERSION" > "$AIR/usr/share/furros/build-version"
if [[ $REPOSITORY_VERSION != "$BUILD_VERSION" ]]; then
    printf '%s\n' "$REPOSITORY_VERSION" > "$AIR/usr/share/furros/repository-version"
fi
bash "$AIR/usr/local/bin/furros-brand" --write-os-release \
    "$AIR/usr/share/furros/build-version" "$AIR/etc/os-release"
installer="$AIR/usr/lib/furros/installer"
# Keep the actual build directory private and random. Only the diagnostic
# paths embedded by rustc must match the independently signed package.
(
    export FURROS_RUST_TARGET="$WORK/rust"
    FURROS_RUST_SOURCE_PREFIX=/usr/src/furros/target
    inputs="$SRC/tools/arch-inputs-$BUILD_VERSION.json"
    # The 4.6 manifest also recorded a legacy Rust target path. Starting with
    # 4.7, the archive manifest only pins repository files.
    if [[ $BUILD_VERSION == 1.0-beta.4.6 && -f $inputs ]]; then
        FURROS_RUST_SOURCE_PREFIX=$(cargo run --quiet --locked --manifest-path "$SRC/tools/rust-tools/Cargo.toml" \
            --target-dir "$WORK/check" --bin arch_build_inputs -- --rust-source-prefix)
    fi
    export FURROS_RUST_SOURCE_PREFIX
    export FURROS_RUST_WRAPPER=${RUSTC_WRAPPER:-}
    install -m 0755 "$SRC/tools/arch-rustc.sh" "$WORK/arch-rustc"
    export RUSTC_WRAPPER="$WORK/arch-rustc"
    bash "$SRC/tools/build-native-tools.sh" arch "$AIR" "$WORK/rust"
    cargo build --manifest-path "$SRC/tools/rust-tools/Cargo.toml" --locked --release \
        --bin live_safe_entries --bin verify_live_boot --bin verify_release_payload --bin staged_packages --bin arch_release \
        --bin verify_repository_index --bin verify_xorg_pair --target-dir "$WORK/rust"
    if [[ $STAGE_PACKAGES == 1 ]]; then
        cargo build --manifest-path "$SRC/src/installer/ui/Cargo.toml" --locked --release \
            --bin furros-control-center --bin prepare-previews --target-dir "$WORK/rust"
        install -Dm755 "$WORK/rust/release/furros-control-center" "$AIR/usr/local/bin/furros-control-center"
    else
        bash "$SRC/tools/build-installer.sh" "$installer" "$WORK/rust"
        install -Dm755 "$installer/furros-installer" "$AIR/usr/local/bin/furros-installer"
        mv "$installer/furros-control-center" "$AIR/usr/local/bin/furros-control-center"
        "$installer/furros-installer-backend" --verify-desktop-templates "$AIR/usr/share/furros/skel"
    fi
)
install -d "$AIR/usr/lib/furros/academy"
cp -R "$SRC/src/academy/web" "$AIR/usr/lib/furros/academy/"
(
    cd "$SRC/src/installer/rust/src"
    rustc --edition 2021 -C opt-level=2 -C strip=symbols driver_check.rs -o "$WORK/check-modules"
)
install -m755 "$WORK/check-modules" "$AIR/usr/lib/furros/drivers/check-modules"
find "$AIR/usr/lib/furros" -name __pycache__ -prune -exec rm -rf {} +
# Normalize CRLF from Windows checkouts.
while IFS= read -r -d '' file; do
    sed -i 's/\r$//' "$file"
done < <(grep -rIlZ $'\r' "$AIR" "$PROFILE/packages.x86_64")
sed 's/\r$//' "$SRC/profile/packages.extra" > "$WORK/packages.extra"

for po in "$SRC"/src/update/locale/*.po; do
    lang=$(basename "$po" .po)
    dir="$AIR/usr/share/locale/$lang/LC_MESSAGES"
    mkdir -p "$dir"
    msgfmt --check-format -o "$dir/furros-update.mo" "$po"
done

test -s "$AIR/usr/share/furros/TERMS.md"

log "Wallpaper link, services"
backgrounds="$AIR/usr/share/backgrounds/furros"
mkdir -p "$backgrounds/animated"
if [[ -n ${FURROS_WALLPAPERS_DIR:-} ]]; then
    [[ -d $FURROS_WALLPAPERS_DIR ]] || { echo 'Wallpaper directory is missing.' >&2; exit 1; }
    default_mirrors="https://github.com/FurrOS-linux/FurrOS/releases/download/v$BUILD_VERSION"
    for domain in furros.xyz furros.online furros.ru; do
        default_mirrors+=" https://$domain/downloads/wallpapers/v$BUILD_VERSION"
    done
    # Reuse videos carried over from 4.2 only when their size and SHA-256 match the current manifest.
    if [[ $BUILD_VERSION != 1.0-beta.4.2 ]]; then
        for domain in furros.xyz furros.online furros.ru; do
            default_mirrors+=" https://$domain/downloads/wallpapers/v1.0-beta.4.2"
        done
    fi
    read -r -a wallpaper_mirrors <<< "${FURROS_WALLPAPER_MIRRORS:-$default_mirrors}"
    cargo run --quiet --locked --release --manifest-path "$SRC/src/system-tools/Cargo.toml" \
        --target-dir "$WORK/rust" --bin stage-wallpapers -- arch "$FURROS_WALLPAPERS_DIR" \
        "$backgrounds/animated/video-manifest.json" "${wallpaper_mirrors[@]}"
fi
"$WORK/rust/release/prepare-previews" "$AIR"
# Keep the bundled previews usable as still wallpapers when no full-size frame is shipped.
for frame in "$AIR"/usr/share/furros/thumbs/anim-*.png; do
    [[ -f $frame ]] || continue
    target="$backgrounds/animated/${frame##*/}"
    [[ -f $target ]] || install -m 0644 "$frame" "$target"
done
wallpaper=furros-yuki.png
[[ -f $backgrounds/$wallpaper ]] || wallpaper=furros-default.png
ln -sf "$wallpaper" "$backgrounds/current.png"
SD=$AIR/etc/systemd/system
mkdir -p "$SD/multi-user.target.wants" "$SD/sysinit.target.wants" "$SD/systemd-remount-fs.service.wants"
ln -sf ../furros-live-identities.service "$SD/sysinit.target.wants/furros-live-identities.service"
ln -sf /usr/lib/systemd/system/iscsi-init.service "$SD/systemd-remount-fs.service.wants/iscsi-init.service"
ln -sf /usr/lib/systemd/system/sddm.service "$SD/display-manager.service"
install -Dm644 "$SRC/tools/live-graphics-help.txt" "$AIR/usr/share/furros-live/graphics-help"
install -Dm644 "$SRC/tools/furros-live-display-hint.service" "$SD/furros-live-display-hint.service"
mkdir -p "$SD/graphical.target.wants"
ln -sf ../furros-live-display-hint.service "$SD/graphical.target.wants/furros-live-display-hint.service"
ln -sf /usr/lib/systemd/system/NetworkManager.service "$SD/multi-user.target.wants/NetworkManager.service"
ln -sf /etc/systemd/system/furros-liveuser.service "$SD/multi-user.target.wants/furros-liveuser.service"
ln -sf /usr/lib/systemd/system/vboxservice.service "$SD/multi-user.target.wants/vboxservice.service"
# Deepin (DDE) does not pull xdg-desktop-autostart.target: start firstrun with its own session target
mkdir -p "$AIR/etc/systemd/user/dde-session-core.target.wants"
ln -sf ../furros-firstrun-dde.service "$AIR/etc/systemd/user/dde-session-core.target.wants/furros-firstrun-dde.service"
# Deepin without a window manager (kwin_x11 crashing) gets a dialog instead of silently broken windows
ln -sf ../furros-dde-wm-guard.service "$AIR/etc/systemd/user/dde-session-core.target.wants/furros-dde-wm-guard.service"
# daily "updates are waiting" reminder for every user
mkdir -p "$AIR/etc/systemd/user/timers.target.wants"
ln -sf ../furros-update-check.timer "$AIR/etc/systemd/user/timers.target.wants/furros-update-check.timer"
# NetworkManager replaces releng's networkd + iwd
rm -f "$SD/multi-user.target.wants/systemd-networkd.service" "$SD/multi-user.target.wants/iwd.service" \
      "$SD/sockets.target.wants/systemd-networkd.socket" \
      "$SD/network-online.target.wants/systemd-networkd-wait-online.service" \
      "$SD/systemd-networkd-wait-online.service.d" -r 2>/dev/null || true
rm -f "$SD/multi-user.target.wants/systemd-networkd.service"
# Restrict live administration to the console and disable local name discovery.
rm -f "$SD/multi-user.target.wants/sshd.service"
rm -f "$AIR/etc/ssh/sshd_config.d/10-archiso.conf"
for unit in sshd.service sshd.socket sshd@.service sshd-unix-local.socket sshd-vsock.socket; do
    ln -sf /dev/null "$SD/$unit"
done
mkdir -p "$AIR/etc/cloud"
touch "$AIR/etc/cloud/cloud-init.disabled"
mkdir -p "$AIR/etc/systemd/resolved.conf.d"
printf '[Resolve]\nLLMNR=no\nMulticastDNS=no\n' > "$AIR/etc/systemd/resolved.conf.d/99-furros-privacy.conf"

log "Identity"
echo furros > "$AIR/etc/hostname"
printf 'LANG=ru_RU.UTF-8\n' > "$AIR/etc/locale.conf"
printf 'KEYMAP=us\nFONT=cyr-sun16\n' > "$AIR/etc/vconsole.conf"
cat > "$AIR/etc/pacman.d/hooks/40-locale-gen.hook" <<'EOF'
[Trigger]
Operation = Install
Type = Package
Target = glibc

[Action]
Description = Generating FurrOS locales (en, ru, pl, es, de)...
When = PostTransaction
Depends = glibc
Depends = sh
Exec = /bin/sh -c "printf 'en_US.UTF-8 UTF-8\nru_RU.UTF-8 UTF-8\npl_PL.UTF-8 UTF-8\nes_ES.UTF-8 UTF-8\nde_DE.UTF-8 UTF-8\n' >> /etc/locale.gen && locale-gen"
EOF
sed -i 's/^HOOKS=(base udev /HOOKS=(base udev plymouth /' "$AIR/etc/mkinitcpio.conf.d/archiso.conf"
grep -q plymouth "$AIR/etc/mkinitcpio.conf.d/archiso.conf" || { echo "plymouth hook not added"; exit 1; }

log "Packages"
sed -i '/^virtualbox-guest-utils-nox$/d' "$PROFILE/packages.x86_64"
grep -v '^#' "$WORK/packages.extra" | sed '/^$/d' >> "$PROFILE/packages.x86_64"
if [[ $ISO_EDITION == lite ]]; then
    sed -i -E '/^firefox(-i18n-[a-z-]+)?$/d' "$PROFILE/packages.x86_64"
fi
sort -u -o "$PROFILE/packages.x86_64" "$PROFILE/packages.x86_64"

log "profiledef"
P=$PROFILE/profiledef.sh
sed -i 's/^iso_name=.*/iso_name="furros"/; s/^iso_publisher=.*/iso_publisher="FurrOS <https:\/\/furros.xyz>"/;
        s/^iso_application=.*/iso_application="FurrOS Live"/;
        s/^iso_label=.*/iso_label="FURROS_10"/' "$P"
sed -i "s/^iso_version=.*/iso_version=\"$BUILD_VERSION\"/" "$P"
cat >> "$P" <<'EOF'
file_permissions+=(
  ["/usr/local/bin/furros-brand"]="0:0:755"
  ["/usr/local/bin/furros-clipboard"]="0:0:755"
  ["/usr/local/bin/furros-firstrun"]="0:0:755"
  ["/usr/local/bin/furros-wallpaper"]="0:0:755"
  ["/usr/local/bin/furros-dde-wm-guard"]="0:0:755"
  ["/usr/lib/furros/furros-dde-dialog"]="0:0:755"
  ["/usr/local/bin/furros-set-wallpaper"]="0:0:755"
  ["/usr/local/bin/furros-wallpapers-app"]="0:0:755"
  ["/usr/local/bin/furros-customization"]="0:0:755"
  ["/usr/local/bin/furros-pacman-hint"]="0:0:755"
  ["/usr/local/bin/furros-hypr-lua"]="0:0:755"
  ["/usr/local/bin/furros-liveuser"]="0:0:755"
  ["/usr/local/bin/furros-live-graphics"]="0:0:755"
  ["/usr/local/bin/furros-live-report"]="0:0:755"
  ["/usr/lib/furros/live-identities"]="0:0:755"
  ["/usr/local/bin/furros-installer"]="0:0:755"
  ["/usr/local/bin/furros-control-center"]="0:0:755"
  ["/usr/lib/furros/update-center/center"]="0:0:755"
  ["/usr/lib/furros/update-center/furros-update-dialog"]="0:0:755"
  ["/usr/lib/furros/update-center/release_channel"]="0:0:755"
  ["/usr/local/bin/furros-labwc-fix"]="0:0:755"
  ["/usr/local/bin/furros-academy"]="0:0:755"
  ["/usr/local/bin/furros-welcome"]="0:0:755"
  ["/usr/local/bin/furros-ssh-setup"]="0:0:755"
  ["/usr/lib/furros/ssh-setup"]="0:0:755"
  ["/usr/local/bin/furros-about"]="0:0:755"
  ["/usr/local/bin/furros-lapa"]="0:0:755"
  ["/usr/lib/furros/academy/furros-lapa"]="0:0:755"
  ["/etc/grub.d/11_furros_safe_graphics"]="0:0:755"
  ["/etc/grub.d/45_furros_power"]="0:0:755"
  ["/usr/lib/furros/academy/furros-welcome"]="0:0:755"
  ["/usr/local/bin/furros-drivers"]="0:0:755"
  ["/usr/local/bin/furros-update"]="0:0:755"
  ["/usr/lib/furros/academy/furros-achievements"]="0:0:755"
  ["/usr/lib/furros/academy/furros-ssh-setup"]="0:0:755"
  ["/usr/lib/furros/academy/furros-tray-refresh"]="0:0:755"
  ["/usr/lib/furros/drivers/furros-display-report"]="0:0:755"
  ["/usr/lib/furros/drivers/furros-repair-x11"]="0:0:755"
  ["/usr/lib/furros/update-center/furros-update-v1"]="0:0:755"
  ["/usr/lib/furros/update-center/update_journal"]="0:0:755"
  ["/usr/lib/furros/update-center/update_journal.py"]="0:0:755"
  ["/usr/lib/furros/update-center/update_keys"]="0:0:755"
  ["/usr/lib/furros/update-center/repair_mirrors"]="0:0:755"
  ["/usr/lib/furros/update-center/update_sources"]="0:0:755"
  ["/usr/lib/furros/furros-deepin-lock"]="0:0:755"
  ["/usr/lib/furros/wallpapers/furros-profiles"]="0:0:755"
  ["/usr/lib/furros/wallpapers/furros-wallpaper-assets"]="0:0:755"
  ["/usr/lib/furros/wallpapers/furros-wallpaper-guard"]="0:0:755"
  ["/usr/lib/furros/snapshot-before-upgrade"]="0:0:755"
  ["/usr/local/bin/furros-session-report"]="0:0:755"
  ["/usr/local/bin/furros-report"]="0:0:755"
  ["/usr/local/bin/furros-report-gui"]="0:0:755"
  ["/usr/local/bin/furros-gpu-soft"]="0:0:755"
  ["/usr/local/bin/furros-desktop"]="0:0:755"
  ["/usr/local/bin/furros-picom"]="0:0:755"
  ["/usr/lib/systemd/user-environment-generators/60-furros-vm-graphics"]="0:0:755"
  ["/usr/lib/furros/drivers/check-modules"]="0:0:755"
  ["/usr/lib/furros/drivers/furros-hardware"]="0:0:755"
  ["/usr/lib/furros/update-center/xorg_guard"]="0:0:755"
  ["/usr/lib/furros/installer/furros-installer-backend"]="0:0:755"
  ["/usr/lib/furros/installer/furros-installer"]="0:0:755"
  ["/usr/lib/furros/academy/furros-academy"]="0:0:755"
  ["/usr/lib/furros/furros-artists"]="0:0:755"
  ["/usr/lib/furros/academy/furros-web-reader"]="0:0:755"
)
EOF
# mkarchiso aborts when a file_permissions entry points to a missing file.
# The tiling-WM skel configs are not present in every source tree, so pin
# their permissions only when they were actually staged.
if [[ -e "$AIR/usr/share/furros/skel/bspwm/.config/bspwm/bspwmrc" ]]; then
  cat >> "$P" <<'EOF'
file_permissions+=(["/usr/share/furros/skel/bspwm/.config/bspwm/bspwmrc"]="0:0:755")
EOF
fi

compression=squashfs-xz
compression_options='-comp xz -Xbcj x86'
if [[ $ISO_EDITION == offline ]]; then
    compression=squashfs-zstd
    compression_options='-comp zstd -Xcompression-level 15'
fi
cat > "$WORK/squashfs-excludes" <<'EOF'
etc/brlapi.key
etc/iscsi/initiatorname.iscsi
etc/nvme/hostid
etc/nvme/hostnqn
var/cache/ldconfig/aux-cache
EOF
printf '\nairootfs_image_type="squashfs"\nairootfs_image_tool_options=(-noappend %s -b 1M -ef %q)\n' \
    "$compression_options" "$WORK/squashfs-excludes" >> "$P"

log "Boot menus"
# Names in a local profile can contain spaces. Only edit text entries.
while IFS= read -r -d '' f; do
    sed -i -e 's/Arch Linux/FurrOS/g' \
        -e '/archisobasedir=/ { /quiet splash/! s/$/ quiet splash/ }' "$f"
done < <(grep -rlIZ -e 'Arch Linux' -e 'archisobasedir=' -- \
    "$PROFILE"/efiboot "$PROFILE"/grub "$PROFILE"/syslinux 2>/dev/null)
cp "$SRC/profile/airootfs/usr/share/furros/splash.png" "$PROFILE/syslinux/splash.png" 2>/dev/null || true
# Keep the normal entry and add software graphics with and without KMS, plus recovery.
# Until 25.11 every live entry had nomodeset, and integrated GPUs on old BIOS laptops got no picture at all
# (tester reports). UEFI entries, BIOS syslinux and the GRUB menus; English titles: firmware fonts often have
# no Cyrillic. The installed system writes its own kernel command line (FurrBoot keeps its own safe entry).
"$WORK/rust/release/live_safe_entries" "$PROFILE" || { log "FAILED: live safe-graphics entries"; exit 1; }
for menu in "$PROFILE/grub/grub.cfg" "$PROFILE/grub/loopback.cfg"; do
    [[ -f $menu ]] || continue
    grub-script-check "$menu" || { log "FAILED: invalid Live GRUB menu: $menu"; exit 1; }
done

log "List of FurrOS files the installer copies to the new system"
(
  cd "$AIR"
  for alias in furros-about furros-customization furros-wallpapers-app furros-de; do
      ln -sfn furros-control-center "usr/local/bin/$alias"
  done
  for p in usr/share/licenses/furros-control-center/Thanatos-Familiar-MIT.txt usr/lib/furros/academy/* usr/lib/furros/drivers usr/local/bin/furros-drivers usr/local/bin/furros-update usr/local/bin/furros-report usr/local/bin/furros-session-report usr/local/bin/furros-report-gui usr/share/applications/furros-report.desktop usr/local/bin/furros-brand usr/local/bin/furros-clipboard usr/local/bin/furros-firstrun usr/local/bin/furros-wallpaper usr/local/bin/furros-set-wallpaper usr/local/bin/furros-wallpapers-app usr/local/bin/furros-customization usr/local/bin/furros-de usr/local/bin/furros-pacman-hint usr/lib/furros/wallpapers usr/local/bin/furros-academy usr/local/bin/furros-welcome usr/local/bin/furros-labwc-fix \
           usr/local/bin/furros-control-center usr/share/applications/furros-control-center.desktop usr/share/applications/furros-section-*.desktop \
           usr/lib/furros/xfce-wallpaper.sh usr/lib/furros/x11-output.sh usr/lib/furros/update-center/center usr/lib/furros/update-center/furros-update-dialog usr/lib/furros/update-center/release_channel usr/lib/furros/update-center/update_safety.sh usr/lib/furros/update-center/update_journal usr/lib/furros/update-center/update_journal.py usr/lib/furros/update-center/update_keys usr/lib/furros/update-center/repair_mirrors usr/lib/furros/update-center/xorg_guard usr/lib/furros/update-center/03-furros-xorg.hook usr/lib/furros/update-center/update_sources usr/lib/furros/update-center/furros-update-v1 usr/share/applications/furros-update-center.desktop \
           usr/lib/furros/snapshot-before-upgrade etc/pacman.d/hooks/05-furros-snapshot.hook \
           usr/local/bin/furros-ssh-setup usr/lib/furros/ssh-setup usr/share/applications/furros-ssh-setup.desktop usr/share/polkit-1/actions/xyz.furros.ssh-setup.policy \
           usr/local/bin/furros-about usr/local/bin/furros-lapa usr/share/applications/furros-about.desktop etc/xdg/autostart/furros-lapa.desktop usr/share/furros-staya \
           usr/share/furros/* usr/lib/furros/furros-artists usr/share/applications/furros-artists.desktop usr/share/backgrounds/furros usr/share/plymouth/themes/furros usr/share/grub/themes/furros \
           usr/share/sddm/themes/furros usr/share/wayland-sessions/xfce-wayland-software.desktop usr/share/color-schemes/FurrOS.colors usr/share/konsole/FurrOS.profile \
           usr/share/konsole/FurrOS.colorscheme usr/share/fonts/furros usr/share/pixmaps/furros.png usr/share/pixmaps/furros-control-center.png \
           usr/share/applications/furros-academy.desktop usr/share/applications/furros-welcome.desktop usr/share/applications/furros-customization.desktop \
           usr/share/plasma/shells/org.kde.plasma.desktop/contents/updates/furros-defaults.js \
           etc/xdg/autostart/furros-firstrun.desktop etc/xdg/autostart/furros-polkit-agent.desktop etc/grub.d/11_furros_safe_graphics etc/grub.d/45_furros_power etc/xdg/fastfetch etc/xdg/konsolerc etc/xdg/ksplashrc etc/xdg/kcminputrc \
           usr/share/sounds/furros usr/lib/environment.d/50-furros-qt-fonts.conf etc/profile.d/furros-qt-fonts.sh etc/profile.d/furros-cursor.sh etc/profile.d/furros-terminal.sh etc/profile.d/furros-vm-graphics.sh etc/profile.d/furros-desktop.sh usr/local/bin/furros-desktop usr/lib/systemd/user-environment-generators/60-furros-vm-graphics usr/local/bin/furros-gpu-soft usr/local/bin/furros-picom usr/share/plasma/look-and-feel/org.furros.desktop etc/furros/bashrc \
           usr/lib/furros/furros-deepin-lock usr/share/libalpm/hooks/62-furros-deepin-lock.hook \
           etc/pacman.d/hooks/60-furros-branding.hook etc/pacman.d/hooks/61-furros-hyprland-lua.hook usr/local/bin/furros-hypr-lua usr/share/wallpapers/FurrOS* usr/share/plasma/avatars/furros-* usr/share/pixmaps/faces/furros-* \
           etc/dconf/db/gdm.d/01-furros etc/dconf/profile/gdm \
           "${core_defaults[@]}" \
           etc/systemd/user/furros-firstrun-dde.service etc/systemd/user/dde-session-core.target.wants \
           etc/systemd/user/furros-dde-wm-guard.service etc/systemd/user/dde-session@x11.service.d usr/local/bin/furros-dde-wm-guard usr/lib/furros/furros-dde-dialog \
           etc/systemd/user/furros-update-check.service etc/systemd/user/furros-update-check.timer etc/systemd/user/timers.target.wants \
           usr/share/libalpm/hooks/98-furros-lapa.hook etc/xdg/autostart/furros-wallpaper-cosmic.desktop etc/firefox/policies/policies.json; do
      case $p in
          usr/share/furros/files.list|usr/share/furros/repo|usr/share/furros/pkgs|usr/share/furros/repository-version) continue ;;
      esac
      [[ -e $p || -L $p ]] && echo "/$p"
  done
  for i in usr/share/icons/hicolor/*/apps/furros.png usr/share/locale/*/LC_MESSAGES/furros-update.mo; do
      [[ ! -f $i ]] || echo "/$i"
  done
) > "$AIR/usr/share/furros/files.list"
wc -l "$AIR/usr/share/furros/files.list"

if [[ $STAGE_PACKAGES = 1 ]]; then
    "$WORK/rust/release/staged_packages" --validate "$AIR"
    cp -a -- "$AIR" "$OUT/airootfs"
    log "Staged package inputs: $OUT/airootfs"
    exit 0
fi

if [[ -n ${FURROS_REPO_PUBLIC_KEY:-} ]]; then
    log 'Preparing unsigned FurrOS packages'
    chmod 0711 "$WORK"
    bash "$SRC/tools/build_repo.sh" "$AIR" "$OUT/repo" "$FURROS_REPO_PUBLIC_KEY"
    exit 0
elif [[ -n ${FURROS_SIGNED_REPO_DIR:-} ]]; then
    log 'Verifying and staging the signed FurrOS package repository'
    bash "$SRC/tools/repository.sh" stage "$FURROS_SIGNED_REPO_DIR" "$FURROS_REPO_SIGNER" \
        "$AIR/usr/share/furros/revoked-signers" "$AIR/usr/share/furros/repo" \
        --index-tool "$WORK/rust/release/verify_repository_index"
    if [[ -n ${FURROS_PREVIOUS_REPO_DIR:-} ]]; then
        "$WORK/rust/release/staged_packages" --verify-revisions \
            "$FURROS_PREVIOUS_REPO_DIR" "$AIR/usr/share/furros/repo"
    fi
    if [[ $REPOSITORY_VERSION == 1.0-beta.4.7 || $REPOSITORY_VERSION == 1.0-beta5 ]]; then
        "$WORK/rust/release/arch_release" --check-names "$ISO_EDITION" "$AIR/usr/share/furros/repo"
    fi
    # The Live session reads the checkout, but installed systems get the signed package.
    academy_package=("$AIR"/usr/share/furros/repo/furros-academy-[0-9]*.pkg.tar.zst)
    if [[ ${#academy_package[@]} -ne 1 || ! -f ${academy_package[0]} ]]; then
        echo 'Expected one signed furros-academy package.' >&2
        exit 1
    fi
    mkdir "$WORK/academy-check"
    for component in furros-academy furros-control-center furros-core; do
        packages=("$AIR"/usr/share/furros/repo/"$component"-[0-9]*.pkg.tar.zst)
        [[ ${#packages[@]} == 1 && -f ${packages[0]} ]] || exit 1
        bsdtar -xf "${packages[0]}" -C "$WORK/academy-check" usr/lib/furros/academy
    done
    diff -qr --exclude=__pycache__ "$AIR/usr/lib/furros/academy" "$WORK/academy-check/usr/lib/furros/academy" || {
        echo 'Rebuild and sign furros-academy to match the Live lessons.' >&2
        exit 1
    }
    wallpaper_package=("$AIR"/usr/share/furros/repo/furros-wallpapers-[0-9]*.pkg.tar.zst)
    if [[ ${#wallpaper_package[@]} -ne 1 || ! -f ${wallpaper_package[0]} ]]; then
        echo 'Expected one signed furros-wallpapers package.' >&2
        exit 1
    fi
    live_manifest="$backgrounds/animated/video-manifest.json"
    package_manifest="$WORK/package-video-manifest.json"
    bsdtar -xOf "${wallpaper_package[0]}" usr/share/backgrounds/furros/animated/video-manifest.json \
        > "$package_manifest" 2>/dev/null || true
    if [[ -s $live_manifest || -s $package_manifest ]]; then
        cmp -s -- "$live_manifest" "$package_manifest" || { echo 'Wallpaper manifests differ.' >&2; exit 1; }
    fi
else
    chmod 0711 "$WORK"
    nvidia_packages_dir=
    if [[ $ISO_EDITION == offline ]]; then
        nvidia_packages_dir=${FURROS_NVIDIA_580_DIR:-}
    fi
    (
        build_repo=(bash "$SRC/tools/build_repo.sh" "$AIR" "$WORK/repo")
        if [[ $local_repo == 1 ]]; then
            # Keep fakeroot's semaphores private when makepkg uses the shared nobody UID.
            if [[ $uid == 65534 ]]; then
                build_repo=(unshare --ipc -- "${build_repo[@]}")
            fi
            log 'Local build: signing embedded packages with a disposable key. FurrOS update mirrors are disabled.'
            keydir=$(mktemp -d "$WORK/local-key.XXXXXXXX")
            trap 'gpgconf --homedir "$keydir" --kill gpg-agent 2>/dev/null || true; rm -rf -- "$keydir"' EXIT
            export FURROS_REPO_SIGNING_HOME="$keydir" FURROS_REPO_OFFLINE=1
            # Only the public key survives. The ISO must still install after the build day.
            gpg --no-options --homedir "$keydir" --batch --pinentry-mode loopback --passphrase '' \
                --quick-generate-key 'FurrOS local build <local@furros.invalid>' ed25519 sign 0
            signer=$(gpg --no-options --homedir "$keydir" --batch --with-colons --list-secret-keys |
                awk -F: '$1=="fpr" && !found { print $10; found=1 }')
            [[ $signer =~ ^[0-9A-F]{40}$ ]]
            export FURROS_REPO_SIGNER="$signer"
        fi
        FURROS_NVIDIA_580_DIR="$nvidia_packages_dir" "${build_repo[@]}"
    )
    cp -a -- "$WORK/repo" "$AIR/usr/share/furros/repo"
fi

embedded_repo="$AIR/usr/share/furros/repo"
log 'Checking embedded packages with the Live installer'
# Xfce and Openbox launch the copy on PATH. Fail before producing an
# image if only the private installer directory was refreshed.
cmp "$installer/furros-installer" "$AIR/usr/local/bin/furros-installer"
"$installer/furros-installer-backend" --verify-repository "$embedded_repo"
"$WORK/rust/release/verify_release_payload" --checkout "$SRC" --root "$AIR" --version "$BUILD_VERSION" \
    --repository-version "$REPOSITORY_VERSION" --repository signed
if [[ $local_repo == 0 || $ISO_EDITION == lite || -n ${FURROS_NVIDIA_580_DIR:-} ]]; then
    (
        shopt -s nullglob
        for driver in nvidia-580xx-dkms nvidia-580xx-utils lib32-nvidia-580xx-utils; do
            archives=("$embedded_repo"/"$driver"-[0-9]*.pkg.tar.zst)
            if [[ $ISO_EDITION == lite && ${#archives[@]} -ne 0 ]]; then
                echo "The signed Lite repository contains $driver. Build and sign a Lite index without NVIDIA 580xx." >&2
                exit 1
            fi
            if [[ $ISO_EDITION == offline && ${#archives[@]} -ne 1 ]]; then
                echo "The signed Offline repository needs one $driver package." >&2
                exit 1
            fi
        done
    )
fi

if [[ $ISO_EDITION == offline ]]; then
    sed -i 's/^iso_name="furros"$/iso_name="furros-offline"/' "$PROFILE/profiledef.sh"
    log 'Preparing the offline Xfce package repository'
    offline_repo="$AIR/usr/share/furros/offline-packages"
    offline_db="$WORK/offline-db"
    offline_conf="$WORK/offline.conf"
    mkdir -p "$offline_repo" "$offline_db"
    # The temporary build directory and its caches are private to the root build process.
    sed -E '/^[[:space:]]*(DownloadUser|SandboxUser)[[:space:]]*=/d' "$PROFILE/pacman.conf" > "$offline_conf"
    offline_targets=$("$installer/furros-installer-backend" --list-offline-packages "$embedded_repo")
    mapfile -t offline_packages <<< "$offline_targets"
    download_arch_packages "$offline_conf" "$offline_db" --cachedir "$offline_repo" "${offline_packages[@]}"
    for repository in core extra; do
        cp -L "$offline_db/sync/$repository.db" "$offline_repo/$repository.db"
        if [[ -f $offline_db/sync/$repository.db.sig ]]; then
            cp -L "$offline_db/sync/$repository.db.sig" "$offline_repo/$repository.db.sig"
        fi
    done
    unshare --net "$installer/furros-installer-backend" --verify-offline-packages "$offline_repo" "$embedded_repo"
    if [[ ${repo_signer^^} == 5F0751FABFB70AB57362FFB4B72F620D0762C85A ]]; then
        log 'Checking the signed Offline NVIDIA 580xx module with its actual Xorg'
        bash "$SRC/tools/check-xorg-pair.sh" "$offline_repo" "$embedded_repo" \
            "$WORK/rust/release/verify_xorg_pair" | tee "$OUT/xorg-pair.txt"
    fi
fi

if [[ -n ${FURROS_ARCH_SNAPSHOT:-} ]]; then
    log 'Downloading the pinned live-system packages'
    cache="$WORK/archiso-cache"
    database="$WORK/archiso-db"
    chmod 0711 "$WORK"
    mkdir -m 0755 "$cache" "$database"
    sed -i -E '/^[[:space:]]*CacheDir[[:space:]]*=/d' "$PROFILE/pacman.conf"
    sed -i "/^\[options\]$/a CacheDir = $cache" "$PROFILE/pacman.conf"
    mapfile -t live_packages < <(awk '!/^[[:space:]]*(#|$)/ { print $1 }' "$PROFILE/packages.x86_64")
    download_arch_packages "$PROFILE/pacman.conf" "$database" "${live_packages[@]}"

    # pacstrap refreshes repository databases in the new root even when all
    # package archives are already cached. Use the same snapshot locally.
    repositories=$(pacman-conf --config "$PROFILE/pacman.conf" --repo-list)
    while IFS= read -r repository; do
        cp -L -- "$database/sync/$repository.db" "$cache/$repository.db"
        if [[ -f $database/sync/$repository.db.sig ]]; then
            cp -L -- "$database/sync/$repository.db.sig" "$cache/$repository.db.sig"
        fi
    done <<< "$repositories"
    printf 'Server = file://%s\n' "$cache" > "$WORK/mirrorlist"
fi

log 'Building the ISO'
# Some archiso releases write the temporary modules.alias path ahead of the
# gzip stream consumed by the BIOS hardware detection menu.
# ISO directory records also need the release epoch instead of staging times.
sed -e "/-name 'modules[.]alias' -print -exec gzip /s/ -print -exec gzip / -exec gzip /" \
    -e "/^[[:space:]]*xorriso .* -as mkisofs /s| -as mkisofs | -as mkisofs --set_all_file_dates \"=\${SOURCE_DATE_EPOCH}\" |" \
    "$(command -v mkarchiso)" > "$WORK/mkarchiso"
# Release mkarchiso's scratch tree before extracting the finished image.
# The separate staged profile stays available for the byte-for-byte comparison.
bash "$WORK/mkarchiso" -v -r -w "$WORK/work" -o "$OUT" "$PROFILE"

{
    printf 'SOURCE_DATE_EPOCH=%s\nFURROS_ARCH_SNAPSHOT=%s\nFURROS_ISO_EDITION=%s\n' \
        "$SOURCE_DATE_EPOCH" "${FURROS_ARCH_SNAPSHOT:-rolling}" "$ISO_EDITION"
    printf 'FURROS_BUILD_VERSION=%s\nFURROS_REPOSITORY_VERSION=%s\nFURROS_ISO_COMPRESSION=%s\n' \
        "$BUILD_VERSION" "$REPOSITORY_VERSION" "$compression"
    git -c "safe.directory=$SRC" -C "$SRC" rev-parse HEAD 2>/dev/null || true
    pacman -Q archiso archlinux-keyring pacman
} > "$OUT/build-environment.txt"
(
    cd "$SRC"
    find VERSION bootloader brand kernel packages profile src tools -type f ! -path '*/__pycache__/*' ! -path '*/target/*' -print0 |
        sort -z | xargs -0 sha256sum
) > "$OUT/source-files.sha256"
(
    cd "$backgrounds/animated"
    find . -maxdepth 1 -type f -print0 | sort -z | xargs -0r sha256sum
) > "$OUT/wallpapers.sha256"
cd "$OUT"
for iso in *.iso; do
    if [[ $BUILD_VERSION == 1.0-beta5 ]]; then
        log "Checking BIOS and UEFI Live kernels, initramfs and media UUID"
        TMPDIR="$WORK" "$WORK/rust/release/verify_live_boot" "$iso" "$BUILD_VERSION"
    fi
    log "Checking packaged Live executable modes and signed payload"
    # Leave room for selected files and the fragmented-image fallback on the build volume.
    TMPDIR="$WORK" "$WORK/rust/release/verify_release_payload" --checkout "$SRC" --iso "$iso" --version "$BUILD_VERSION" \
        --repository-version "$REPOSITORY_VERSION" --repository signed --against-checkout --against-staging "$AIR" \
        > "$WORK/payload.json"
    mv -- "$WORK/payload.json" "$iso.payload.json"
    sha256sum "$iso" > "$iso.sha256"
    if [[ -n ${FURROS_ISO_SIGNER:-} ]]; then
        : "${FURROS_ISO_SIGNING_HOME:?Set the ISO signing GnuPG home}"
        grep -Fxiq -- "$FURROS_ISO_SIGNER" "$SRC/profile/airootfs/usr/share/furros/revoked-signers" && exit 1
        [[ $FURROS_ISO_SIGNER =~ ^[A-Fa-f0-9]{40}$ && ${FURROS_ISO_SIGNER^^} != "${repo_signer^^}" ]] || exit 1
        gpg --homedir "$FURROS_ISO_SIGNING_HOME" --batch --detach-sign --local-user "$FURROS_ISO_SIGNER" -- "$iso"
    fi
done
log "Done: $OUT"
