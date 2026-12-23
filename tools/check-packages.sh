#!/usr/bin/env bash
# Every desktop of the installer, with every app bundle: can pacman resolve the whole package list today?
# Catches renamed/removed packages and conflicts before a real install does. Runs in the builder as root
# Multilib is enabled in a private pacman.conf for the 32-bit gaming packages.
#   bash tools/check-packages.sh
set -uo pipefail
SRC=$(realpath "$(dirname "$0")/..")
TMP=$(mktemp -d) || exit 1
trap 'rm -rf -- "$TMP"' EXIT
export CARGO_TARGET_DIR="$TMP/target"
cargo build --locked --manifest-path "$SRC/src/installer/rust/Cargo.toml" || exit 1
CONF=$TMP/pacman.conf
DB=$TMP/db
cp /etc/pacman.conf "$CONF"
grep -q '^\[multilib\]' "$CONF" || printf '\n[multilib]\nInclude = /etc/pacman.d/mirrorlist\n' >> "$CONF"
mkdir -p "$DB" || exit 1
# DownloadUser needs to traverse the temporary directories to reach the sync cache.
chmod 0711 "$TMP" "$DB" || exit 1
pacman --config "$CONF" --dbpath "$DB" -Sy >/dev/null || { echo "FAIL pacman -Sy"; exit 1; }
FAILS=0
apps=$(python3 -c 'import sys; sys.path.insert(0,sys.argv[1]); import catalog; print(" ".join(b["id"] for b in catalog.APP_BUNDLES if b["id"] not in ("browser-none","aur","snapshots")))' "$SRC/tools/furros_data") || exit 1
desktops=$(python3 -c 'import sys; sys.path.insert(0,sys.argv[1]); import catalog; print(" ".join(d["id"] for d in catalog.DESKTOPS))' "$SRC/tools/furros_data") || exit 1
for de in $desktops; do
    for lang in ru pl; do
        plan=$TMP/plan.json
        python3 - "$de" "$lang" "$apps" > "$plan" <<'EOF'
import json, sys
de, lang, apps = sys.argv[1], sys.argv[2], sys.argv[3].split()
print(json.dumps({"desktop": de, "apps": apps, "ui_lang": lang, "kernel": "linux", "filesystem": "btrfs",
                  "wallpaper_video": "anim-kiss-me.mp4", "encrypt": True}))
EOF
        pk=$("$CARGO_TARGET_DIR/debug/furros-installer-backend" --list-packages "$plan") || exit 1
        # the FurrOS packages themselves come from [furros], not from Arch
        pk=$(tr ' ' '\n' <<<"$pk" | grep -v '^furros-' | grep -v '^$' | tr '\n' ' ')
        if ! out=$(pacman --config "$CONF" --dbpath "$DB" -Sp --print-format '%n' $pk 2>&1 >/dev/null); then
            echo "FAIL $de ($lang): $out" | head -5
            FAILS=$((FAILS + 1))
        else echo "PASS $de ($lang): $(wc -w <<<"$pk") packages resolve"; fi
    done
done
echo "PACKAGE CHECK DONE: $FAILS failed"
(( FAILS == 0 ))
