#!/usr/bin/env bash
# Package the staging tree. Repository metadata and signing belong to build_repo.sh.
# A folder containing only these debs is not an APT channel.
set -euo pipefail
[[ $# == 3 ]] || exit 2
AIR=$(realpath -e -- "$1")
OUT=$(realpath -m -- "$2")
public_key=$(realpath -e -- "$3")
[[ $AIR != / && -s $public_key && -f $public_key && ! -L $2 && -s $AIR/usr/share/furros/files.list ]] || exit 1
VER=1.0.$(date -u -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m%d%H%M)
BUILD_VERSION=$(<"$AIR/usr/share/furros/build-version")
[[ $BUILD_VERSION =~ ^[0-9A-Za-z.-]+$ ]] || exit 1
B=$(mktemp -d -t furros-debbuild-XXXXXX)
trap 'rm -rf "$B"' EXIT
[[ ! -e $OUT ]] || exit 1
mkdir -p "$OUT"

mapfile -t ALL < <(sed 's|^/||' "$AIR/usr/share/furros/files.list")
DRIVERS=(usr/lib/furros/drivers usr/local/bin/furros-drivers)
STAYA=(usr/share/furros-staya)
ACADEMY=(usr/lib/furros/academy usr/local/bin/furros-academy usr/share/applications/furros-academy.desktop
         usr/local/bin/furros-welcome usr/share/applications/furros-welcome.desktop
         usr/local/bin/furros-about usr/local/bin/furros-lapa usr/share/applications/furros-about.desktop
         etc/xdg/autostart/furros-lapa.desktop)
WALLS=(usr/share/backgrounds/furros usr/lib/furros/wallpapers usr/local/bin/furros-set-wallpaper usr/local/bin/furros-wallpapers-app
       usr/share/applications/furros-wallpapers.desktop)
BRANDING=()
for p in "${ALL[@]}"; do
    [[ $p == usr/share/furros/ubuntu-live ]] && continue
    case "$p" in
        usr/lib/furros/drivers*|usr/local/bin/furros-drivers|usr/lib/furros/academy*|usr/local/bin/furros-academy|\
        usr/local/bin/furros-welcome|usr/share/applications/furros-academy.desktop|usr/share/applications/furros-welcome.desktop|usr/share/backgrounds/furros*|\
        usr/local/bin/furros-about|usr/local/bin/furros-lapa|usr/share/applications/furros-about.desktop|etc/xdg/autostart/furros-lapa.desktop|usr/share/furros-staya*|\
        usr/lib/furros/wallpapers*|usr/local/bin/furros-set-wallpaper|usr/local/bin/furros-wallpapers-app|usr/share/applications/furros-wallpapers.desktop) ;;
        etc/xdg/autostart/org.kde.discover.notifier.desktop) continue ;;
        usr/share/wallpapers/FurrOS*) WALLS+=("$p") ;;
        *) BRANDING+=("$p") ;;
    esac
done

