#!/usr/bin/env bash
# Stage signed, package-limited sources for the selected desktop only.
set -euo pipefail
root=${1:?root}
case "${2:?desktop}" in
    niri)
        name=niri
        key=6354D7C7146C2DD8F98892895ABFA2A5F21E824E
        uri=https://ppa.launchpadcontent.net/duxlabs/dux-repo/ubuntu
        packages='niri xwayland-satellite'
        ;;
    cosmic)
        name=cosmic
        key=63C46DF0140D738961429F4E204DD8AEC33A7AFF
        uri=https://apt.pop-os.org/release
        packages='cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-launcher adw-gtk3 pop-sound-theme'
        ;;
    *) exit 2 ;;
esac
out="$root/usr/share/furros/apt/$name"
mkdir -p "$out"
curl -fsSL --retry 3 "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x$key" -o "$out/key.asc"
actual=$(gpg --batch --show-keys --with-colons "$out/key.asc" | awk -F: '$1=="pub"{nextkey=1} $1=="fpr" && nextkey {print $10;nextkey=0}')
[[ $actual == "$key" ]]
printf 'deb [arch=amd64 signed-by=/usr/share/furros/apt/%s/key.asc] %s resolute main\n' "$name" "$uri" > "$out/source.list"
cat > "$out/pin" <<EOF
Package: $packages
Pin: origin $(cut -d/ -f3 <<<"$uri")
Pin-Priority: 100

Package: *
Pin: origin $(cut -d/ -f3 <<<"$uri")
Pin-Priority: -1
EOF
chmod 644 "$out/"*
