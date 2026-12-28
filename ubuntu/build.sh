#!/usr/bin/env bash
# Ubuntu Live image. Run on a disposable Ubuntu builder from a clean checkout.
set -euo pipefail

SRC=$(realpath "$(dirname "$0")/..")
VERSION=$(<"$SRC/VERSION")
[[ $VERSION =~ ^[0-9A-Za-z.-]+$ && $EUID == 0 ]] || exit 1
# These tools run on the builder, outside the Casper root.
for tool in debootstrap lsinitramfs mksquashfs mkfs.vfat mmd mcopy xorriso; do
    command -v "$tool" >/dev/null || {
        echo "Missing Ubuntu build tool: $tool. Check the host dependencies in .github/workflows/ubuntu.yml." >&2
        exit 1
    }
done
WORK=$(mktemp -d "${FURROS_WORK:-/var/tmp}/furros-ubuntu.XXXXXXXX")
echo "Build directory: $WORK"
AIR=$WORK/chroot
ISO_DIR=$WORK/iso
OUT=$WORK/out
CODENAME=${FURROS_UBUNTU_CODENAME:-resolute}
MIRROR=${FURROS_UBUNTU_MIRROR:-http://archive.ubuntu.com/ubuntu}
SEC_MIRROR=${FURROS_UBUNTU_SECURITY_MIRROR:-http://security.ubuntu.com/ubuntu}
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(date +%s)}
export DEBIAN_FRONTEND=noninteractive

log() { printf '\e[38;2;127;240;240m🐾 %s\e[0m\n' "$*"; }

cleanup_mounts() {
    for mp in "$AIR/sys/firmware/efi/efivars" "$AIR/dev/pts" "$AIR/dev" "$AIR/proc" "$AIR/sys" "$AIR/run"; do
        if mountpoint -q "$mp" 2>/dev/null; then
            umount -l "$mp" 2>/dev/null || true
        fi
    done
}
trap cleanup_mounts EXIT

mount_chroot() {
    mkdir -p "$AIR/dev" "$AIR/dev/pts" "$AIR/proc" "$AIR/sys" "$AIR/run"
    mountpoint -q "$AIR/dev"     || mount --bind /dev "$AIR/dev"
    mountpoint -q "$AIR/dev/pts" || mount --bind /dev/pts "$AIR/dev/pts"
    mountpoint -q "$AIR/proc"    || mount -t proc proc "$AIR/proc"
    mountpoint -q "$AIR/sys"     || mount -t sysfs sysfs "$AIR/sys"
    mountpoint -q "$AIR/run"     || mount -t tmpfs tmpfs "$AIR/run"
}

in_chroot() {
    chroot "$AIR" /usr/bin/env -i \
        HOME=/root TERM="${TERM:-xterm}" PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
        DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8 LANG=C.UTF-8 "$@"
}

log "Starting FurrOS Ubuntu LTS build (SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH, codename=$CODENAME)"
cleanup_mounts

mkdir -p "$AIR" "$ISO_DIR" "$OUT"

# 1. Each build has its own empty root. Bootstrap directly into it.
log "Bootstrapping Ubuntu ($CODENAME)..."
debootstrap --include=ca-certificates --arch=amd64 --variant=minbase "$CODENAME" "$AIR" "$MIRROR"

# 2. Configure APT repositories, block snapd, and enable official Mozilla native .deb Firefox repository
log "Configuring Ubuntu APT repositories (snapd disabled for lightweight RAM footprint)"
cat > "$AIR/etc/apt/sources.list" <<EOF
deb $MIRROR $CODENAME main restricted universe multiverse
deb $MIRROR ${CODENAME}-updates main restricted universe multiverse
deb $MIRROR ${CODENAME}-backports main restricted universe multiverse
deb $SEC_MIRROR ${CODENAME}-security main restricted universe multiverse
EOF

mkdir -p "$AIR/etc/apt/preferences.d" "$AIR/etc/apt/keyrings" "$AIR/etc/apt/sources.list.d" "$AIR/etc/apt/apt.conf.d"
cat > "$AIR/etc/apt/preferences.d/nosnap.pref" <<'EOF'
Package: snapd
Pin: release a=*
Pin-Priority: -10
EOF

cat > "$AIR/etc/apt/preferences.d/nodracut.pref" <<'EOF'
Package: dracut dracut-core budgie-sddm-theme appmenu-gtk3-module
Pin: release a=*
Pin-Priority: -10
EOF

cat > "$AIR/etc/apt/apt.conf.d/99furros-norecommends" <<'EOF'
APT::Install-Recommends "true";
APT::Install-Suggests "false";
Acquire::Retries "3";
Acquire::Languages "none";
EOF

# Prevent service startups inside chroot during package installation
cat > "$AIR/usr/sbin/policy-rc.d" <<'EOF'
#!/bin/sh
exit 101
EOF
chmod 755 "$AIR/usr/sbin/policy-rc.d"

rm -f "$AIR/etc/resolv.conf"
cp /etc/resolv.conf "$AIR/etc/resolv.conf"
mount_chroot

in_chroot apt-get -o APT::Update::Error-Mode=any update
in_chroot apt-get install -y ca-certificates curl gnupg locales initramfs-tools localechooser-data

# Official Mozilla APT repo for native .deb Firefox (no Snap!)
HAVE_MOZILLA=0
if curl -fsSL --max-time 20 https://packages.mozilla.org/apt/repo-signing-key.gpg -o "$AIR/etc/apt/keyrings/packages.mozilla.org.asc"; then
    gpg --batch --show-keys --with-colons "$AIR/etc/apt/keyrings/packages.mozilla.org.asc" | grep -q '^fpr:::::::::35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3:'
    chmod 644 "$AIR/etc/apt/keyrings/packages.mozilla.org.asc"
    echo "deb [signed-by=/etc/apt/keyrings/packages.mozilla.org.asc] https://packages.mozilla.org/apt mozilla main" \
        > "$AIR/etc/apt/sources.list.d/mozilla.list"
    cat > "$AIR/etc/apt/preferences.d/mozilla" <<'EOF'
Package: *
Pin: origin packages.mozilla.org
Pin-Priority: 1000
EOF
    if in_chroot apt-get -o APT::Update::Error-Mode=any update; then
        HAVE_MOZILLA=1
        log "Official Mozilla APT repository configured (native .deb Firefox)"
    else
        rm -f "$AIR/etc/apt/sources.list.d/mozilla.list" "$AIR/etc/apt/preferences.d/mozilla"
        in_chroot apt-get update
    fi
fi

# 3. Install Ubuntu LTS Kernel, Casper Live Boot, KDE Plasma 6, SDDM, Plymouth, Audio, Bluetooth, Network, PySide6
log "Installing Ubuntu LTS kernel, KDE Plasma 6, SDDM, PipeWire, NetworkManager, BlueZ & FurrOS dependencies..."
mapfile -t EXTRA_PKGS < <(grep -v '^\s*#' "$SRC/ubuntu/packages" | sed 's/\r$//' | sed '/^\s*$/d')
if (( HAVE_MOZILLA )); then
    EXTRA_PKGS+=(firefox firefox-l10n-ru firefox-l10n-pl firefox-l10n-es-es firefox-l10n-de)
else
    echo "Missing Firefox repository" >&2; exit 1
fi

# Resolve the complete set once, including virtual providers and conflicts.
# Querying every package separately repeatedly parsed the same APT indexes.
in_chroot apt-get dist-upgrade -y
in_chroot apt-get --simulate install "${EXTRA_PKGS[@]}" > "$WORK/apt-plan.log"
in_chroot apt-get install -y "${EXTRA_PKGS[@]}"
install -d "$AIR/usr/share/furros"
curl -fsSL --retry 3 --max-time 60 https://dl.flathub.org/repo/flathub.flatpakrepo -o "$AIR/usr/share/furros/flathub.flatpakrepo"
echo "3371dd250e61d9e1633630073fefda153cd4426f72f4afa0c3373ae2e8fea03a  $AIR/usr/share/furros/flathub.flatpakrepo" | sha256sum -c -

# Ensure dracut does not displace initramfs-tools + casper for Live ISO boot
if [[ -z $(compgen -G "$AIR/boot/initrd.img-*") ]]; then
    in_chroot update-initramfs -c -k all
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$WORK/target}"
cargo build --manifest-path "$SRC/bootloader/furrboot/Cargo.toml" --locked --release --target x86_64-unknown-uefi
FURRBOOT_EFI=$CARGO_TARGET_DIR/x86_64-unknown-uefi/release/furrboot.efi
test -s "$FURRBOOT_EFI"
bash "$SRC/tools/build-installer.sh" "$WORK/installer" "$CARGO_TARGET_DIR"

