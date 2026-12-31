#!/usr/bin/env bash
# Verify a finished build and start its Casper kernel in an isolated VM.
set -euo pipefail

src=$(realpath "$(dirname "$0")")
log=$(realpath -m "${2:?Pass a path for the VM serial log}")
cd "${1:?Pass the build output directory}"
shopt -s nullglob
images=(*.iso)
[[ ${#images[@]} == 1 ]]
iso=${images[0]}
sha256sum --strict -c "$iso.sha256"

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export GNUPGHOME="$tmp/gnupg"
mkdir -m 700 "$GNUPGHOME"
iso_key=$(sed -n 's/^Signing Key Fingerprint: //p' build-info.txt)
apt_key=$(sed -n 's/^APT Key Fingerprint: //p' build-info.txt)
[[ $iso_key =~ ^[A-F0-9]{40}$ && $apt_key =~ ^[A-F0-9]{40}$ ]]
gpg --batch --dearmor -o "$tmp/iso.gpg" furros-ubuntu.asc
gpgv --status-fd 1 --keyring "$tmp/iso.gpg" "$iso.sig" "$iso" |
    awk -v expected="$iso_key" '$2=="VALIDSIG" && $NF==expected {n++} END {exit n!=1}'

catalog=$(xorriso -indev "$iso" -report_el_torito plain -report_system_area plain)
grep -Eq '^El Torito boot img *: +[0-9]+ +BIOS +y' <<< "$catalog"
grep -Eq '^El Torito boot img *: +[0-9]+ +UEFI +y' <<< "$catalog"
grep -Eq '^System area summary: .*isohybrid.*GPT' <<< "$catalog"
xorriso -osirrox on -indev "$iso" \
    -extract /casper "$tmp/casper" \
    -extract /EFI/BOOT/BOOTX64.EFI "$tmp/BOOTX64.EFI" \
    -extract /EFI/FurrOS/furrboot.efi "$tmp/furrboot.efi"
cmp "$tmp/BOOTX64.EFI" "$tmp/furrboot.efi"
cmp pkglist.x86_64.txt "$tmp/casper/filesystem.manifest"
for package in furrboot furros-academy furros-branding furros-drivers furros-keyring furros-staya furros-wallpapers; do
    grep -q "^$package"$'\t' pkglist.x86_64.txt
done

squash="$tmp/casper/filesystem.squashfs"
unsquashfs -cat "$squash" etc/apt/sources.list > "$tmp/sources.list"
for list in furros-ubuntu furros-security; do
    grep -Fq "deb mirror+file:/etc/apt/$list.mirrors " "$tmp/sources.list"
    unsquashfs -cat "$squash" "etc/apt/$list.mirrors" > "$tmp/$list"
    [[ $(awk -F/ '/^https:\/\// {print $3}' "$tmp/$list" | sort -u | wc -l) -ge 3 ]]
done
for helper in furros-session-report furros-report-gui furros-labwc-fix; do
    unsquashfs -cat "$squash" "usr/local/bin/$helper" > "$tmp/$helper"
    [[ $(head -c 4 "$tmp/$helper") == $'\x7fELF' ]]
done
for helper in furros-wallpaper-guard furros-wallpaper-assets; do
    unsquashfs -cat "$squash" "usr/lib/furros/wallpapers/$helper" > "$tmp/$helper"
    [[ $(head -c 4 "$tmp/$helper") == $'\x7fELF' ]]
done
for helper in center furros-update-dialog release_channel update_journal; do
    unsquashfs -cat "$squash" "usr/lib/furros/update-center/$helper" > "$tmp/$helper"
    [[ $(head -c 4 "$tmp/$helper") == $'\x7fELF' ]]
done
unsquashfs -cat "$squash" usr/lib/furros/update-center/update_safety.sh |
    cmp - "$src/../src/update-center/update_safety.sh"
unsquashfs -cat "$squash" usr/lib/furros/update-center/update_journal.py |
    cmp - "$src/../src/update-center/legacy_journal.py"
unsquashfs -cat "$squash" usr/local/bin/furros-update |
    cmp - "$src/overlay/usr/local/bin/furros-update"
unsquashfs -cat "$squash" usr/share/applications/furros-update-center.desktop |
    cmp - "$src/../src/update-center/furros-update-center.desktop"
unsquashfs -cat "$squash" usr/share/applications/furros-control-center.desktop |
    cmp - "$src/../src/update-center/furros-control-center.desktop"
unsquashfs -cat "$squash" usr/local/bin/furros-control-center > "$tmp/control-center"
unsquashfs -cat "$squash" usr/share/themes/adw-gtk3-dark/gtk-3.0/gtk.css > "$tmp/theme.css"
echo "090a03d1b02b4a74fc92857ff108c94ac75389a7731dd40e82f01554d9f4e8a9  $tmp/theme.css" | sha256sum -c -
[[ $(head -c 4 "$tmp/control-center") == $'\x7fELF' ]]
unsquashfs -cat "$squash" usr/share/keyrings/furros-archive-keyring.gpg > "$tmp/apt.gpg"
for file in Release InRelease Release.gpg Packages; do
    unsquashfs -cat "$squash" "var/lib/furros/apt-repo/$file" > "$tmp/$file"
done
gpgv --status-fd 1 --keyring "$tmp/apt.gpg" "$tmp/Release.gpg" "$tmp/Release" |
    awk -v expected="$apt_key" '$2=="VALIDSIG" && $NF==expected {n++} END {exit n!=1}'
gpgv --status-fd 1 --keyring "$tmp/apt.gpg" --output "$tmp/plain" "$tmp/InRelease" |
    awk -v expected="$apt_key" '$2=="VALIDSIG" && $NF==expected {n++} END {exit n!=1}'
cmp -s "$tmp/plain" "$tmp/Release" || { cat "$tmp/Release"; printf '\n'; } | cmp - "$tmp/plain"
(
    cd "$tmp"
    awk '/^SHA256:/ {section=1; next} /^[^ ]/ {section=0}
         section && $3=="Packages" {print $1 "  " $3; n++} END {exit n!=1}' Release |
        sha256sum --strict -c -
)
rm -- "$squash"
python3 "$src/test-live-boot.py" "$PWD/$iso" "$tmp/casper" "$log"
for scenario in free btrfs bios kde; do
    python3 "$src/test-installed.py" "$PWD/$iso" "$tmp/casper" "$log" --case "$scenario"
done
if [[ -n ${3:-} ]]; then
    python3 "$src/test-installed.py" "$PWD/$iso" "$tmp/casper" "$log" --case fixed --template "$3"
fi
