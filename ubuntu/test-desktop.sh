#!/usr/bin/env bash
set -euo pipefail
# For use inside a disposable Ubuntu builder after build.sh has finished.
# Run with unshare --mount --propagation private bash ubuntu/test-desktop.sh /path/to/chroot niri
A=$(realpath "${1:?chroot}")
[[ $EUID -eq 0 && $A != / && -f "$A/usr/share/furros/ubuntu-live" ]]
[[ $(findmnt -no PROPAGATION /) == private ]]
d=${2:?desktop}
cd "$(dirname "$0")/.."
row=$(awk -F '\t' -v desktop="$d" '$1==desktop {print $2, $3}' src/installer/rust/ubuntu-desktops.tsv)
[[ -n $row && $d != console ]] || exit 2
read -r session package_list <<< "$row"
read -r -a packages <<< "$package_list"
t=$(mktemp -d /var/tmp/furros-test.XXXXXXXX)
trap 'umount -R "$t/target" && rm -rf -- "$t"' EXIT
mkdir "$t"/{upper,work,target}
b=$t/target
mount -t overlay overlay -o lowerdir=$A,upperdir=$t/upper,workdir=$t/work "$b"
for i in dev proc sys; do mount --rbind "/$i" "$b/$i"; done
mount -t tmpfs tmpfs "$b/run"
cp --remove-destination /etc/resolv.conf "$b/etc/resolv.conf"
rm -f "$b"/etc/apt/sources.list.d/furros-{niri,cosmic}.list "$b"/etc/apt/preferences.d/furros-{niri,cosmic}
install -m755 ubuntu/target.sh "$b/tmp/test-target"
printf '#!/bin/sh\nexit 101\n' > "$b/usr/sbin/policy-rc.d"
chmod 755 "$b/usr/sbin/policy-rc.d"
export DEBIAN_FRONTEND=noninteractive
# Check that a clean install can register the project's packages with dpkg.
chroot "$b" /bin/sh -ec 'dpkg -i /var/lib/furros/apt-repo/*.deb'
if [[ ${packages[0]} != - ]]; then
    chroot "$b" /tmp/test-target fetch "$d" "${packages[@]}"
    if [[ $d == niri || $d == cosmic ]]; then
        cp "$b/usr/share/furros/apt/$d/pin" "$b/etc/apt/preferences.d/furros-$d"
        cp "$b/usr/share/furros/apt/$d/source.list" "$b/etc/apt/sources.list.d/furros-$d.list"
    fi
    cp -a "$b/var/cache/furros-apt/lists/." "$b/var/lib/apt/lists/"
    mount --bind "$b/var/cache/furros-apt/archives" "$b/var/cache/apt/archives"
    chroot "$b" apt-get -o Dpkg::Options::=--force-confold --no-download --no-remove -y install "${packages[@]}"
fi
entry=usr/share/wayland-sessions/$session.desktop
if [[ ! -s "$b/$entry" ]]; then entry=usr/share/xsessions/$session.desktop; fi
test -s "$b/$entry"
audit=$(chroot "$b" dpkg --audit)
[[ -z $audit ]] || { echo "$audit" >&2; exit 1; }
if [[ $d == niri ]]; then
    chroot "$b" niri validate -c /usr/share/furros/skel/niri/.config/niri/config.kdl
fi
cat "$b/$entry"
