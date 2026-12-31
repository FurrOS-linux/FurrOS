#!/usr/bin/env bash
# Resolve every installer desktop with and without application bundles.
#   sudo bash tools/check-packages.sh
#   bash tools/check-packages.sh --cached /path/to/sync
set -euo pipefail
SRC=$(realpath "$(dirname "$0")/..")
TMP=$(mktemp -d)
trap 'rm -rf -- "$TMP"' EXIT
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$TMP/target}"
export FURROS_CHECK_CONFIG="$TMP/pacman.conf" FURROS_CHECK_DB="$TMP/db"
mkdir -p "$FURROS_CHECK_DB/sync"
if [[ $# == 2 && $1 == --cached ]]; then
    # Use a copy so pacman never creates a lock or local database beside the input.
    printf '[options]\nArchitecture = auto\nSigLevel = Required DatabaseOptional\n' > "$FURROS_CHECK_CONFIG"
    for repo in core extra multilib; do
        printf '[%s]\n' "$repo" >> "$FURROS_CHECK_CONFIG"
        cp -- "$2/$repo.db" "$FURROS_CHECK_DB/sync/"
        if [[ -f $2/$repo.db.sig ]]; then
            cp -- "$2/$repo.db.sig" "$FURROS_CHECK_DB/sync/"
        fi
    done
elif [[ $# == 0 ]]; then
    cp /etc/pacman.conf "$FURROS_CHECK_CONFIG"
    grep -q '^\[multilib\]' "$FURROS_CHECK_CONFIG" || printf '\n[multilib]\nInclude = /etc/pacman.d/mirrorlist\n' >> "$FURROS_CHECK_CONFIG"
    # DownloadUser needs to traverse the temporary directories to reach the sync cache.
    chmod 0711 "$TMP" "$FURROS_CHECK_DB"
    pacman --config "$FURROS_CHECK_CONFIG" --dbpath "$FURROS_CHECK_DB" --logfile "$TMP/pacman.log" -Sy >/dev/null
else
    echo "Usage: $0 [--cached SYNC_DIRECTORY]" >&2
    exit 2
fi
cargo test --locked --manifest-path "$SRC/src/installer/rust/Cargo.toml" --bin furros-installer-backend \
    package_plan::profiles::resolve_profiles -- --ignored --exact --nocapture | tee "$TMP/result"
grep -Eq '^PACKAGE CHECK DONE: 0 failed, [1-9][0-9]* checked$' "$TMP/result"
