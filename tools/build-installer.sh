#!/usr/bin/env bash
# Build the same installer payload for component testing and the Live profile.
set -euo pipefail
src=$(realpath "$(dirname "$0")/../src/installer")
out=${1:?Pass a new installer directory}
target=$(realpath -m "${2:?Pass a Cargo target directory}")
[[ ! -e $out && ! -L $out ]] || { echo "Installer destination must be new" >&2; exit 1; }
mkdir -p -- "$out"
for module in "$src"/*.py; do
    [[ $module == */furros_installer.py ]] && continue
    install -m 0644 "$module" "$out/"
done
if [[ ${3:-} == --python-only ]]; then
    # Generating package inputs only needs the shared catalog and terms.
    exit 0
fi
[[ $# == 2 ]] || exit 2
for project in ui rust; do
    cargo build --locked --release --manifest-path "$src/$project/Cargo.toml" --target-dir "$target"
done
for binary in furros-installer furros-installer-backend; do
    install -m 0755 "$target/release/$binary" "$out/"
done
"$out/furros-installer-backend" --version | grep -F 'protocol=1'