# 4. Overlay FurrOS files, Python applications, FurrBoot UEFI binaries, themes & assets
log "Overlaying FurrOS branding, themes, wallpapers, and applications..."
cp -rT "$SRC/profile/airootfs" "$AIR"
mkdir -p "$AIR/usr/lib/furros"
cp -rT "$SRC/ubuntu/overlay" "$AIR"
# Keep the boot chime separate from the desktop sound theme's login and logout events.
sounds="$AIR/usr/share/sounds/furros/stereo"
test -s "$sounds/boot.ogg"
for event in desktop-login desktop-logout; do
    test -s "$sounds/$event.ogg"
    ln -sf "$event.ogg" "$sounds/$event.oga"
done
bash "$SRC/ubuntu/stage-xfce-theme.sh" "$AIR"
install -Dm644 "$SRC/src/furros_language.py" "$AIR/usr/lib/furros/furros_language.py"
python3 "$SRC/tools/stage_update_center.py" "$AIR"
for helper in update_safety.sh update_journal.py; do
    cmp "$AIR/usr/lib/furros/update-center/$helper" "$SRC/src/update-center/$helper"
done
install -Dm755 "$AIR/usr/local/bin/furros-update" "$AIR/usr/lib/furros/update-center/furros-update-v1"
rm -f "$AIR/usr/share/furros/previews/deepin.png" "$AIR/usr/local/bin/furros-dde-wm-guard" \
      "$AIR/etc/systemd/user/"{furros-dde-wm-guard.service,furros-firstrun-dde.service,dde-session@x11.service.d/furros-wm-guard.conf}
# Shared tiling templates use Arch's path for the Polkit agent.
test -x "$AIR/usr/lib/policykit-1-gnome/polkit-gnome-authentication-agent-1"
mkdir -p "$AIR/usr/lib/polkit-gnome"
ln -sfn ../policykit-1-gnome/polkit-gnome-authentication-agent-1 "$AIR/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1"
for desktop in niri cosmic; do
    bash "$SRC/ubuntu/desktop-sources.sh" "$AIR" "$desktop"
done
# Several storage utilities live in sbin on Debian-family distributions.
for tool in blockdev blkid sfdisk fdisk parted partprobe swapoff sgdisk mkfs.fat mkfs.ext4 mkfs.btrfs ntfsresize ntfs-3g.probe cryptsetup wipefs mkswap losetup; do
    if [[ ! -e $AIR/usr/bin/$tool && -x $AIR/usr/sbin/$tool ]]; then
        ln -s "../sbin/$tool" "$AIR/usr/bin/$tool"
    fi
done
cp -r "$WORK/installer" "$AIR/usr/lib/furros/installer"
install -Dm755 "$WORK/installer/furros-installer" "$AIR/usr/local/bin/furros-installer"
mv "$AIR/usr/lib/furros/installer/furros-control-center" "$AIR/usr/local/bin/furros-control-center"
"$WORK/installer/furros-installer-backend" --verify-desktop-templates "$AIR/usr/share/furros/skel"
printf '%s\n' "$VERSION" > "$AIR/usr/share/furros/ubuntu-live"
printf '%s\n' "$VERSION" > "$AIR/usr/share/furros/build-version"
test -s "$AIR/usr/share/xsessions/xfce.desktop"
grep -qx 'Session=xfce.desktop' "$AIR/etc/sddm.conf.d/furros.conf"
install -Dm755 "$SRC/ubuntu/ram-live" "$AIR/etc/initramfs-tools/scripts/casper-premount/15furros_ram"
printf '%s\n' ntfs3 fuse >> "$AIR/etc/initramfs-tools/modules"
install -Dm755 "$SRC/ubuntu/install-apps" "$AIR/usr/lib/furros/install-apps"
install -Dm755 "$SRC/ubuntu/install-desktop" "$AIR/usr/lib/furros/install-desktop"
install -Dm644 "$SRC/src/installer/rust/ubuntu-desktops.tsv" "$AIR/usr/share/furros/ubuntu-desktops.tsv"
install -Dm755 "$SRC/ubuntu/target.sh" "$AIR/usr/lib/furros/ubuntu-target"

