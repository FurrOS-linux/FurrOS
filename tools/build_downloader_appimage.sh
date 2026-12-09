#!/usr/bin/env bash
# FurrOS Downloader for Linux as an AppImage. Runs in the builder VM (as root).
# Built inside a prepared Ubuntu 22.04 chroot (glibc 2.35): an AppImage only runs on systems with the same or a
# newer glibc than the one it was built on (docs.appimage.org, best practices), and the builder's Arch is too new.
# Inside the chroot, /root/venv supplies PySide6 and PyInstaller and /root/dl contains the sources.
# Usage: FURROS_APPIMAGE_CHROOT=/path/to/jammy bash tools/build_downloader_appimage.sh [NAME]
set -euo pipefail
NAME=${1:-FurrOS-Downloader}
J=$(realpath -e -- "${FURROS_APPIMAGE_CHROOT:?Set the path to the prepared Ubuntu chroot}")
[[ $J != / && -x $J/bin/bash ]] || exit 1
REPO=$(realpath "$(dirname "$0")/..")
OUT=${FURROS_DOWNLOADER_OUTPUT:-"$REPO/build-dl/out"}
tool_source=$(realpath -e -- "${APPIMAGETOOL_PATH:?Set the path to a verified appimagetool AppImage}")
: "${APPIMAGETOOL_SHA256:?Set the independently verified appimagetool SHA-256}"
[[ -f $tool_source && $NAME =~ ^[a-zA-Z0-9._-]+$ && $APPIMAGETOOL_SHA256 =~ ^[a-fA-F0-9]{64}$ ]] || exit 1
W=$(mktemp -d)
trap 'rm -rf -- "$W"' EXIT
TOOL=$W/appimagetool.AppImage
install -m 700 -- "$tool_source" "$TOOL"
[[ "$(sha256sum < "$TOOL" | cut -d ' ' -f1)" == "${APPIMAGETOOL_SHA256,,}" ]] || exit 1
unshare --mount --propagation private -- bash -e -c '
    root=$1
    for m in proc sys dev; do
        mountpoint -q "$root/$m" || mount --rbind "/$m" "$root/$m"
    done
    exec chroot "$root" /bin/bash -s
' furros-appimage "$J" <<'CHROOT'
set -e
/root/venv/bin/python -c 'import certifi'
cd /root/dl
rm -rf build dist
/root/venv/bin/pyinstaller --noconfirm --onedir --windowed --hidden-import certifi --name furros-downloader \
    --add-data assets:assets furros_downloader_gui.py >/root/pyinstaller.log 2>&1 || { tail -20 /root/pyinstaller.log; exit 1; }
CHROOT
A=$W/AppDir
mkdir -p "$A/usr/lib" "$A/usr/share/icons/hicolor/256x256/apps"
cp -r "$J/root/dl/dist/furros-downloader" "$A/usr/lib/"
python - "$J/root/dl/assets/paw.png" "$A/furros-downloader.png" <<'EOF'
import sys
from PIL import Image
Image.open(sys.argv[1]).convert("RGBA").resize((256, 256)).save(sys.argv[2])
EOF
cp "$A/furros-downloader.png" "$A/usr/share/icons/hicolor/256x256/apps/"
cat > "$A/furros-downloader.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=FurrOS Downloader
Comment=Download FurrOS and write it to a USB stick
Exec=furros-downloader
Icon=furros-downloader
Categories=Utility;
Terminal=false
EOF
cat > "$A/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/lib/furros-downloader/furros-downloader" "$@"
EOF
chmod +x "$A/AppRun"
mkdir -p "$OUT"
appimage=$NAME-x86_64.AppImage
ARCH=x86_64 "$TOOL" --appimage-extract-and-run "$A" "$W/$appimage" > "$W/appimagetool.log" 2>&1 || { tail -20 "$W/appimagetool.log"; exit 1; }
install -m 755 -- "$W/$appimage" "$OUT/$appimage"
printf '%s\n' "$OUT/$appimage"
