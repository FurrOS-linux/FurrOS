#!/usr/bin/env bash
# Simulate kernel upgrades in a private directory. No real ESP, EFI or root.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
sed -e 's@/etc/furros/furrboot-esp@./marker@g' -e 's@/boot/efi@./esp@g' \
    -e 's@/sys/firmware/efi@./efi@g' -e 's@/usr/share/furros/ubuntu-live@./live@g' \
    -e 's@/usr/bin/furrboot-update@./update@g' "$(dirname "$0")/kernel-furrboot" > "$tmp/hook"
cd "$tmp"
export PATH="$tmp:$PATH"
cat > findmnt <<'EOF'
#!/bin/sh
case "$*" in
    *--fstab*) echo /dev/vda1 ;;
    *"-t vfat"*) test -n "$MOUNTED" || exit 1; echo "$MOUNTED" ;;
    *) exit 2 ;;
esac
EOF
cat > update <<'EOF'
#!/bin/sh
test "$*" = '--boot ./esp' || exit 9
echo ok >> log
exit "${EXIT_STATUS:-0}"
EOF
chmod +x findmnt update
sh hook  # BIOS
mkdir -p efi esp/EFI/FurrOS
sh hook  # installation before the first menu is created
echo loader > esp/EFI/FurrOS/furrboot.efi
touch live
sh hook  # booted Live
rm live
test ! -f log
MOUNTED=/dev/vda1 sh hook  # 4.5
echo ./esp > marker
rmdir efi
MOUNTED=/dev/vda1 sh hook  # installed 4.6 in a rescue chroot
if MOUNTED='' sh hook; then exit 1; fi
if MOUNTED=/dev/vdb1 sh hook; then exit 1; fi
test "$(wc -l < log)" -eq 2
if MOUNTED=/dev/vda1 EXIT_STATUS=7 sh hook; then exit 1; else test "$?" -eq 7; fi
rm esp/EFI/FurrOS/furrboot.efi
if MOUNTED=/dev/vda1 sh hook; then exit 1; fi
test "$(wc -l < log)" -eq 3
echo 'Kernel hook tests passed.'