cp -r "$SRC/src/academy" "$AIR/usr/lib/furros/academy"
# Both Qt readers load each language's levels file after the basic course.
for lang in ru en pl es de; do
    cat "$SRC/ubuntu/academy-apt.js" >> "$AIR/usr/lib/furros/academy/web/content/$lang.levels.js"
done
sed -i 's/sudo pacman -Sc/sudo apt clean/g' "$AIR/usr/lib/furros/academy/furros_lapa.py"
test -s "$AIR/usr/lib/furros/drivers/furros_hw.py"
cp -r "$SRC/src/wallpapers" "$AIR/usr/lib/furros/wallpapers"
install -m 0644 -t "$AIR/usr/lib/furros/wallpapers" "$SRC/tools/furros_data/catalog.py" "$SRC/tools/furros_data/profile_config.py"
find "$AIR/usr/lib/furros" -name __pycache__ -prune -exec rm -rf {} +

chmod 755 "$AIR"/usr/local/bin/furros-* "$AIR"/etc/grub.d/*furros* \
    "$AIR"/usr/lib/systemd/user-environment-generators/60-furros-vm-graphics \
    "$AIR"/usr/lib/furros/{academy,wallpapers,drivers}/furros_*.py
# Pre-compile Python bytecode so FurrOS GUI tools start instantaneously on weak CPUs
in_chroot python3 -m compileall -q /usr/lib/furros

# Stage FurrBoot UEFI bootloader & efifs Btrfs/ext4 UEFI drivers into /usr/bin & /usr/lib/furrboot
if [[ -n $FURRBOOT_EFI && -f $FURRBOOT_EFI ]]; then
    log "Staging FurrBoot UEFI bootloader ($FURRBOOT_EFI) into system..."
    mkdir -p "$AIR/usr/lib/furrboot/drivers" "$AIR/usr/lib/furrboot/limine" \
             "$AIR/etc/kernel/postinst.d" "$AIR/etc/kernel/postrm.d"
    install -m644 "$FURRBOOT_EFI" "$AIR/usr/lib/furrboot/furrboot.efi"
    for drv in "$SRC/bootloader/vendor/efifs-1.13"/*_x64.efi; do
        [[ -f $drv ]] && install -m644 "$drv" "$AIR/usr/lib/furrboot/drivers/$(basename "$drv")"
    done
    [[ -f "$SRC/bootloader/furros/limine-furros.png" ]] && \
        install -m644 "$SRC/bootloader/furros/limine-furros.png" "$AIR/usr/lib/furrboot/limine/furros.png"
    for tool in furrboot-install furrboot-update furrboot-theme; do
        install -m755 "$SRC/bootloader/furros/$tool" "$AIR/usr/bin/$tool"
        sed -i 's/\r$//' "$AIR/usr/bin/$tool"
    done
    install -m755 "$SRC/ubuntu/kernel-furrboot" "$AIR/etc/kernel/postinst.d/zz-furrboot"
    sed -i 's/\r$//' "$AIR/etc/kernel/postinst.d/zz-furrboot"
    cp "$AIR/etc/kernel/postinst.d/zz-furrboot" "$AIR/etc/kernel/postrm.d/zz-furrboot"
    chmod 755 "$AIR/etc/kernel/postinst.d/zz-furrboot" "$AIR/etc/kernel/postrm.d/zz-furrboot"
fi

# Remove legacy Arch pacman hooks from Ubuntu rootfs and install APT Post-Invoke branding hook instead
rm -rf "$AIR/etc/pacman.d"
cat > "$AIR/etc/apt/apt.conf.d/90furros-branding" <<'EOF'
DPkg::Post-Invoke { "if [ -x /usr/local/bin/furros-brand ]; then /usr/local/bin/furros-brand || true; fi"; };
EOF

# Optional animated wallpapers & prebuilt packages (guarded so third-party builds never fail when absent)
mkdir -p "$AIR/usr/share/backgrounds/furros/animated" "$AIR/usr/share/furros/pkgs"
if compgen -G "/root/videos/out/anim-*" >/dev/null; then
    PYTHONPATH="$SRC/tools/furros_data" python3 -B - /root/videos/out "$AIR/usr/share/backgrounds/furros/animated" <<'EOF'
import hashlib
import json
import shutil
import sys
from pathlib import Path
from catalog import ANIMATED_STEMS

source, target = map(Path, sys.argv[1:])
manifest_file = target / "video-manifest.json"
manifest = json.loads(manifest_file.read_text())
for asset in source.glob("anim-*"):
    if asset.stem in ANIMATED_STEMS and asset.suffix in (".png", ".mp4"):
        shutil.copy(asset, target)
        if asset.suffix == ".mp4":
            with (target / asset.name).open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            manifest["videos"][asset.name] = {"size": asset.stat().st_size, "sha256": digest}
manifest_file.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
EOF
else
    log "Using bundled frames and the verified video catalog"
fi

# FurrOS cursor theme (use make_cursor.py if present, cached render if present, else clean Breeze cursor inheritance)
log "Configuring FurrOS cursor theme"
mkdir -p "$AIR/usr/share/icons"

if [[ ! -d "$AIR/usr/share/icons/FurrOS" ]]; then
    log "NOTE: tools/make_cursor.py not in repo — creating FurrOS cursor theme inheriting breeze_cursors"
    mkdir -p "$AIR/usr/share/icons/FurrOS"
    cat > "$AIR/usr/share/icons/FurrOS/index.theme" <<'EOF'
[Icon Theme]
Name=FurrOS
Comment=FurrOS cursor theme (Breeze fallback)
Inherits=breeze_cursors
EOF
    if [[ -d "$AIR/usr/share/icons/breeze_cursors/cursors" ]]; then
        ln -sf ../breeze_cursors/cursors "$AIR/usr/share/icons/FurrOS/cursors"
    fi
fi

# 5. Services, ZRAM, SDDM, NetworkManager, Bluetooth, Locale & Plymouth Initramfs
log "Configuring systemd services, zram, locales, SDDM, NetworkManager, Bluetooth & Plymouth..."
ln -sf furros-lapa-wave.png "$AIR/usr/share/backgrounds/furros/current.png"

# Lightweight RAM optimization: enable full-RAM compressed zram swap even on 2 GB potato PCs!
cat > "$AIR/etc/systemd/zram-generator.conf" <<'EOF'
[zram0]
zram-size = min(ram, 8192)
compression-algorithm = zstd
EOF

# Ensure NetworkManager manages all interfaces on Ubuntu desktop
mkdir -p "$AIR/etc/netplan"
rm -f "$AIR/etc/netplan"/*.yaml
cat > "$AIR/etc/netplan/01-network-manager-all.yaml" <<'EOF'
network:
  version: 2
  renderer: NetworkManager
EOF
chmod 600 "$AIR/etc/netplan/01-network-manager-all.yaml"

echo "/usr/bin/sddm" > "$AIR/etc/X11/default-display-manager"
rm -f "$AIR/etc/sddm.conf.d/50-ubuntu-budgie.conf"
chmod 644 "$AIR/etc/sddm.conf.d/furros.conf" 2>/dev/null || true
SD=$AIR/etc/systemd/system
mkdir -p "$SD/sysinit.target.wants" "$SD/multi-user.target.wants" "$SD/graphical.target.wants"
ln -sf /usr/lib/systemd/system/graphical.target "$SD/default.target"
ln -sf /usr/lib/systemd/system/sddm.service "$SD/display-manager.service"
ln -sf /usr/lib/systemd/system/NetworkManager.service "$SD/multi-user.target.wants/NetworkManager.service"
[[ -f "$AIR/usr/lib/systemd/system/bluetooth.service" ]] && \
    ln -sf /usr/lib/systemd/system/bluetooth.service "$SD/multi-user.target.wants/bluetooth.service"
ln -sf /etc/systemd/system/furros-liveuser.service "$SD/multi-user.target.wants/furros-liveuser.service"

# Potato-PC boot & background fluidity: disable boot-blocking wait-online and background APT/ModemManager lag
in_chroot systemctl disable NetworkManager-wait-online.service 2>/dev/null || true

mkdir -p "$AIR/etc/systemd/user/timers.target.wants"
ln -sf ../furros-update-check.timer "$AIR/etc/systemd/user/timers.target.wants/furros-update-check.timer"

# Security: ensure no SSH daemon runs on the Live ISO
rm -f "$SD/multi-user.target.wants/ssh.service" "$SD/multi-user.target.wants/sshd.service" "$SD/sshd.service"

echo "furros" > "$AIR/etc/hostname"
cat > "$AIR/etc/hosts" <<'EOF'
127.0.0.1 localhost
127.0.1.1 furros
::1       localhost ip6-localhost ip6-loopback
EOF

cat > "$AIR/etc/locale.gen" <<'EOF'
en_US.UTF-8 UTF-8
ru_RU.UTF-8 UTF-8
pl_PL.UTF-8 UTF-8
es_ES.UTF-8 UTF-8
de_DE.UTF-8 UTF-8
EOF
in_chroot locale-gen
printf 'LANG=ru_RU.UTF-8\n' > "$AIR/etc/default/locale"
printf 'LANG=ru_RU.UTF-8\n' > "$AIR/etc/locale.conf"
printf 'KEYMAP=us\n' > "$AIR/etc/vconsole.conf"

# Apply FurrOS identity & register FurrOS Lapa Plymouth splash theme before building initramfs
in_chroot /usr/local/bin/furros-brand

# Configure casper live username/hostname defaults
mkdir -p "$AIR/etc/casper.conf.d"
cat > "$AIR/etc/casper.conf" <<'EOF'
export USERNAME="furry"
export USERFULLNAME="Furry (live)"
export HOST="furros"
export BUILD_SYSTEM="Ubuntu"
export FLAVOUR="FurrOS"
EOF

log "Building Ubuntu initramfs with casper live-boot and FurrOS Plymouth Lapa splash..."
# FurrOS has a signed local APT archive, not a pool on the CD. Casper's
# cdrom-only cache step still reads /etc/apt/sources.list, blocking an
# offline boot on DNS and mirror retries. Leave the installed package intact.
cache_hook="$AIR/etc/initramfs-tools/hooks/furros-live-apt"
cat > "$cache_hook" <<'EOF'
#!/bin/sh
set -eu
[ "${1:-}" != prereqs ] || exit 0
test -n "$DESTDIR" && test "$DESTDIR" != / || exit 1
rm -f -- "$DESTDIR/scripts/casper-bottom/41apt_build_cache_cdrom"
EOF
chmod 755 "$cache_hook"
in_chroot update-initramfs -c -k all || in_chroot update-initramfs -u -k all

# 6. Build file manifest & signed local [furros] APT repository (.deb packages)
log "Generating FurrOS files.list and GPG signing key..."
(
  cd "$AIR"
  for alias in furros-about furros-customization furros-wallpapers-app furros-de; do
      ln -sfn furros-control-center "usr/local/bin/$alias"
  done
  for p in usr/share/furros/skel usr/local/bin/furros-customization usr/local/bin/furros-de usr/share/applications/furros-customization.desktop usr/share/furros/TERMS.md usr/lib/furros/academy usr/lib/furros/drivers usr/local/bin/furros-drivers usr/local/bin/furros-update \
           usr/local/bin/furros-report usr/local/bin/furros-report-gui usr/share/applications/furros-report.desktop \
           usr/local/bin/furros-brand usr/local/bin/furros-firstrun usr/local/bin/furros-wallpaper \
           usr/local/bin/furros-set-wallpaper usr/local/bin/furros-wallpapers-app usr/local/bin/furros-pacman-hint \
           usr/lib/furros/wallpapers usr/local/bin/furros-academy usr/local/bin/furros-welcome \
           usr/local/bin/furros-labwc-fix usr/local/bin/furros-about usr/local/bin/furros-lapa \
           usr/share/applications/furros-about.desktop etc/xdg/autostart/furros-lapa.desktop \
           etc/xdg/autostart/furros-wallpaper-cosmic.desktop etc/systemd/resolved.conf.d/80-furros-privacy.conf \
           usr/local/bin/furros-control-center usr/share/applications/furros-control-center.desktop usr/share/applications/furros-section-*.desktop \
           usr/lib/furros/install-apps usr/lib/furros/install-desktop etc/systemd/system/furros-apps.service \
           usr/lib/furros/furros_language.py usr/lib/furros/xfce-wallpaper.sh usr/lib/furros/update-center/center.py usr/lib/furros/update-center/release_channel.py usr/lib/furros/update-center/update_safety.sh usr/lib/furros/update-center/update_journal.py usr/lib/furros/update-center/furros-update-v1 usr/share/applications/furros-update-center.desktop \
           etc/apt/apt.conf.d/90furros-branding usr/share/furros-staya usr/share/furros usr/share/backgrounds/furros \
           usr/share/plymouth/themes/furros usr/share/grub/themes/furros usr/share/sddm/themes/furros \
           usr/share/themes/adw-gtk3-dark usr/share/doc/furros-branding/adw-gtk3 \
           usr/share/color-schemes/FurrOS.colors usr/share/konsole/FurrOS.profile usr/share/konsole/FurrOS.colorscheme \
           usr/share/fonts/furros usr/share/pixmaps/furros.png usr/share/pixmaps/furros-control-center.png usr/share/applications/furros-academy.desktop \
           usr/share/applications/furros-welcome.desktop usr/share/applications/furros-wallpapers.desktop \
           usr/share/plasma/shells/org.kde.plasma.desktop/contents/updates/furros-defaults.js \
           etc/xdg/autostart/furros-firstrun.desktop etc/xdg/autostart/furros-polkit-agent.desktop \
           etc/sysctl.d/80-furros-performance.conf etc/fonts/local.conf etc/firefox/pref/furros-smooth.js \
           etc/xdg/kdeglobals etc/xdg/kwinrc etc/xdg/baloofilerc \
           etc/grub.d/11_furros_safe_graphics etc/grub.d/45_furros_power etc/xdg/fastfetch etc/xdg/konsolerc \
           etc/xdg/ksplashrc etc/xdg/kcminputrc usr/share/icons/FurrOS usr/share/sounds/furros \
           etc/profile.d/furros-cursor.sh etc/profile.d/furros-terminal.sh etc/profile.d/furros-vm-graphics.sh \
           etc/profile.d/furros-desktop.sh usr/local/bin/furros-desktop \
           usr/lib/systemd/user-environment-generators/60-furros-vm-graphics usr/local/bin/furros-gpu-soft \
           usr/local/bin/furros-picom usr/share/plasma/look-and-feel/org.furros.desktop etc/furros/bashrc \
           usr/local/bin/furros-hypr-lua usr/share/wallpapers/FurrOS* usr/share/plasma/avatars/furros-* \
           usr/share/pixmaps/faces/furros-* etc/dconf/db/gdm.d/01-furros etc/dconf/profile/gdm \
           etc/systemd/user/furros-update-check.service \
           etc/systemd/user/furros-update-check.timer etc/systemd/user/timers.target.wants; do
      [[ -e $p ]] && echo "/$p"
  done
  for i in usr/share/icons/hicolor/*/apps/furros.png; do [[ -e $i ]] && echo "/$i"; done
) > "$AIR/usr/share/furros/files.list"

