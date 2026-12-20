#!/usr/bin/env bash
# Build the FurrOS Downloader Arch package from this checkout.
# Usage: bash tools/build_downloader_pkg.sh [--testers]
set -euo pipefail
SCRIPT=$(realpath -- "$0")
if (( EUID == 0 )); then
    builder=${FURROS_BUILD_USER:-builder}
    [[ $(id -u "$builder") != 0 ]] || exit 1
    exec runuser -u "$builder" -- bash "$SCRIPT" "$@"
fi
REPO=$(realpath "$(dirname "$SCRIPT")/..")
SRC=$REPO/src/downloader
OUT=${FURROS_DOWNLOADER_OUTPUT:-"$REPO/build-dl/out"}
NAME=furros-downloader
B=$(mktemp -d)
trap 'rm -rf -- "$B"' EXIT
mkdir -p "$OUT"
cp -r "$SRC" "$B/src-files"
rm -rf "$B/src-files/__pycache__" "$B/src-files/preview.png" "$B/src-files/furros_dl_build.py"
case ${1:-} in
    --testers)
        NAME=furros-downloader-testers
        testers_repo=${FURROS_TESTERS_REPO:?Set FURROS_TESTERS_REPO to the private owner/repository}
        [[ $testers_repo =~ ^[a-zA-Z0-9-]+/[a-zA-Z0-9._-]+$ ]] || exit 1
        printf 'REPO = "%s"\n' "$testers_repo" > "$B/src-files/furros_dl_build.py"
        ;;
    "") ;;
    *) printf 'Usage: %s [--testers]\n' "$SCRIPT" >&2; exit 2 ;;
esac
python - "$B" <<'EOF'
import sys
from PIL import Image
Image.open(sys.argv[1] + "/src-files/assets/paw.png").convert("RGBA").resize((256, 256)).save(sys.argv[1] + "/icon.png")
EOF
cat > "$B/PKGBUILD" <<EOF
pkgname=$NAME
pkgver=1.0.r$(date +%Y%m%d%H%M)
pkgrel=1
pkgdesc="Downloads the FurrOS ISO, checks it and writes it to a USB stick"
arch=(any)
url="https://furros.xyz"
license=(GPL-3.0-or-later)
depends=(python pyside6 polkit)
provides=(furros-downloader)
conflicts=(furros-downloader furros-downloader-testers)
options=(!strip !debug)
package() {
    local lib="\$pkgdir/usr/lib/furros-downloader"
    install -d "\$lib" "\$pkgdir/usr/bin"
    cp -r "\$startdir/src-files/assets" "\$lib/"
    install -m644 "\$startdir"/src-files/*.py "\$lib/"
    install -m755 "\$startdir/src-files/furros-downloader" "\$lib/furros-downloader"
    printf '#!/bin/sh\nexec python3 /usr/lib/furros-downloader/furros-downloader "\$@"\n' > "\$pkgdir/usr/bin/furros-downloader"
    chmod 755 "\$pkgdir/usr/bin/furros-downloader"
    printf '#!/bin/sh\nexec python3 /usr/lib/furros-downloader/furros_downloader_gui.py "\$@"\n' > "\$pkgdir/usr/bin/furros-downloader-gui"
    chmod 755 "\$pkgdir/usr/bin/furros-downloader-gui"
    install -Dm644 "\$startdir/icon.png" "\$pkgdir/usr/share/icons/hicolor/256x256/apps/furros-downloader.png"
    install -Dm644 /dev/stdin "\$pkgdir/usr/share/applications/furros-downloader.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=FurrOS Downloader
Comment=Download FurrOS and write it to a USB stick
Exec=furros-downloader-gui
Icon=furros-downloader
Categories=Utility;
Terminal=false
DESKTOP
}
EOF
(cd "$B" && PKGDEST=$B makepkg --nodeps --noconfirm > "$B/makepkg.log" 2>&1) || { tail -20 "$B/makepkg.log"; exit 1; }
for package in "$B"/*.pkg.tar.zst; do
    install -m 644 -- "$package" "$OUT/${package##*/}"
    printf '%s\n' "$OUT/${package##*/}"
done
