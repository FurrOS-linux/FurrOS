#!/usr/bin/env bash
# Simulate a first login without internet and a failed individual Flatpak.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
src=$(realpath "$(dirname "$0")")
unit=$src/overlay/etc/systemd/system/furros-apps.service
grep -qx 'Type=exec' "$unit"
grep -qx 'RestartPreventExitStatus=78' "$unit"
if grep -q 'network-online.target' "$unit"; then exit 1; fi
sed 's@/var/lib/furros/flatpak-queue@./queue@g' "$src/install-apps" > "$tmp/run"
cd "$tmp"
export PATH="$tmp:$PATH"
printf '#!/bin/sh\nexit 0\n' > ./sleep
printf '#!/bin/sh\ntest -f connected\n' > getent
cat > flatpak <<'EOF'
#!/usr/bin/env bash
set -eu
case "$1" in
    remote-add) touch remote ;;
    info) test -f "${!#}" ;;
    install)
        name=${!#}
        echo "$name" >> installed
        if [[ $name == org.chromium.Chromium && ! -f retry ]]; then exit 1; fi
        touch -- "$name" ;;
    *) exit 2 ;;
esac
EOF
chmod +x sleep getent flatpak
echo '--bad-option' > queue
if bash run; then exit 1; else test "$?" -eq 78; fi
printf '%s\n' org.chromium.Chromium org.telegram.desktop > queue
if bash run; then exit 1; else test "$?" -eq 75; fi
[[ -s queue && ! -f remote && ! -f installed ]]
touch connected
if bash run; then exit 1; else test "$?" -eq 1; fi
[[ -s queue && -f remote && -f org.telegram.desktop ]]
touch retry
bash run
[[ ! -f queue && -f org.chromium.Chromium ]]
test "$(grep -cFx org.telegram.desktop installed)" = 1
test "$(grep -cFx org.chromium.Chromium installed)" = 2
echo 'Optional app recovery passed.'
