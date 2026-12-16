#!/usr/bin/env bash
# Simulate package-manager failures with no root access, network or disk operations.
set -euo pipefail
tool="$(dirname "$0")/overlay/usr/local/bin/furros-update"
box=$(mktemp -d)
trap 'rm -rf -- "$box"' EXIT
export PATH="$box:$PATH" LANG=C.UTF-8 HOME="$box" LOG="$box/log"
sed -e 's@/etc/@fixture-etc/@g' -e 's@find /etc @find fixture-etc @g' \
    -e 's@/usr/local/bin/@fixture-local-bin/@g' \
    -e 's@/usr/bin/@fixture-bin/@g' -e 's@/sys/firmware/@fixture-sys/@g' \
    -e 's@/usr/share/furros/ubuntu-live@fixture-live@g' \
    -e 's@/var/run/@fixture-run/@g' "$tool" > "$box/update"
cd "$box"
tool="$box/update"
cat > "$box/sudo" <<'EOF'
#!/bin/bash
echo "$*" >> "$LOG"
[[ $* != *"$FAIL"* ]]
EOF
printf '#!/bin/sh\nexit 0\n' > "$box/sleep"
cp "$box/sudo" "$box/flatpak"
chmod +x "$box/"*
if bash "$tool" --udpate; then exit 1; else [[ $? == 2 ]]; fi
env -u LANG bash "$tool" --help >/dev/null
touch fixture-live
if bash "$tool"; then exit 1; else [[ $? == 1 ]]; fi
[[ ! -e $LOG ]]
rm -- fixture-live
for fail in 'dpkg --configure' 'Error-Mode=any update' '--download-only' '--no-download full-upgrade' 'update-flatpak'; do
    : > "$LOG"
    if [[ $fail == update-flatpak ]]; then
        printf '#!/bin/sh\nexit 1\n' > "$box/flatpak"
    fi
    if FAIL="$fail" bash "$tool" > "$box/message"; then exit 1; fi
    ! grep -Fq 'Done! Woof!' "$box/message" || exit 1
    case "$fail" in
        'dpkg --configure'|'Error-Mode=any update'|'--download-only')
            if grep -Fq -- '--no-download full-upgrade' "$LOG"; then exit 1; fi ;;
    esac
    if [[ $fail == --download-only ]]; then
        [[ $(grep -c -- '--download-only' "$LOG") == 3 ]]
    fi
done
echo 'Update failure paths passed'
