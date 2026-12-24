#!/usr/bin/env bash
# Run only a path-rewritten copy against stub package tools and a private root.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
base=$(realpath "$(dirname "$0")")
mkdir -p "$tmp"/{etc/apt/sources.list.d,etc/apt/preferences.d,usr/share/furros/apt,bin,run}
cp "$base/../src/installer/rust/ubuntu-desktops.tsv" "$tmp/usr/share/furros/"
sed -e 's/^\(export PATH=\).*/\1"$PWD\/bin:$PATH"/' -e 's/$EUID -eq 0/1 -eq 1/' \
    -e 's|/etc/|./etc/|g;s|/usr/share/|./usr/share/|g;s|/run/|./run/|g' "$base/install-desktop" > "$tmp/test"
cd "$tmp"
printf 'ID=furros\nVERSION_CODENAME=resolute\n' > etc/os-release
cat >bin/apt-get <<'END'
#!/usr/bin/env bash
set -eu
echo "$*" >> calls
case $* in
    *" update") test ! -f offline ;;
    --simulate*) test ! -f missing ;;
    "--assume-yes --no-remove"*)
        if [[ -f partial ]]; then touch changed; exit 1; fi
        test ! -f cancel ;;
    *) exit 1 ;;
esac
END
printf '#!/bin/sh\nif [ -e changed ]; then echo "niri 1 ii"; fi\n' >bin/dpkg-query
chmod +x bin/*
if bash test ../niri || bash test niri extra; then exit 1; fi
touch usr/share/furros/ubuntu-live
if bash test niri; then exit 1; fi
rm usr/share/furros/ubuntu-live
test ! -e calls
fixture() {
    d=./usr/share/furros/apt/$1
    mkdir "$d"
    echo key >"$d/key.asc"
    echo "Pin: release o=$2" >"$d/pin"
    echo "deb [arch=amd64 signed-by=$d/key.asc] https://$3/path resolute main" >"$d/source.list"
    list=etc/apt/sources.list.d/furros-$1.list
    pin=etc/apt/preferences.d/furros-$1
}
fixture niri LP-PPA-duxlabs-dux-repo ppa.launchpadcontent.net
for failure in offline missing cancel; do
    touch "$failure"
    if bash test niri; then exit 1; fi
    test ! -e "$list" && test ! -e "$pin" || exit 1
    rm "$failure"
done
echo custom > "$pin"
if bash test niri; then exit 1; fi
grep -qx custom "$pin"
rm "$pin"
ln -s custom "$list"
if bash test niri; then exit 1; fi
test -L "$list"
rm "$list"
touch partial
if bash test niri; then exit 1; fi
cmp "$list" "$d/source.list"
cmp "$pin" "$d/pin"
rm partial
bash test niri
grep -q '^--assume-yes --no-remove --no-install-recommends install niri ' calls
fixture cosmic pop-os-release apt.pop-os.org
bash test cosmic
grep -q '^--assume-yes --no-remove --no-install-recommends install cosmic-session .*cosmic-term' calls
cmp "$pin" "$d/pin"
cmp "$list" "$d/source.list"
echo "Optional desktop sources OK"
