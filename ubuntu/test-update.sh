#!/usr/bin/env bash
# Simulate package-manager failures with no root access, network or disk operations.
set -euo pipefail
tool="$(dirname "$0")/overlay/usr/local/bin/furros-update"
box=$(mktemp -d)
trap 'rm -rf -- "$box"' EXIT
export PATH="$box:$PATH" LANG=C.UTF-8 HOME="$box" LOG="$box/log"
sed -e 's@/etc/@fixture-etc/@g' -e 's@find /etc @find fixture-etc @g' \
    -e 's@/usr/lib/furros/@fixture-lib/@g' \
    -e 's@/usr/local/bin/@fixture-local-bin/@g' \
    -e 's@/usr/bin/@fixture-bin/@g' -e 's@/sys/firmware/@fixture-sys/@g' \
    -e 's@/usr/share/furros/ubuntu-live@fixture-live@g' \
    -e 's@/var/run/@fixture-run/@g' "$tool" > "$box/update"
cd "$box"
tool="$box/update"
mkdir -p fixture-lib/update-center
cat >fixture-lib/update-center/update_safety.sh <<'STUB'
update_start() { update_channel_fd=0; }
update_stage() { :; }
update_space() { :; }
update_kernel_state() { echo linux; }
update_boot_tools_state() { echo grub; }
update_snapshot() { :; }
update_postflight() { :; }
STUB
cat > "$box/sudo" <<'EOF'
#!/bin/bash
echo "$*" >> "$LOG"
[[ $* != *"$FAIL"* ]]
EOF
printf '#!/bin/sh\nexit 0\n' > "$box/sleep"
cp "$box/sudo" "$box/flatpak"
cat > "$box/findmnt" <<'STUB'
#!/bin/sh
case "$*" in
    *" TARGET") echo "${MOUNTS:-/}" ;;
    *"--fstab"*) echo /dev/test1 ;;
    *) case "$*" in *"-t noautofs"*) ;; *) echo systemd-1 ;; esac
       echo "${DEVICE:-/dev/test1} ${FSTYPE:-vfat}" ;;
esac
STUB
printf '#!/bin/sh\ntest -n "$DEVICE"\n' > "$box/mountpoint"
printf '#!/bin/sh\necho "example/resolute 2.0 amd64"\n' > "$box/apt"
printf '#!/bin/sh\ntest "$2" = /boot/efi/.\n' > "$box/stat"
chmod +x "$box/"*
if bash "$tool" --udpate; then exit 1; else [[ $? == 2 ]]; fi
env -u LANG bash "$tool" --help >/dev/null
touch fixture-live
if bash "$tool"; then exit 1; else [[ $? == 1 ]]; fi
[[ ! -e $LOG ]]
rm -- fixture-live
if MOUNTS='/boot/efi' bash "$tool"; then exit 1; fi
if MOUNTS='/boot/efi' DEVICE=/dev/test2 bash "$tool"; then exit 1; fi
mkdir -p fixture-etc/furros
echo UI_LANG=de > fixture-etc/furros/settings.conf
if MOUNTS='/boot/efi' DEVICE=/dev/test2 bash "$tool" 2>stderr; then exit 1; fi
grep -q 'Hänge vor der Aktualisierung' stderr
rm fixture-etc/furros/settings.conf
[[ ! -e $LOG ]]
MOUNTS=/boot/efi DEVICE=/dev/test1 FAIL=no-failure bash "$tool" >/dev/null
grep -q 'full-upgrade' "$LOG"
if FAIL=remote-ls bash "$tool" --check; then exit 1; fi
[[ $(FAIL=no-failure bash "$tool" --check) == 1 ]]
mkdir -p fixture-bin
touch fixture-lib/update-center/release_channel.py
chmod +x fixture-lib/update-center/release_channel.py
printf '#!/bin/sh\nexit 5\n' > fixture-bin/python3
chmod +x fixture-bin/python3
if FAIL=no-failure bash "$tool" --check; then exit 1; fi
printf '#!/bin/sh\nexit 3\n' > fixture-bin/python3
[[ $(FAIL=no-failure bash "$tool" --check) == 1 ]]
printf '#!/bin/sh\necho 2\n' > fixture-bin/python3
[[ $(FAIL=no-failure bash "$tool" --check) == 3 ]]
printf '#!/bin/sh\nexit 1\n' > "$box/apt"
if FAIL=no-failure bash "$tool" --check; then exit 1; fi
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
