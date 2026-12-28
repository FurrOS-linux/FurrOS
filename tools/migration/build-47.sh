#!/usr/bin/env bash
# Assemble the single Arch upgrade launcher. The detached release signature is added separately.
set -euo pipefail
export LC_ALL=C
here=$(dirname "$(realpath "$0")")
root=$(realpath "$here/../..")
input=$(realpath -e "$1")
out=$(realpath -m "$2")
: "${SOURCE_DATE_EPOCH:?Specify the reproducible source timestamp}"
[[ $SOURCE_DATE_EPOCH =~ ^[0-9]+$ && ! -e $out && ! -L $out ]] || exit 2
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
payload=$stage/payload
mkdir "$payload"
# A public rebuild can reuse the same signed boot conversion after the
# staging release is archived. Never execute either input launcher.
previous="$input/FurrOS-Migrate-to-4.7.sh"
if [[ -f $previous ]]; then
    delimiter=FURROS_47
    sha=4354c00486e6f9c82ba581055285017df6cb140762c08df29d76aaa40f0e208c
else
    previous="$input/FurrOS-Migrate-to-4.6.sh"
    delimiter=FURROS_46
    sha=af7f41ced6180a09e221b12609c6875d06249ae46d932154624801ec658bba1f
fi
echo "$sha  $previous" | sha256sum --check --status
gpg --no-options --batch -o "$stage/iso.gpg" --dearmor "$here/../furros-iso-signing-public.asc"
gpgv --status-fd 1 --keyring "$stage/iso.gpg" "$previous.sig" "$previous" > "$stage/status"
grep -Eq '^\[GNUPG:\] VALIDSIG (37B416746728B351E93F41265FFA17E1067D5A38 |.* 37B416746728B351E93F41265FFA17E1067D5A38$)' "$stage/status"
# Only retain the early system and bootloader conversion from the pinned release.
sed -n "/<<'$delimiter'$/,/^$delimiter$/{ /$delimiter/d; p; }" "$previous" |
    base64 -d | tar -xzOf - ./legacy.sh > "$payload/legacy.sh"
echo "6b01a99124e4f13fdcc7a733e145407b589ab690cc6d7ba79fca24278a124dd8  $payload/legacy.sh" | sha256sum --check --status
install -m644 "$here"/{channel_46.py,channel_47.py,migrate_all.py} "$payload/"
install -m644 "$root"/src/update-center/{release_channel.py,update_journal.py,update_keys.py,xorg_guard.py,03-furros-xorg.hook} "$payload/"
# Use the same CLI and boot checks even when the installed updater predates them.
sed -e 's|^source /usr/lib/furros/update-center/update_safety.sh$|source "$(dirname "$0")/update_safety.sh"|' \
    -e 's|^    guard=/usr/lib/furros/update-center/xorg_guard.py$|    guard="$(dirname "$0")/xorg_guard.py"|' \
    "$root/profile/airootfs/usr/local/bin/furros-update" > "$payload/furros-update"
sed 's|^update_journal=/usr/lib/furros/update-center/update_journal.py$|update_journal="$(dirname "$0")/update_journal.py"|' \
    "$root/src/update-center/update_safety.sh" > "$payload/update_safety.sh"
grep -Fqx 'source "$(dirname "$0")/update_safety.sh"' "$payload/furros-update"
grep -Fqx 'update_journal="$(dirname "$0")/update_journal.py"' "$payload/update_safety.sh"
grep -Fqx '    guard="$(dirname "$0")/xorg_guard.py"' "$payload/furros-update"
chmod 644 "$payload"/{legacy.sh,update_safety.sh}
chmod 755 "$payload/furros-update"
tar -C "$stage/payload" --sort=name --mtime="@$SOURCE_DATE_EPOCH" --mode='u=rwX,go=rX' \
    --owner=0 --group=0 --numeric-owner -cf - . | gzip -n > "$stage/payload.tgz"
{
    cat <<'LAUNCH'
#!/usr/bin/env bash
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/local/bin
if (( $# > 1 )); then exit 2; fi
case "${1:-}" in
    --check|'') ;;
    -h|--help)
        printf '%s\n' 'FurrOS 4.7 · Arch' \
            'Проверить систему без установки: bash FurrOS-Migrate-to-4.7.sh --check' \
            'Начать переход: bash FurrOS-Migrate-to-4.7.sh' \
            'Для старых выпусков после каждой запрошенной перезагрузки повторите ту же команду.'
        exit 0 ;;
    *) echo 'Допустим только параметр --check.' >&2; exit 2 ;;
esac
if [[ -r /proc/cmdline ]] && grep -Eq '(^|[[:space:]])systemd\.volatile=overlay([[:space:]]|$)' /proc/cmdline; then
    echo 'Временный снимок. Сохраните файлы отдельно и выберите обычный пункт FurrOS в меню загрузки.' >&2
    exit 1
fi
if (( EUID != 0 )); then
    exec /usr/bin/sudo -- /usr/bin/bash "$(realpath "$0")" "$@"
fi
umask 077
unset PYTHONHOME PYTHONPATH TAR_OPTIONS GZIP BASH_ENV ENV
export TMPDIR=/var/tmp
stage=$(mktemp -d /var/tmp/furros-47.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
base64 -d > "$stage/payload.tgz" <<'FURROS_47'
LAUNCH
    base64 "$stage/payload.tgz"
    echo FURROS_47
    printf 'echo "%s  $stage/payload.tgz" | sha256sum --check --status\n' "$(sha256sum "$stage/payload.tgz" | cut -d' ' -f1)"
    cat <<'LAUNCH'
tar --no-same-owner -xzf "$stage/payload.tgz" -C "$stage"
# Point the private hook at the verified payload on systems that predate 4.7.
sed -i "s|/usr/lib/furros/update-center/xorg_guard.py|$stage/xorg_guard.py|" "$stage/03-furros-xorg.hook"
/usr/bin/python3 -I "$stage/channel_47.py" "$@"
LAUNCH
} >"$stage/launcher"
bash -n "$stage/launcher"
install -m755 "$stage/launcher" "$out"
sha256sum "$out"