export FURROS_GPG_HOME=${FURROS_GPG_HOME:-$WORK/gnupg}
export GNUPGHOME=$FURROS_GPG_HOME
mkdir -p "$GNUPGHOME"
chmod 700 "$GNUPGHOME"
if [[ -n ${FURROS_PREBUILT_APT_REPO:-} ]]; then
    [[ -z ${FURROS_EXTERNAL_SIGNER:-}${FURROS_SIGN_KEY:-}${FURROS_ISO_KEY:-} ]]
    REPO_OUT=$(realpath -e -- "$FURROS_PREBUILT_APT_REPO")
    python3 -I - "$SRC/tools" "$REPO_OUT" <<'PY'
import sys
from pathlib import Path

sys.path.insert(0, sys.argv[1])
from update_feeds import check_names, verify_ubuntu

repo = Path(sys.argv[2])
check_names("ubuntu", [path.name for path in repo.iterdir()])
verify_ubuntu(repo)
PY
    FURROS_SIGN_KEY=5F0751FABFB70AB57362FFB4B72F620D0762C85A
    # This signs the CI image for smoke testing. The official package key stays
    # outside the runner, and all installed packages are authenticated above.
    gpg --batch --pinentry-mode loopback --passphrase '' \
        --quick-gen-key "FurrOS ISO Build Verification <community-build@furros.invalid>" ed25519 sign 2y
    FURROS_ISO_KEY=$(gpg --list-secret-keys --with-colons | awk -F: '/^fpr:/ {print $10; exit}')
