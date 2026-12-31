#!/usr/bin/env bash
# Check the actual Offline archives after both repository checks have passed.
set -euo pipefail
export LC_ALL=C
if (( $# != 3 )); then
    echo "Usage: $0 ARCH_CACHE FURROS_REPO VERIFY_XORG_PAIR" >&2
    exit 2
fi
shopt -s nullglob
servers=("$1"/xorg-server-[0-9]*-x86_64.pkg.tar.zst)
drivers=("$2"/nvidia-580xx-utils-[0-9]*-x86_64.pkg.tar.zst)
if (( ${#servers[@]} != 1 || ${#drivers[@]} != 1 )); then
    echo "Expected exactly one Offline Xorg and one NVIDIA 580xx utilities package." >&2
    exit 1
fi
server=${servers[0]}
driver=${drivers[0]}
probe="$(dirname "$(realpath -e -- "$0")")/test-xorg-abi.sh"
[[ -s $server && -s $driver && -s $driver.sig && -s $2/furros.gpg && -x $3 ]]
if (( EUID != 0 )); then
    exec bash "$probe" policy "$server" "$driver" "$2/furros.gpg" "$3"
fi

# The build root is private. Expose only copies of the public files and probe
# programs, leaving permissions on the original trees unchanged.
tmp=$(mktemp -d /var/tmp/furros-xorg.XXXXXXXX)
trap 'rm -rf --one-file-system -- "$tmp"' EXIT
inputs=("$server" "$driver" "$driver.sig" "$2/furros.gpg")
if [[ -e $server.sig ]]; then
    inputs+=("$server.sig")
else
    inputs+=("$1/extra.db")
fi
cp --reflink=auto -L -- "${inputs[@]}" "$tmp/"
chmod 0644 "$tmp"/*
install -m 0755 "$3" "$tmp/verify_xorg_pair"
install -m 0644 "$probe" "$tmp/probe.sh"
chmod 0711 "$tmp"
cd "$tmp"
runuser -u nobody -- env -i PATH=/usr/bin LANG=C bash "$tmp/probe.sh" policy \
    "$tmp/${server##*/}" "$tmp/${driver##*/}" "$tmp/furros.gpg" "$tmp/verify_xorg_pair"
