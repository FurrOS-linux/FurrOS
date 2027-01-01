#!/usr/bin/env bash
# Usage: bash channels.sh RELEASE_CHANNEL UPDATE_JOURNAL FIXTURES
# FIXTURES must contain furros.gpg, public-furros.db and public-furros.db.sig.
# Use a published package index. Never copy a private signing key here.
set -euo pipefail
src=$(realpath "$(dirname "$0")/../../../..")
test "$#" = 3
fake=$(mktemp -d)
trap 'rm -f -- "$fake/curl" "$fake/pacman"; rmdir "$fake"' EXIT
cat > "$fake/curl" <<'STUB'
#!/usr/bin/bash
set -eu
url=${!#}
echo "$url" >>/tmp/trace
case $url in
    https://api.github.com/*) echo '[]'; exit ;;
    https://furros.xyz/*) exit 22 ;;
    https://furros.ru/*|https://furros.online/*) ;;
    *) exit 22 ;;
esac
test ! -e /tmp/down || exit 22
db=/real/public-furros.db
if [[ $url == */repo/1.0-beta5/* && -f /real/testing-furros.db ]]; then db=/real/testing-furros.db; fi
case $url in
    */furros.db.sig) cat "$db.sig" ;;
    */furros.db) cat "$db"; if [[ -e /tmp/tamper ]]; then printf x; fi ;;
    *) exit 22 ;;
esac
STUB
cat > "$fake/pacman" <<'STUB'
#!/usr/bin/bash
set -eu
case "$*" in
    '-Q furros-branding') echo "furros-branding $(cat /tmp/installed)" ;;
    '-Sy --config /tmp/furros-checkupdates-'*) exit 0 ;;
    '-Qu --config /tmp/furros-checkupdates-'*) echo "example 1 -> 2" ;;
    *) echo "$*" >> /tmp/unexpected; exit 92 ;;
esac
STUB
chmod 755 "$fake/curl" "$fake/pacman"
bwrap --die-with-parent --new-session --unshare-all --uid 0 --gid 0 \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/lib lib --symlink usr/lib lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --tmpfs /var --tmpfs /run --tmpfs /etc \
    --tmpfs /usr/lib/furros --tmpfs /usr/share/furros --tmpfs /usr/share/pacman/keyrings \
    --ro-bind "$src/src/update-center" /source \
    --ro-bind "$src/profile/airootfs/usr/local/bin/furros-update" /wrapper \
    --ro-bind "$1" /channel --ro-bind "$2" /journal --ro-bind "$3" /real \
    --ro-bind "$fake/curl" /usr/bin/curl --ro-bind "$fake/pacman" /usr/bin/pacman \
    --chdir /tmp --clearenv --setenv PATH /usr/bin --setenv LC_ALL C.UTF-8 --setenv HOME /tmp \
    /usr/bin/bash -euo pipefail <<'SANDBOX'
trap 'echo "channel integration failed at line $LINENO" >&2' ERR
dir=/usr/lib/furros/update-center
keys=/usr/share/pacman/keyrings
list=/etc/pacman.d/furros-mirrorlist
mkdir -p "$dir" /etc/pacman.d /var/lib/pacman/{sync,local}
install -m 755 /channel "$dir/release_channel"
install -m 755 /journal "$dir/update_journal"
install -m 644 /source/update_safety.sh "$dir"
install -m 644 /real/furros.gpg "$keys"
printf '5F0751FABFB70AB57362FFB4B72F620D0762C85A:4:\n' > "$keys/furros-trusted"
touch /usr/share/furros/revoked-signers
printf '[options]\nSigLevel = Required\n[furros]\nSigLevel = Required\nInclude = %s\n' "$list" > /etc/pacman.conf
echo 'Server = https://furros.xyz/repo/1.0-beta5/x86_64' > "$list"
echo '1.0.r202601010000-1' >/tmp/installed
u() { bash /wrapper "$@"; }
reject() {
    cp "$list" /tmp/before
    if u "$@" >/tmp/out 2>&1; then echo "unexpected success: $*" >&2; exit 1; fi
    cmp /tmp/before "$list"
}
[[ $(u --channel) == testing && ! -e /tmp/trace ]]
reject --testing --stable
reject --channel unknown
reject --channel latest --stable
reject --check --channel
reject --channel --stable
FURROS_KEEP_UPDATE_CHANNEL=1 reject --channel stable
mkdir /run/archiso
reject --channel stable
rmdir /run/archiso
[[ ! -e /tmp/trace ]]
cp "$list" /tmp/original
[[ $(u --check --stable) == 1 ]]
u --stable --plan > /tmp/plan
grep -q 'FurrOS · stable' /tmp/plan
grep -q 'example 1 -> 2' /tmp/plan
cmp /tmp/original "$list"
[[ $(u --channel stable) == stable ]]
grep -qx '# FurrOS-Channel: stable' "$list"
grep -q '^Server = https://furros.ru/repo/x86_64' "$list"
! grep -q 'beta5' /tmp/trace || exit 1
[[ $(u --channel) == stable ]]
echo "PASS stable, immutable preview, and first mirror unavailable"
: >/tmp/trace
[[ $(u --channel=testing) == testing ]]
grep -q '/repo/1.0-beta5/x86_64' "$list"
! grep -q '/repo/x86_64' /tmp/trace || exit 1
[[ $(u --channel) == testing ]]
: >/tmp/trace
[[ $(u --channel latest) == latest ]]
grep -q '/repo/x86_64' /tmp/trace
grep -q '/repo/1.0-beta5/x86_64' /tmp/trace
[[ $(u --channel) == latest ]]
if [[ -f /real/testing-furros.db ]]; then
    grep -q '/repo/1.0-beta5/x86_64' "$list"
    ! grep -q '/repo/x86_64' "$list" || exit 1
fi
echo "PASS testing and latest persisted; only matching indexes grouped"
touch /tmp/down
reject --channel stable
reject --check --testing
rm /tmp/down
touch /tmp/tamper
reject --channel stable
rm /tmp/tamper
echo '99999-1' >/tmp/installed
reject --channel stable
grep -q 'No downgrade' /tmp/out
echo '1.0.r202601010000-1' >/tmp/installed
exec 8</run/furros-update
flock -n 8
reject --channel testing
exec 8<&-
echo 'PASS offline, tampered, downgrade and concurrent activation refused'
echo '# FurrOS-Channel: stable' >>"$list"
reject --channel stable
reject --channel
echo 'Server = https://local.invalid/repo/x86_64' > "$list"
[[ $(u --channel) == custom ]]
reject --channel latest
test ! -e /tmp/unexpected
echo 'PASS invalid and user-managed configuration preserved, no upgrades executed'
SANDBOX
