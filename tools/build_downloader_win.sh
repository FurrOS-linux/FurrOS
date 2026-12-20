#!/usr/bin/env bash
# FurrOS Downloader for Windows, using PyInstaller and PySide6 from the checkout's venv.
#   bash tools/build_downloader_win.sh [--testers]    --testers: the window looks in the private testers repository
# Output: build-dl/out/FurrOS-Downloader[-testers].exe
set -euo pipefail
cd "$(dirname "$0")/.."
PY=venv/Scripts/python.exe
NAME=FurrOS-Downloader
W=build-dl/win
rm -rf "$W" && mkdir -p "$W" build-dl/out
for module in src/downloader/furros_downloader_gui.py src/downloader/furros_dl_*.py; do
    [[ $module == */furros_dl_build.py ]] || cp "$module" "$W/"
done
cp -r src/downloader/assets "$W/assets"
if [[ ${1:-} == --testers ]]; then
    testers_repo=${FURROS_TESTERS_REPO:?Set FURROS_TESTERS_REPO to the private owner/repository}
    [[ $testers_repo =~ ^[a-zA-Z0-9-]+/[a-zA-Z0-9._-]+$ ]] || exit 1
    printf 'REPO = "%s"\n' "$testers_repo" > "$W/furros_dl_build.py"
    NAME=$NAME-testers
elif [[ -n ${1:-} ]]; then
    printf 'Usage: %s [--testers]\n' "$0" >&2
    exit 2
fi
"$PY" -c "from PIL import Image; Image.open('$W/assets/paw.png').convert('RGBA').save('$W/paw.ico', sizes=[(16,16),(32,32),(48,48),(64,64),(128,128),(256,256)])"
cd "$W"
HERE=$(pwd -W)  # PyInstaller resolves paths against the .spec folder: give it absolute Windows paths
../../$PY -m PyInstaller --noconfirm --onefile --windowed --hidden-import certifi --name "$NAME" --icon "$HERE/paw.ico" \
    --add-data "$HERE/assets;assets" --distpath ../out --workpath work --specpath work furros_downloader_gui.py
ls -la "../out/$NAME.exe"
