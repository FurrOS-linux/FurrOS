#!/usr/bin/env bash
# Ubuntu ships Greybird. Use the same upstream dark GTK theme as the Arch Live image.
set -euo pipefail
root=$(realpath -e -- "$1")
[[ $root != / && -s $root/usr/share/common-licenses/LGPL-2.1 &&
   -f $root/usr/share/icons/Papirus-Dark/index.theme ]]
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
file=adw-gtk3v6.5.tar.xz
url=https://github.com/lassekongo83/adw-gtk3/releases/download/v6.5
if [[ -n ${FURROS_XFCE_THEME_ARCHIVE:-} ]]; then
    cp -- "$FURROS_XFCE_THEME_ARCHIVE" "$tmp/$file"
else
    curl -q --proto '=https' --proto-redir '=https' -fsSL --retry 3 --connect-timeout 10 \
        --max-time 120 --max-filesize 1048576 "$url/$file" -o "$tmp/$file"
fi
cd "$tmp"
echo "a81780fadfc432be0fc3d89c4ebb41aa28e4f032d42c36f9789c57dd10cfa41c  $file" | sha256sum -c -
tar -xJf "$file" --no-same-owner --no-same-permissions adw-gtk3-dark
# Match the CSS in Arch's adw-gtk-theme 6.5. No package scripts or binaries.
echo '090a03d1b02b4a74fc92857ff108c94ac75389a7731dd40e82f01554d9f4e8a9  adw-gtk3-dark/gtk-3.0/gtk.css' | sha256sum -c -
target=$root/usr/share/themes/adw-gtk3-dark
[[ ! -e $target && ! -L $target ]]
install -d "$root/usr/share/themes"
cp -r adw-gtk3-dark "$target"
doc=$root/usr/share/doc/furros-branding/adw-gtk3
install -Dm644 "$root/usr/share/common-licenses/LGPL-2.1" "$doc/COPYING"
cat > "$doc/README" <<'EOF'
adw-gtk3 6.5, dark variant. Licensed under LGPL-2.1.
Project and authors: https://github.com/lassekongo83/adw-gtk3
Corresponding source: https://github.com/lassekongo83/adw-gtk3/tree/v6.5
EOF
