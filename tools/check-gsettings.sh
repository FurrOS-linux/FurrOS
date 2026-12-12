#!/usr/bin/env bash
# Every gsettings key furros-firstrun writes, checked against the schemas of today's Arch packages (downloaded,
# not installed): the key must exist and the value must be in its range (enums such as picture-options,
# accent-color). A key that no longer exists makes gsettings fail silently in firstrun (it runs quietly).
#   bash tools/check-gsettings.sh   (in the builder, as root)
set -uo pipefail
W=$(mktemp -d) || exit 1
trap 'rm -rf -- "$W"' EXIT
mkdir -p "$W/db" "$W/cache" "$W/x" "$W/schemas" || exit 1
# DownloadUser needs to traverse the temporary directories to reach its downloads.
chmod 0711 "$W" "$W/db" || exit 1
chmod 0755 "$W/cache" || exit 1
pacman_args=(--dbpath "$W/db")
pacman "${pacman_args[@]}" -Sy >/dev/null || exit 1
PKGS="gsettings-desktop-schemas gsettings-system-schemas cinnamon-desktop xapp mate-desktop marco mate-settings-daemon mate-control-center libmatekbd"
for p in $PKGS; do
    pacman "${pacman_args[@]}" -Sw --noconfirm --nodeps --nodeps --cachedir "$W/cache" "$p" >/dev/null || exit 1
done
for f in "$W"/cache/*.pkg.tar.zst; do
    [[ -f $f ]] || continue
    # Packages without schemas do not match the archive selector.
    bsdtar -xf "$f" -C "$W/x" 'usr/share/glib-2.0/schemas/*' 2>/dev/null
done
cp "$W"/x/usr/share/glib-2.0/schemas/* "$W/schemas/" || exit 1
glib-compile-schemas --strict "$W/schemas" || exit 1
G=(env XDG_DATA_DIRS="$W/empty" GSETTINGS_SCHEMA_DIR="$W/schemas" gsettings --schemadir "$W/schemas")
FAILS=0
chk() { # schema key value
    if ! "${G[@]}" list-keys "$1" 2>/dev/null | grep -Fx "$2" >/dev/null; then echo "FAIL $1 $2: no such key"; FAILS=$((FAILS+1)); return; fi
    local r
    if ! r=$("${G[@]}" range "$1" "$2" 2>/dev/null); then echo "FAIL $1 $2: cannot read range"; FAILS=$((FAILS+1)); return; fi
    if [[ $r == enum* ]] && ! grep -qx "'$3'" <<<"$(tail -n +2 <<<"$r")"; then
        echo "FAIL $1 $2: '$3' not in: $(tail -n +2 <<<"$r" | tr '\n' ' ')"; FAILS=$((FAILS+1)); return
    fi
    echo "PASS $1 $2 = $3"
}
for s in org.gnome.desktop.background org.cinnamon.desktop.background; do
    chk $s picture-uri x; chk $s picture-options zoom
done
chk org.gnome.desktop.background picture-uri-dark x
for s in org.gnome.desktop.interface org.cinnamon.desktop.interface; do
    chk $s gtk-theme x; chk $s icon-theme x; chk $s font-name x; chk $s cursor-theme x
done
chk org.gnome.desktop.interface color-scheme prefer-dark
chk org.gnome.desktop.interface accent-color pink
chk org.gnome.desktop.screensaver picture-uri x
chk org.gnome.desktop.sound theme-name x
chk org.cinnamon.desktop.sound theme-name x
chk org.x.apps.portal color-scheme prefer-dark
chk org.mate.background picture-filename x
chk org.mate.background picture-options zoom
chk org.mate.interface gtk-theme x
chk org.mate.interface icon-theme x
chk org.mate.Marco.general theme x
chk org.mate.peripherals-mouse cursor-theme x
chk org.mate.sound theme-name x
# Deepin 25 is set over D-Bus (org.deepin.dde.Appearance1), not gsettings
echo "GSETTINGS CHECK DONE: $FAILS failed"
(( FAILS == 0 ))
