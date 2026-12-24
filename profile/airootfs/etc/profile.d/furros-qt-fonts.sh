# shellcheck shell=sh
# Also cover login shells and desktops which start applications directly.
if [ -z "${QT_QPA_FONTDIR:-}" ] && [ -r /usr/share/fonts/TTF/DejaVuSans.ttf ]; then
    export QT_QPA_FONTDIR=/usr/share/fonts/TTF
fi
