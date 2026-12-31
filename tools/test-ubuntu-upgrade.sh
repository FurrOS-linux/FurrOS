#!/bin/bash
# Injected via fw_cfg only into the Ubuntu update test's disposable guest.
set -Eeuo pipefail
export LC_ALL=C.UTF-8 DEBIAN_FRONTEND=noninteractive HOME=/root TERM=dumb
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
test -d /sys/firmware/qemu_fw_cfg/by_name/opt/furros/stage
test "$(lsblk -dn -o SERIAL /dev/vda)" = FURROSQA
test "$(blockdev --getsize64 /dev/vda)" = 42949672960
test "$(ip -o link | wc -l)" = 1
test -z "$(ip route show default)"
trap 'echo "QA_FAILED at line $LINENO"; systemctl --no-block poweroff' ERR
test -d /sys/firmware/efi
test "$(findmnt -no FSTYPE /)" = ext4
test ! -f /usr/share/furros/ubuntu-live
id furqa
dpkg-query -W furros-branding furros-academy
test -z "$(dpkg --audit)"
@GREETER@
echo SDDM_SESSION_OK

phase=@PHASE@
proof=/home/furqa/Documents/proof-upgrade.txt
if [[ $phase == before ]]; then
    test ! -f /etc/apt/furros-46.mirrors
    test "$(dpkg-query -W -f='${Version}' furros-branding)" = 1.0.202612161825
    test -x /usr/local/bin/furros-update
    test ! -e "$proof"
    runuser -u furqa -- mkdir -p /home/furqa/Documents
    runuser -u furqa -- bash -c 'head -c 8192 /dev/urandom > "$1"' _ "$proof"
    sha256sum "$proof" >/root/proof.sha256
    stat -c '%u:%g:%a' "$proof" >/root/proof.stat
    echo UBUNTU45_BOOT_OK
fi

if [[ $phase == migrate ]]; then
    test "$(lsblk -dn -o SERIAL /dev/vdb)" = FURROSFEED
    test "$(blockdev --getro /dev/vdb)" = 1
    echo '@FEED_SHA@  /dev/vdb' | sha256sum -c
    unshare --mount --net --propagation private bash -euo pipefail <<'GUEST'
ip link set lo up
cd "$(mktemp -d /run/migration.XXXXXXXX)"
tar -xf /dev/vdb --no-same-owner
echo '@LAUNCHER_SHA@  upgrade.sh' | sha256sum -c
key=/usr/share/keyrings/furros-archive-keyring.gpg
repo="$PWD/web/repo/@VERSION@/apt/amd64"
cmp "$key" "$repo/furros-archive-keyring.gpg"
gpgv --keyring "$key" "$repo/InRelease"
mkdir -p web/FurrOS-linux/FurrOS/releases/download
ln -s "$repo" web/FurrOS-linux/FurrOS/releases/download/@TAG@

# Keep the installed FurrOS sources. Mask distribution mirrors only in this
# namespace. Expose one missing Ubuntu dependency from a signed Universe index.
dist=web/ubuntu/dists/resolute
arch=$dist/universe/binary-amd64
gpgv --keyring /usr/share/keyrings/ubuntu-archive-keyring.gpg "$dist/InRelease"
expected=$(awk '$3=="universe/binary-amd64/Packages" && length($1)==64 {print $1}' "$dist/InRelease")
echo "$expected  $arch/Packages" | sha256sum -c
mkdir -p "$arch/by-hash/SHA256"
ln -s ../../Packages "$arch/by-hash/SHA256/$expected"
touch empty
for f in /etc/apt/sources.list /etc/apt/sources.list.d/*; do
    case "$f" in */furros*) continue ;; esac
    if [[ -f $f ]]; then mount --bind empty "$f"; fi
done
mkdir preferences
cp -a /etc/apt/preferences.d/. preferences/
cat >preferences/qa-dependency <<'PINS'
Package: python3-pyside6.qtqml
Pin: release o=Ubuntu
Pin-Priority: 500

Package: *
Pin: release o=Ubuntu
Pin-Priority: -1
PINS
mount --bind preferences /etc/apt/preferences.d
cp -a /etc/apt/apt.conf.d config
printf 'Acquire::Languages "none";\n' >config/99qa-languages
mount --bind config /etc/apt/apt.conf.d
source_file=/etc/apt/sources.list.d/qa-dependency.list
test ! -e "$source_file"
cleanup_apt() { rm -f -- "$source_file"; }
@LOOPBACK@
echo 'deb [target=Packages arch=amd64 signed-by=/usr/share/keyrings/ubuntu-archive-keyring.gpg] https://127.0.0.1/ubuntu/ resolute universe' > "$source_file"
bash upgrade.sh --check
test ! -f /etc/apt/furros-46.mirrors
@DIALOG@
grep -E 'GET .+/(furr[a-z-]+)_.+deb.*200' requests.log | cut -d' ' -f7 | sed 's,.*/,,' | sort -u >installed-files
test "$(wc -l <installed-files)" = 7
cat installed-files
test -s /etc/apt/furros-46.mirrors
furros-update --check
furros-update </dev/null
bash upgrade.sh --check
echo UBUNTU46_MIGRATION_OK
GUEST
fi

if [[ $phase != before ]]; then
    grep -Fx 'FURROS_VERSION="@VERSION@"' /etc/os-release
    test -z "$(dpkg --audit)"
    apt-get check
    test -x /usr/local/bin/furros-control-center
    dpkg-query -S /usr/local/bin/furros-control-center | grep '^furros-branding:' >/dev/null
    test "$(dpkg-query -W -f='${Version}' furros-academy)" = @DEB_VERSION@
    test -s /etc/apt/furros-46.mirrors
    test ! -e /etc/apt/sources.list.d/qa-dependency.list
    test "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)" = 1
    runuser -u furqa -- env HOME=/home/furqa QT_QPA_PLATFORM=offscreen timeout 40 \
        /usr/local/bin/furros-academy --screenshot "/home/furqa/Documents/academy-$phase.png"
    test -s "/home/furqa/Documents/academy-$phase.png"
    echo UBUNTU46_SCHOOL_OK
    test "$(stat -c %U "$proof")" = furqa
    test "$(stat -c '%u:%g:%a' "$proof")" = "$(cat /root/proof.stat)"
    sha256sum -c /root/proof.sha256
    echo UBUNTU46_USER_OK
    if [[ $phase == verify ]]; then
        test ! -e /dev/vdb
        echo UBUNTU46_REBOOT_OK
    fi
fi
echo QA_UBUNTU_TEST_OK
sync
systemctl --no-block poweroff
