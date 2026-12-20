#!/bin/bash
# Test fixture consumed by qa_native_update.py only in a freshly installed VM.
set -eu
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(lsblk -dn -o SERIAL /dev/vdb)" = FURROSDATA
test "$(blockdev --getro /dev/vdb)" = 1
test -e /sys/firmware/qemu_fw_cfg/by_name/opt/furros/check/raw
test "$(cat /usr/share/furros/build-version)" = '@PREVIOUS@'
test -z "$(ip route show default)"
test ! -e /run/archiso
test -d /sys/firmware/efi

# All test routes, name resolution and trust settings die with this namespace.
unshare --mount --net --propagation private bash -eu <<'GUEST'
ip link set lo up
test "$(ip -o link | wc -l)" = 1
cd "$(mktemp -d /run/update.XXXXXXXX)"
repo="$PWD/web/repo/@TARGET@/x86_64"
mkdir -p "$repo" web/official
echo '@SHA256@  /dev/vdb' | sha256sum -c
tar -xf /dev/vdb --no-same-owner -C "$repo"
# Earlier ISOs install with pacman -U and have no project sync database.
# Also exercise clients whose existing database is newer than the server's.
touch -d @1 -- "$repo"/furros.{db,files}{,.sig}
local_db=/var/lib/pacman/sync/furros.db
if [[ -f $local_db ]]; then
    stat -c '%y %s %n' "$local_db" "$repo"/furros.db
else
    echo ARCH_FIRST_SYNC
fi
test "$(cat "$repo/furros.fingerprint")" = '@SIGNER@'
for item in "$repo"/*.pkg.tar.zst "$repo/furros.db" "$repo/furros.files"; do
    gpgv --keyring /usr/share/pacman/keyrings/furros.gpg "$item.sig" "$item"
done

# Freeze the base Arch repos in the installed state. Use the actual project
# servers from pacman-conf, including any subsequent change to the rolling path.
for db in /var/lib/pacman/sync/*.db*; do
    case "$db" in */furros.*) continue ;; esac
    cp -L "$db" web/official/
done
test -s web/official/core.db && test -s web/official/extra.db || exit 1
# The alpm download user cannot traverse the private directory under /run.
# Serve these databases on loopback too, without relaxing its permissions.
printf 'Server = https://127.0.0.1/official\n' > arch-mirrors
mount --bind arch-mirrors /etc/pacman.d/mirrorlist
path=$(pacman-conf --repo furros Server | sed -n 's|^https://furros\.[^/]*||p' | head -n1)
case "$path" in
    /repo/@PREVIOUS@/x86_64|/repo/1.0-beta.4.2/x86_64|/repo/x86_64) ;;
    *) echo "Unexpected stock endpoint $path"; exit 1 ;;
esac
mkdir -p "web$(dirname "$path")" web/FurrOS-linux/FurrOS/releases/download
ln -s "$repo" "web$path"
if [[ $path != /repo/x86_64 ]]; then ln -s "$repo" web/repo/x86_64; fi
ln -s "$repo" web/FurrOS-linux/FurrOS/releases/download/@TAG@
@OLD_SOURCE@

@LOOPBACK@
curl -qfsSI "https://127.0.0.1/official/core.db" | grep '200 OK'
curl -qfsSI "https://furros.xyz$path/furros.db" | grep '200 OK'
@FIRST_UPDATE@
test "$(cat /usr/share/furros/build-version)" = '@TARGET@'
cmp "$repo/furros.db" "$local_db"
pacman -Q furros-branding furros-academy
sha256sum -c /root/proof.sha256
pacman-conf --repo furros Server
printf 'y\ny\ny\ny\n' | furros-update
test "$(cat /usr/share/furros/build-version)" = '@TARGET@'
cmp "$repo/furros.db" "$local_db"
sha256sum -c /root/proof.sha256
echo ARCH_UPGRADE_OK
GUEST
