#!/usr/bin/env bash
# Build the same tools for package preparation and for the Live filesystem.
set -euo pipefail

src=$(realpath "$(dirname "$0")/..")
base=$1
air=$(realpath "$2")
target=$(realpath -m "$3")
[[ -n $air && $air != / && -d $air/usr/local/bin && -d $air/usr/lib/furros ]] || {
    echo 'Expecting a staged FurrOS filesystem.' >&2
    exit 1
}
programs=(furros-session-report furros-report-gui furros-labwc-fix)
case "$base" in
    arch) programs+=(furros-dde-wm-guard furros-dde-dialog) ;;
    ubuntu) ;;
    *) echo 'Unsupported desktop base.' >&2; exit 1 ;;
esac
bins=()
for program in "${programs[@]}"; do
    bins+=(--bin "$program")
done
cargo build --manifest-path "$src/src/session-tools/Cargo.toml" --locked --release \
    --target-dir "$target" "${bins[@]}"
for program in "${programs[@]}"; do
    path=usr/local/bin
    if [[ $program == furros-dde-dialog ]]; then path=usr/lib/furros; fi
    install -m755 "$target/release/$program" "$air/$path/$program"
done
