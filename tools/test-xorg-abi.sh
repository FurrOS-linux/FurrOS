#!/usr/bin/env bash
# Probe a signed NVIDIA DDX against a signed Arch Xorg without exposing the
# host's X session, graphics devices or network. This is not a GPU login test.
set -euo pipefail
export LC_ALL=C
usage() {
    echo "Usage (unprivileged): $0 reject|no-rejection XORG.pkg.tar.zst NVIDIA-UTILS.pkg.tar.zst FURROS.gpg" >&2
    echo "    or: $0 policy XORG.pkg.tar.zst NVIDIA-UTILS.pkg.tar.zst FURROS.gpg VERIFY_XORG_PAIR" >&2
    exit 2
}
(( EUID != 0 )) || usage
case ${1:-} in
    reject|no-rejection) (( $# == 4 )) || usage ;;
    policy) (( $# == 5 )) && [[ -x $5 ]] || usage ;;
    *) usage ;;
esac
expected=$1
server=$(realpath -e -- "$2")
driver=$(realpath -e -- "$3")
keyring=$(realpath -e -- "$4")
signer=5F0751FABFB70AB57362FFB4B72F620D0762C85A
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export HOME="$tmp"
[[ -s $server && -s $driver && -s $driver.sig ]]
signature="$server.sig"
if [[ ! -e $signature && -f ${server%/*}/extra.db ]]; then
    # Some pacman caches store the detached signature only in the sync DB.
    # The DB supplies the bytes, not the trust decision.
    record=${server##*/}
    record=${record%-x86_64.pkg.tar.zst}
    [[ $record =~ ^xorg-server-[0-9][0-9.a-zA-Z:+_-]*$ ]] || exit 1
    signature="$tmp/xorg.sig"
    bsdtar -xOf "${server%/*}/extra.db" "$record/desc" |
        awk '/^%PGPSIG%$/ { if (getline > 0) {print; n++} } END {exit n!=1}' |
        base64 --decode > "$signature"
fi
[[ -s $signature ]]
pacman-key --verify "$signature" "$server" >"$tmp/verify" 2>&1 || {
    echo 'Arch Xorg package signature check failed.' >&2
    exit 1
}
gpgv --status-fd 1 --keyring "$keyring" "$driver.sig" "$driver" 2>>"$tmp/verify" |
    awk -v signer="$signer" '$2=="VALIDSIG" && $NF==signer {ok++} END {exit ok!=1}'
metadata() {
    bsdtar -xOf "$1" .PKGINFO > "$tmp/pkg"
    grep -Fxq "pkgname = $2" "$tmp/pkg"
    grep -Fxq 'arch = x86_64' "$tmp/pkg"
    local version
    version=$(sed -n 's/^pkgver = //p' "$tmp/pkg")
    [[ -n $version && ${1##*/} == "$2-$version-x86_64.pkg.tar.zst" ]]
    printf '%s %s\n' "$2" "$version"
}
metadata "$server" xorg-server
abi=$(sed -n 's/^provides = X-ABI-VIDEODRV_VERSION=//p' "$tmp/pkg")
[[ $abi =~ ^[0-9]+([.][0-9]+)?$ ]]
metadata "$driver" nvidia-580xx-utils
version=$(sed -n 's/^pkgver = //p' "$tmp/pkg")
mkdir "$tmp/drivers"
bsdtar -xOf "$server" usr/lib/Xorg > "$tmp/Xorg"
bsdtar -xOf "$driver" usr/lib/xorg/modules/drivers/nvidia_drv.so > "$tmp/drivers/nvidia_drv.so"
chmod 700 "$tmp/Xorg"
(cd "$tmp" && sha256sum Xorg drivers/nvidia_drv.so)

# Xorg -showopts can return zero even when the driver unloads itself.
# Hide all other video drivers so that another module cannot satisfy this probe.
timeout -k 2 15 bwrap --unshare-all --new-session --die-with-parent --clearenv \
    --setenv PATH /usr/bin --setenv HOME /tmp --setenv LANG C \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/lib lib --symlink usr/lib lib64 \
    --dev /dev --tmpfs /tmp --tmpfs /sys --tmpfs /run --tmpfs /var --tmpfs /etc --proc /proc \
    --chdir /tmp --ro-bind "$tmp/Xorg" /usr/lib/Xorg --tmpfs /usr/lib/xorg/modules \
    --ro-bind "$tmp/drivers" /usr/lib/xorg/modules/drivers \
    /usr/lib/Xorg -verbose 6 -showopts > "$tmp/probe" 2>&1 || {
    echo "Xorg -showopts did not finish in the isolated probe." >&2
    tail -n 8 "$tmp/probe" >&2
    exit 1
}
awk -v abi="$abi" '$1=="X.Org" && $2=="Video" && $3=="Driver:" && $4==abi {hit++} END {exit hit!=1}' "$tmp/probe"
grep -Fq 'Loading /usr/lib/xorg/modules/drivers/nvidia_drv.so' "$tmp/probe"
grep -Fq 'Module nvidia: vendor="NVIDIA Corporation"' "$tmp/probe"
if grep -Fq 'Failed to load module "nvidia" (module requirement mismatch' "$tmp/probe" &&
   grep -Fq "This server has a video driver ABI version of $abi" "$tmp/probe"; then
    result=reject
elif grep -Eq 'UnloadModule: "nvidia"|\(EE\) (NVIDIA:|Failed|Fatal)|Segmentation fault|Backtrace:' "$tmp/probe" ||
     ! grep -Fq 'Module class: X.Org Video Driver' "$tmp/probe"; then
    echo 'Inconclusive DDX probe' >&2
    exit 1
else
    result=no-rejection
fi
printf 'Xorg video ABI %s, NVIDIA DDX %s (expected %s)\n' "$abi" "$result" "$expected"
if [[ $expected == policy ]]; then
    "$5" "$abi" "$version" "$result"
else
    [[ $expected == "$result" ]]
fi
