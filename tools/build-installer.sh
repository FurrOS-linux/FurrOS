#!/usr/bin/env bash
# Build the same installer payload for component testing and the Live profile.
set -euo pipefail
src=$(realpath "$(dirname "$0")/../src/installer")
legacy=$(find "$src" -type d -name target -prune -o -type f \( -name '*.py' -o -name '*.pyc' -o -name '*.pyo' -o -name '*.pyw' \) -print -quit)
[[ -z $legacy ]] || { echo "Unexpected Python file in Live installer: $legacy" >&2; exit 1; }
out=${1:?Pass a new installer directory}
target=$(realpath -m "${2:?Pass a Cargo target directory}")
[[ ! -e $out && ! -L $out ]] || { echo "Installer destination must be new" >&2; exit 1; }
mkdir -p -- "$out"
[[ $# == 2 ]] || exit 2
for project in ui rust; do
    cargo build --locked --release --manifest-path "$src/$project/Cargo.toml" --target-dir "$target"
done
for binary in furros-installer furros-installer-backend furros-control-center; do
    [[ $(head -c 4 "$target/release/$binary") == $'\x7fELF' ]] || { echo "Expected native Linux executable: $binary" >&2; exit 1; }
    install -m 0755 "$target/release/$binary" "$out/"
done
"$out/furros-installer-backend" --version | grep -F 'protocol=1'
