#!/usr/bin/env bash
# Verify the published 4.7 launcher, then embed its exact bytes. No network or root.
set -euo pipefail
export LC_ALL=C
[[ $# == 2 ]] || { echo "Usage: $0 SIGNED_INPUT NEW_LAUNCHER" >&2; exit 2; }
here=$(dirname "$(realpath "$0")")
previous=$(realpath -e "$1")/FurrOS-Migrate-to-4.7.sh
output=$2
[[ ! -e $output && ! -L $output && -f $previous && -f $previous.sig ]]
umask 077
tmp=$(mktemp -d "$(dirname -- "$output")/.furros-build.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
cp -- "$previous" "$tmp/bridge"
cp -- "$previous.sig" "$tmp/bridge.sig"
sha=4354c00486e6f9c82ba581055285017df6cb140762c08df29d76aaa40f0e208c
grep -Fxq "readonly bridge_hash=$sha" "$here/beta5.sh"
printf '%s  %s\n' "$sha" "$tmp/bridge" | sha256sum --strict --check --status
gpg --no-options --homedir "$tmp" --batch -o "$tmp/iso.gpg" --dearmor "$here/../furros-iso-signing-public.asc"
gpgv --homedir "$tmp" --status-fd 1 --keyring "$(realpath "$tmp/iso.gpg")" "$tmp/bridge.sig" "$tmp/bridge" > "$tmp/status"
grep -Eq '^\[GNUPG:\] VALIDSIG 37B416746728B351E93F41265FFA17E1067D5A38 ' "$tmp/status"
{
    cat "$here/beta5.sh"
    printf "\nemit_bridge() {\n    base64 --decode <<'FURROS_SIGNED_BRIDGE'\n"
    base64 -w 76 "$tmp/bridge"
    printf '%s\n' 'FURROS_SIGNED_BRIDGE' '}' 'main "$@"'
} > "$tmp/beta5"
bash -n "$tmp/beta5"
chmod 0755 "$tmp/beta5"
ln -T -- "$tmp/beta5" "$output"
