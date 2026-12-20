#!/usr/bin/env bash
# Stage signed, package-limited sources for the selected desktop only.
set -euo pipefail
root=${1:?root}
case "${2:?desktop}" in
    niri)
        name=niri
        key=6354D7C7146C2DD8F98892895ABFA2A5F21E824E
        uri=https://ppa.launchpadcontent.net/duxlabs/dux-repo/ubuntu
        origin=LP-PPA-duxlabs-dux-repo
        packages='niri xwayland-satellite'
        ;;
    cosmic)
        name=cosmic
        key=63C46DF0140D738961429F4E204DD8AEC33A7AFF
        uri=https://apt.pop-os.org/release
        origin=pop-os-release
        packages='cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-launcher adw-gtk3 pop-sound-theme'
        ;;
    *) exit 2 ;;
esac
out="$root/usr/share/furros/apt/$name"
mkdir -p "$out"
download=$(mktemp)
trap 'rm -f -- "$download"' EXIT
curl -q --proto '=https' --proto-redir '=https' --max-time 45 -fsSL --retry 3 "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x$key" -o "$download"
# Hockeypuck returns Version and Comment in random order. Keep the armored
# payload intact so two builds of the same branding package have the same hash.
sed -i 's/\r$//' "$download"
[[ $(head -n1 "$download") == '-----BEGIN PGP PUBLIC KEY BLOCK-----' ]]
{
    head -n1 "$download"
    sed -n '1d; /^$/q; p' "$download" | LC_ALL=C sort
    sed -n '/^$/,$p' "$download"
} > "$out/key.asc"
actual=$(gpg --batch --show-keys --with-colons "$out/key.asc" | awk -F: '$1=="pub"{nextkey=1} $1=="fpr" && nextkey {print $10;nextkey=0}')
[[ $actual == "$key" ]]
cmp -s <(gpg --batch --dearmor < "$download") <(gpg --batch --dearmor < "$out/key.asc")
printf 'deb [arch=amd64 signed-by=/usr/share/furros/apt/%s/key.asc] %s resolute main\n' "$name" "$uri" > "$out/source.list"
cat > "$out/pin" <<EOF
Package: $packages
Pin: release o=$origin
Pin-Priority: 100

Package: *
Pin: release o=$origin
Pin-Priority: -1
EOF
chmod 644 "$out/"*