mkdeb() { # name arch depends desc -- paths...
    local name=$1 arch=$2 deps=$3 desc=$4
    shift 4
    [[ ${1:-} == -- ]] && shift
    local d=$B/pkg-$name
    mkdir -p "$d/DEBIAN"
    for p in "$@"; do
        [[ -z $p || ! -e "$AIR/$p" ]] && continue
        mkdir -p "$d/$(dirname "$p")"
        cp -aT "$AIR/$p" "$d/$p"
    done
    find "$d" -path '*/usr/local/bin/*' -type f -exec chmod 755 {} + 2>/dev/null || true
    find "$d" -path '*/usr/bin/*' -type f -exec chmod 755 {} + 2>/dev/null || true
    find "$d" -name __pycache__ -prune -exec rm -rf {} + 2>/dev/null || true
    rm -f "$d/usr/share/backgrounds/furros/current.png" "$d/usr/share/furros/ubuntu-live"
    rm -rf "$d/usr/share/furros/pkgs" "$d/usr/share/furros/apt-repo" "$d/usr/share/furros/files.list"

    local helper
    if [[ $name == furros-wallpapers ]]; then
        for helper in furros-wallpaper-guard furros-wallpaper-assets; do
            test -x "$d/usr/lib/furros/wallpapers/$helper"
            [[ $(head -c4 "$d/usr/lib/furros/wallpapers/$helper") == $'\x7fELF' ]]
        done
    fi
    if [[ $name == furros-branding ]]; then
        for helper in furros-session-report furros-report-gui furros-labwc-fix; do
            test -x "$d/usr/local/bin/$helper" || { echo "Missing session tool: $helper" >&2; exit 1; }
        done
        [[ ! -e $d/usr/local/bin/furros-dde-wm-guard ]]
        if ! grep -aFq -- '--center-system' "$d/usr/local/bin/furros-control-center" ||
           ! grep -Fq -- '--center-system)' "$d/usr/local/bin/furros-update"; then
            echo "Incompatible Control Center and furros-update in furros-branding" >&2
            exit 1
        fi
    fi
    {
        echo "Package: $name"
        echo "Version: $VER"
        echo "Section: misc"
        echo "Priority: optional"
        echo "Architecture: $arch"
        [[ -n "$deps" ]] && echo "Depends: $deps"
        echo "Maintainer: FurrOS <community-build@furros.invalid>"
        echo "Homepage: https://furros.xyz"
        echo "Description: $desc"
    } > "$d/DEBIAN/control"

    if [[ $name == furros-academy ]]; then
        cat > "$d/DEBIAN/postinst" <<'HOOK'
#!/bin/sh
if [ "$1" = configure ] && [ -n "$2" ]; then
    /usr/lib/furros/academy/furros-tray-refresh || echo "FurrOS: tray refresh deferred until next login"
fi
HOOK
        chmod 755 "$d/DEBIAN/postinst"
    fi
    dpkg-deb --root-owner-group -Zxz --build "$d" "$OUT/${name}_${VER}_${arch}.deb" >/dev/null
}

# 1. furros-keyring
mkdir -p "$B/pkg-furros-keyring/DEBIAN" "$B/pkg-furros-keyring/usr/share/keyrings"
install -m644 "$public_key" "$B/pkg-furros-keyring/usr/share/keyrings/furros-archive-keyring.gpg"
cat > "$B/pkg-furros-keyring/DEBIAN/control" <<EOF
Package: furros-keyring
Version: $VER
Section: misc
Priority: optional
Architecture: all
Maintainer: FurrOS <community-build@furros.invalid>
Description: FurrOS APT repository signing keyring
EOF
dpkg-deb --root-owner-group -Zxz --build "$B/pkg-furros-keyring" "$OUT/furros-keyring_${VER}_all.deb" >/dev/null

# 2. FurrOS application & branding packages
mkdeb furros-drivers amd64 "libc6, libgcc-s1, pciutils, kmod" "FurrOS: detect and install graphics drivers (furros-drivers)" -- "${DRIVERS[@]}"
mkdeb furros-staya all "" "The FurrOS Pack: names of the supporters shown in About FurrOS" -- "${STAYA[@]}"
mkdeb furros-academy amd64 "libx11-6, libqt6widgets6, libqt6qml6, libqt6webchannel6, libqt6webenginewidgets6, furros-staya, furros-branding (= $VER)" "Lapa's School: the FurrOS built-in Linux textbook" -- "${ACADEMY[@]}"
mkdeb furros-branding amd64 "pkexec, bash, ca-certificates, curl, fonts-noto-cjk, gpgv, python3, libqt6widgets6, libqt6webenginewidgets6, libqt6svg6, qt6-qpa-plugins, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon-x11-0, libgl1" "FurrOS Control Center, themes, boot splash, login screen, fonts and settings" -- "${BRANDING[@]}"
mkdeb furros-wallpapers amd64 "libc6, libgcc-s1, pkexec, furros-branding (= $VER)" "FurrOS wallpaper assets and Control Center shortcuts" -- "${WALLS[@]}"

# 3. furrboot (.deb package with furrboot.efi, efifs Btrfs+ext4 UEFI drivers, furrboot-install/update/theme, kernel hooks)
if [[ -f "$AIR/usr/lib/furrboot/furrboot.efi" ]]; then
    mkdeb furrboot amd64 "bash, efibootmgr, dosfstools" "FurrBoot UEFI graphical comic-spread boot menu for FurrOS" -- \
        usr/bin/furrboot-install usr/bin/furrboot-update usr/bin/furrboot-theme \
        usr/lib/furrboot etc/kernel/postinst.d/zz-furrboot etc/kernel/postrm.d/zz-furrboot
fi
