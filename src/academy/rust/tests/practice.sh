#!/usr/bin/env bash
# Requires Qt6, a C++ compiler, pkg-config and xvfb-run.
set -euo pipefail

cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
read -r -a flags <<< "$(pkg-config --cflags Qt6Widgets Qt6Test Qt6Qml)"
read -r -a libs <<< "$(pkg-config --libs Qt6Widgets Qt6Test Qt6Qml)"
"$(pkg-config --variable=libexecdir Qt6Core)/moc" "../qt/reader.cpp" -o "$work/reader.moc"
"${CXX:-c++}" -std=c++17 -fPIC "-I$work" "${flags[@]}" practice.cpp -o "$work/test" "${libs[@]}"
for screen in 640x444 800x545 1280x720; do
    QT_QPA_PLATFORM=xcb xvfb-run -a -s "-screen 0 ${screen}x24 -extension RANDR -extension GLX -nolisten tcp" \
        "$work/test" ../../web
done

if [[ ${1:-} == --web ]]; then
    read -r -a flags <<< "$(pkg-config --cflags Qt6WebEngineWidgets)"
    read -r -a libs <<< "$(pkg-config --libs Qt6WebEngineWidgets)"
    "${CXX:-c++}" -std=c++17 -fPIC "${flags[@]}" web.cpp -o "$work/web" "${libs[@]}"
    # Match the software WebEngine path used on legacy GPUs. This X server has no GLX.
    QTWEBENGINE_CHROMIUM_FLAGS="${QTWEBENGINE_CHROMIUM_FLAGS:-} --disable-gpu" \
    QT_QPA_PLATFORM=xcb xvfb-run -a -s "-screen 0 640x444x24 -extension RANDR -extension GLX -nolisten tcp" \
        "$work/web" ../../web
fi