elif [[ -n ${FURROS_EXTERNAL_SIGNER:-} ]]; then
    # Public certificates only. The signer may bridge to an isolated signing host.
    [[ $FURROS_EXTERNAL_SIGNER = /* && -x $FURROS_EXTERNAL_SIGNER ]]
    [[ ${FURROS_SIGN_KEY:-} =~ ^[A-F0-9]{40}$ && ${FURROS_ISO_KEY:-} =~ ^[A-F0-9]{40}$ ]]
    [[ $FURROS_SIGN_KEY != "$FURROS_ISO_KEY" ]]
    for role in REPO ISO; do
        variable=FURROS_${role}_PUBLIC_KEY
        key=${!variable:?public certificate required}
        expected=$FURROS_SIGN_KEY
        if [[ $role == ISO ]]; then expected=$FURROS_ISO_KEY; fi
        [[ $(gpg --batch --with-colons --show-keys "$key" | awk -F: '$1=="pub"{nextkey=1} $1=="fpr" && nextkey {print $10; nextkey=0}') == "$expected" ]]
        gpg --batch --import-options import-minimal --import "$key"
    done
elif [[ -z ${FURROS_SIGN_KEY:-} ]]; then
    log "Generating local Ed25519 signing key (FurrOS Ubuntu Development Build)..."
    gpg --batch --pinentry-mode loopback --passphrase '' \
        --quick-gen-key "FurrOS Ubuntu Development Build <community-build@furros.invalid>" ed25519 sign 2y
    FURROS_SIGN_KEY=$(gpg --list-secret-keys --with-colons | awk -F: '/^fpr:/ {print $10; exit}')
fi
export FURROS_SIGN_KEY
log "Signing key fingerprint: $FURROS_SIGN_KEY"

if [[ -z ${FURROS_PREBUILT_APT_REPO:-} ]]; then
    REPO_OUT=$WORK/apt-repo
    bash "$SRC/ubuntu/build_repo.sh" "$AIR" "$REPO_OUT"
fi
mkdir -p "$AIR/var/lib/furros/apt-repo" "$AIR/usr/share/keyrings"
rm -rf "$AIR/usr/share/furros/apt-repo" "$AIR/var/lib/furros/apt-repo"/*
cp -a "$REPO_OUT"/* "$AIR/var/lib/furros/apt-repo/"
ln -sfn /var/lib/furros/apt-repo "$AIR/usr/share/furros/apt-repo"
install -m644 "$REPO_OUT/furros-archive-keyring.gpg" "$AIR/usr/share/keyrings/furros-archive-keyring.gpg"
install -m644 "$REPO_OUT/furros-archive-keyring.gpg" "$AIR/usr/share/furros/furros-archive-keyring.gpg"
cat > "$AIR/etc/apt/sources.list.d/furros-local.list" <<'EOF'
deb [signed-by=/usr/share/keyrings/furros-archive-keyring.gpg] copy:/var/lib/furros/apt-repo ./
EOF
# Keep development builds confined to their local repository. Only the
# official key is allowed to subscribe an image to the public update channel.
if [[ $FURROS_SIGN_KEY == 5F0751FABFB70AB57362FFB4B72F620D0762C85A && $VERSION == 1.0-beta.4.6 ]]; then
    python3 -I "$SRC/tools/migration/channel_46.py" --write-apt "$AIR"
fi

for tool in xfce4-session unsquashfs grub-install update-initramfs sgdisk mkfs.fat cryptsetup btrfs ntfsresize efibootmgr; do
    in_chroot sh -ec 'command -v "$1"' _ "$tool"
done
# Register the staged files so APT can upgrade them and detect ownership conflicts.
in_chroot sh -ec 'dpkg -i /var/lib/furros/apt-repo/*.deb'
rm -f -- "$cache_hook"
for component in usr/local/bin/furros-control-center usr/lib/furros/update-center/center.py \
                 usr/local/bin/furros-update usr/lib/furros/update-center/release_channel.py \
                 usr/share/themes/adw-gtk3-dark/gtk-3.0/gtk.css \
                 usr/share/applications/furros-control-center.desktop usr/share/furros/build-version; do
    in_chroot dpkg-query -S "/$component" | grep -Eq '^furros-branding(:amd64)?: '
done
test -x "$AIR/usr/local/bin/furros-control-center"
test -x "$AIR/usr/lib/furros/update-center/center.py"
cmp "$AIR/usr/local/bin/furros-update" "$SRC/ubuntu/overlay/usr/local/bin/furros-update"
cmp "$AIR/usr/lib/furros/update-center/release_channel.py" "$SRC/src/update-center/release_channel.py"
# Record installed package manifest and verify dpkg consistency before cleaning APT cache
audit=$(in_chroot dpkg --audit)
[[ -z $audit ]] || { echo "$audit" >&2; exit 1; }
in_chroot dpkg-query -W -f='${Package}\t${Version}\n' > "$OUT/pkglist.x86_64.txt"

# Clean chroot caches & temporary files before SquashFS compression
rm -f "$AIR/usr/sbin/policy-rc.d"
in_chroot apt-get clean
rm -rf "$AIR/tmp"/* "$AIR/var/tmp"/* "$AIR/var/lib/apt/lists"/* "$AIR/var/log"/*.log
: > "$AIR/etc/machine-id"
cleanup_mounts

# 7. Extract Kernel + Casper Initrd & Compress Live SquashFS
# The build mirror must not become the only runtime source on installed machines.
python3 -I - "$SRC/tools/migration/channel_46.py" "$AIR" <<'PYTHON'
import runpy, sys
from pathlib import Path
root = Path(sys.argv[2]).resolve()
for path, data in runpy.run_path(sys.argv[1])["ubuntu_sources"]():
    target = root / path.relative_to("/")
    if target.resolve() != target:
        raise SystemExit(f"Unexpected symlink: {target}")
    target.write_bytes(data)
    target.chmod(0o644)
PYTHON

log "Preparing casper kernel, initrd, and compressing filesystem.squashfs (zstd)..."
mkdir -p "$ISO_DIR/casper" "$ISO_DIR/.disk" "$ISO_DIR/isolinux" "$ISO_DIR/boot/grub" \
         "$ISO_DIR/EFI/BOOT" "$ISO_DIR/EFI/FurrOS" "$ISO_DIR/loader/entries"

VMLINUZ=$(ls -1 "$AIR"/boot/vmlinuz-* | sort -V | tail -1)
KVER=${VMLINUZ#"$AIR/boot/vmlinuz-"}
INITRD="$AIR/boot/initrd.img-$KVER"
[[ -f $VMLINUZ && -f $INITRD ]] || { echo "FATAL: missing kernel ($VMLINUZ) or initrd ($INITRD)" >&2; exit 1; }
log "Using Ubuntu kernel: $KVER"
lsinitramfs "$INITRD" > "$WORK/initramfs-files.txt"
if grep -q 'scripts/casper-bottom/41apt_build_cache_cdrom$' "$WORK/initramfs-files.txt"; then
    echo "Unexpected network-dependent CD cache in the Live initramfs." >&2
    exit 1
fi

cp "$VMLINUZ" "$ISO_DIR/casper/vmlinuz"
cp "$INITRD" "$ISO_DIR/casper/initrd"
cp "$OUT/pkglist.x86_64.txt" "$ISO_DIR/casper/filesystem.manifest"
du -sx --block-size=1 "$AIR" | cut -f1 > "$ISO_DIR/casper/filesystem.size"

echo "FurrOS $VERSION (Ubuntu 26.04 LTS) - Release amd64 ($(date -u -d "@$SOURCE_DATE_EPOCH" +%Y%m%d))" > "$ISO_DIR/.disk/info"
touch "$ISO_DIR/ubuntu"

mksquashfs "$AIR" "$ISO_DIR/casper/filesystem.squashfs" \
    -comp zstd -Xcompression-level 15 -b 512K -noappend

# 8. Configure Bootloaders: UEFI (FurrBoot comic menu + GRUB fallback/Ventoy) & Legacy BIOS (Isolinux/Syslinux)
log "Configuring FurrBoot UEFI menu, GRUB Ventoy loopback menu, and Syslinux/Isolinux BIOS menu..."

cat > "$ISO_DIR/loader/furrboot.conf" <<'EOF'
# FurrBoot on the FurrOS Live medium (Ubuntu LTS kernel)
timeout 10
default 01-furros-live
lang ru
theme comic
tz-offset 0
EOF

cat > "$ISO_DIR/loader/loader.conf" <<'EOF'
timeout 10
default 01-furros-live.conf
EOF

cat > "$ISO_DIR/loader/entries/01-furros-live.conf" <<'EOF'
title    FurrOS Live
linux    /casper/vmlinuz
initrd   /casper/initrd
options  boot=casper loglevel=3 systemd.show_status=1 ---
furrboot-kind main
furrboot-subtitle Ubuntu LTS
EOF

cat > "$ISO_DIR/loader/entries/04-furros-splash.conf" <<'EOF'
title    FurrOS Live (анимация Лапы)
linux    /casper/vmlinuz
initrd   /casper/initrd
options  boot=casper quiet splash ---
furrboot-kind kernel
furrboot-when загрузка с анимацией Plymouth
EOF

cat > "$ISO_DIR/loader/entries/03-furros-safe.conf" <<'EOF'
title    FurrOS Live — безопасная графика
linux    /casper/vmlinuz
initrd   /casper/initrd
options  boot=casper nomodeset furros.live=safe ---
furrboot-kind safe
furrboot-when при чёрном экране запусти без видеодрайвера (nomodeset)
EOF

cat > "$ISO_DIR/loader/entries/02-furros-speech.conf" <<'EOF'
title    FurrOS Live (экранный диктор Orca)
linux    /casper/vmlinuz
initrd   /casper/initrd
options  boot=casper quiet splash access=v3 ---
furrboot-kind kernel
furrboot-when озвучивание экрана
EOF

# Build standalone GRUB EFI binary as fallback if FurrBoot is disabled via FURRBOOT_EFI=none
grub-mkstandalone \
    --format=x86_64-efi \
    --output="$WORK/grubx64.efi" \
    --locales="" \
    --fonts="" \
    "boot/grub/grub.cfg=/dev/stdin" <<'EOF'
search --set=root --file /.disk/info
configfile /boot/grub/grub.cfg
EOF

USED_FURRBOOT=no
if [[ -n $FURRBOOT_EFI && -f $FURRBOOT_EFI ]]; then
    install -m644 "$FURRBOOT_EFI" "$ISO_DIR/EFI/BOOT/BOOTX64.EFI"
    install -m644 "$FURRBOOT_EFI" "$ISO_DIR/EFI/FurrOS/furrboot.efi"
    install -m644 "$WORK/grubx64.efi" "$ISO_DIR/EFI/BOOT/GRUBX64.EFI"
    USED_FURRBOOT=yes
    log "UEFI primary bootloader: FurrBoot ($FURRBOOT_EFI)"
else
    install -m644 "$WORK/grubx64.efi" "$ISO_DIR/EFI/BOOT/BOOTX64.EFI"
    log "UEFI primary bootloader: GRUB2 standalone (FurrBoot binary not present)"
fi

# GRUB config + FurrOS GRUB theme (used by Ventoy loopback and GRUB EFI fallback)
mkdir -p "$ISO_DIR/boot/grub/themes"
cp -r "$SRC/profile/airootfs/usr/share/grub/themes/furros" "$ISO_DIR/boot/grub/themes/furros"
cat > "$ISO_DIR/boot/grub/grub.cfg" <<'EOF'
insmod all_video
insmod gfxterm
insmod png
terminal_output gfxterm
set timeout=10
set default=0
if [ -f /boot/grub/themes/furros/theme.txt ]; then
    set theme=/boot/grub/themes/furros/theme.txt
fi

menuentry "FurrOS Live (Ubuntu LTS)" {
    linux /casper/vmlinuz boot=casper loglevel=3 systemd.show_status=1 ${iso_path:+iso-scan/filename=${iso_path}} ---
    initrd /casper/initrd
}
menuentry "FurrOS Live (Plymouth Lapa splash)" {
    linux /casper/vmlinuz boot=casper quiet splash ${iso_path:+iso-scan/filename=${iso_path}} ---
    initrd /casper/initrd
}
menuentry "FurrOS Live (safe graphics, nomodeset)" {
    linux /casper/vmlinuz boot=casper nomodeset furros.live=safe ${iso_path:+iso-scan/filename=${iso_path}} ---
    initrd /casper/initrd
}
menuentry "FurrOS Live with speech (Orca)" {
    linux /casper/vmlinuz boot=casper quiet splash access=v3 ${iso_path:+iso-scan/filename=${iso_path}} ---
    initrd /casper/initrd
}
EOF
cp "$ISO_DIR/boot/grub/grub.cfg" "$ISO_DIR/boot/grub/loopback.cfg"

# Build El Torito / GPT FAT32 EFI System Partition image (efi.img) containing BOOTX64.EFI, loader/, AND casper/{vmlinuz,initrd}
# (Linux EFI stub reads initrd= from the same FAT partition that FurrBoot loaded vmlinuz from)
EFI_PAYLOAD=(
    "$ISO_DIR/EFI/BOOT/BOOTX64.EFI"
    "$ISO_DIR/loader/furrboot.conf"
    "$ISO_DIR/loader/loader.conf"
    "$ISO_DIR/loader/entries/"*.conf
    "$ISO_DIR/casper/vmlinuz"
    "$ISO_DIR/casper/initrd"
)
for optional in EFI/FurrOS/furrboot.efi EFI/BOOT/GRUBX64.EFI; do
    if [[ -f "$ISO_DIR/$optional" ]]; then
        EFI_PAYLOAD+=("$ISO_DIR/$optional")
    fi
done
EFI_BYTES=$(stat --format=%s -- "${EFI_PAYLOAD[@]}" | awk '{total += $1} END {printf "%.0f", total}')
# Reserve FAT tables, directory entries and cluster alignment overhead.
EFI_MB=$(( (EFI_BYTES + EFI_BYTES / 20 + 1048575) / 1048576 + 8 ))
(( EFI_MB < 48 )) && EFI_MB=48
EFI_IMG="$ISO_DIR/boot/grub/efi.img"
dd if=/dev/zero of="$EFI_IMG" bs=1M count="$EFI_MB" status=none
mkfs.vfat -F 32 -n "FURROS_EFI" "$EFI_IMG" >/dev/null
mmd -i "$EFI_IMG" ::/EFI ::/EFI/BOOT ::/EFI/FurrOS ::/loader ::/loader/entries ::/casper
mcopy -i "$EFI_IMG" "$ISO_DIR/EFI/BOOT/BOOTX64.EFI" ::/EFI/BOOT/BOOTX64.EFI
[[ -f "$ISO_DIR/EFI/FurrOS/furrboot.efi" ]] && mcopy -i "$EFI_IMG" "$ISO_DIR/EFI/FurrOS/furrboot.efi" ::/EFI/FurrOS/furrboot.efi
[[ -f "$ISO_DIR/EFI/BOOT/GRUBX64.EFI" ]] && mcopy -i "$EFI_IMG" "$ISO_DIR/EFI/BOOT/GRUBX64.EFI" ::/EFI/BOOT/GRUBX64.EFI
mcopy -i "$EFI_IMG" "$ISO_DIR/loader/furrboot.conf" ::/loader/furrboot.conf
mcopy -i "$EFI_IMG" "$ISO_DIR/loader/loader.conf" ::/loader/loader.conf
mcopy -i "$EFI_IMG" "$ISO_DIR/loader/entries"/*.conf ::/loader/entries/
mcopy -i "$EFI_IMG" "$ISO_DIR/casper/vmlinuz" ::/casper/vmlinuz
mcopy -i "$EFI_IMG" "$ISO_DIR/casper/initrd" ::/casper/initrd

# Legacy BIOS Isolinux / Syslinux boot menu with FurrOS splash.png
cp /usr/lib/ISOLINUX/isolinux.bin "$ISO_DIR/isolinux/"
for mod in ldlinux.c32 libcom32.c32 libutil.c32 vesamenu.c32 reboot.c32 poweroff.c32; do
    [[ -f "/usr/lib/syslinux/modules/bios/$mod" ]] && cp "/usr/lib/syslinux/modules/bios/$mod" "$ISO_DIR/isolinux/"
done
[[ -f "$SRC/profile/airootfs/usr/share/furros/splash.png" ]] && \
    cp "$SRC/profile/airootfs/usr/share/furros/splash.png" "$ISO_DIR/isolinux/splash.png"

cat > "$ISO_DIR/isolinux/isolinux.cfg" <<'EOF'
UI vesamenu.c32
MENU TITLE FurrOS 1.0 Live (Ubuntu LTS)
MENU BACKGROUND splash.png
TIMEOUT 100
DEFAULT furros

MENU COLOR border       30;44   #40ffffff #a0000000 std
MENU COLOR title        1;36;44 #ff7ff0f0 #00000000 std
MENU COLOR sel          7;37;40 #ff0e080b #ffff8cbe all
MENU COLOR unsel        37;44   #ffffecec #00000000 std
MENU COLOR timeout_msg  37;40   #ffc8aab4 #00000000 std
MENU COLOR timeout      1;37;40 #ff7ff0f0 #00000000 std

LABEL furros
  MENU LABEL FurrOS Live (x86_64, Ubuntu LTS)
  LINUX /casper/vmlinuz
  INITRD /casper/initrd
  APPEND boot=casper loglevel=3 systemd.show_status=1 ---

LABEL furrossplash
  MENU LABEL FurrOS Live (Plymouth Lapa splash)
  LINUX /casper/vmlinuz
  INITRD /casper/initrd
  APPEND boot=casper quiet splash ---

LABEL archsafe
  MENU LABEL FurrOS Live (safe graphics, nomodeset)
  LINUX /casper/vmlinuz
  INITRD /casper/initrd
  APPEND boot=casper nomodeset furros.live=safe ---

LABEL speech
  MENU LABEL FurrOS Live with speech (Orca)
  LINUX /casper/vmlinuz
  INITRD /casper/initrd
  APPEND boot=casper quiet splash access=v3 ---

LABEL reboot
  MENU LABEL Reboot
  COM32 reboot.c32

LABEL poweroff
  MENU LABEL Power Off
  COM32 poweroff.c32
EOF

# Generate MD5SUMS inside ISO for standard Ubuntu casper integrity checks
(cd "$ISO_DIR" && find . -type f ! -name md5sum.txt ! -path './isolinux/*' -print0 | xargs -0 md5sum > md5sum.txt)

# 9. Build Hybrid UEFI + BIOS Bootable ISO with xorriso
ISO_NAME="furros-ubuntu-$VERSION-x86_64.iso"
rm -f "$OUT/$ISO_NAME" "$OUT/$ISO_NAME.sha256" "$OUT/$ISO_NAME.sig"
log "Building hybrid UEFI + Legacy BIOS ISO ($OUT/$ISO_NAME)..."

xorriso -as mkisofs \
    -iso-level 3 \
    -full-iso9660-filenames \
    -volid "FURROS_10" \
    -appid "FurrOS Live (Ubuntu 26.04 LTS)" \
    -publisher "FurrOS <https://furros.xyz>" \
    -isohybrid-mbr /usr/lib/ISOLINUX/isohdpfx.bin \
    -eltorito-boot isolinux/isolinux.bin \
        -eltorito-catalog isolinux/boot.cat \
        -no-emul-boot -boot-load-size 4 -boot-info-table \
    -eltorito-alt-boot \
        -e boot/grub/efi.img \
        -no-emul-boot -isohybrid-gpt-basdat \
    -output "$OUT/$ISO_NAME" \
    "$ISO_DIR"

# 10. Checksums, GPG Signature, Public Key & Build Metadata
log "Generating SHA-256 checksum, GPG signature, and build metadata..."
cd "$OUT"
sha256sum "$ISO_NAME" > "$ISO_NAME.sha256"
iso_key=${FURROS_ISO_KEY:-$FURROS_SIGN_KEY}
if [[ -n ${FURROS_EXTERNAL_SIGNER:-} ]]; then
    "$FURROS_EXTERNAL_SIGNER" iso "$OUT/$ISO_NAME"
else
    gpg --batch --yes --detach-sign -u "$iso_key" "$ISO_NAME"
fi
sha256sum --strict -c "$ISO_NAME.sha256"
gpg --batch --status-fd=1 --verify "$ISO_NAME.sig" "$ISO_NAME" |
    awk -v expected="$iso_key" '$2=="VALIDSIG" && $NF==expected {n++} END {exit n!=1}'
gpg --armor --export "$iso_key" > "$OUT/furros-ubuntu.asc"

cat > "$OUT/build-info.txt" <<EOF
Build Date (UTC): $(date -u '+%Y-%m-%dT%H:%M:%SZ')
SOURCE_DATE_EPOCH: $SOURCE_DATE_EPOCH
Base Distribution: Ubuntu 26.04.1 LTS ($CODENAME)
Shipped Kernel: $KVER
ISO Filename: $ISO_NAME
ISO Volume Label: FURROS_10
UEFI Primary Bootloader: $([[ $USED_FURRBOOT == yes ]] && echo "FurrBoot ($FURRBOOT_EFI)" || echo "GRUB2 EFI")
BIOS Bootloader: ISOLINUX / Syslinux (hybrid MBR + El Torito)
Signing Key Fingerprint: $iso_key
APT Key Fingerprint: $FURROS_SIGN_KEY
Host Kernel: $(uname -r)
xorriso: $(xorriso -version 2>&1 | head -1)
mksquashfs: $(mksquashfs -version 2>&1 | head -1)
EOF

ls -lh "$OUT"
log "Done! Built $OUT/$ISO_NAME"
