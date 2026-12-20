#!/usr/bin/env bash
# Build the one-file 4.6 migration tool. Signing is a separate release step.
set -euo pipefail
export LC_ALL=C
here=$(dirname "$(realpath "$0")")
input=$(realpath -e "$1")
out=$(realpath -m "$2")
: "${SOURCE_DATE_EPOCH:?Specify the reproducible source timestamp}"
[[ $SOURCE_DATE_EPOCH =~ ^[0-9]+$ && ! -e $out && ! -L $out ]] || exit 2
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/payload"
bash "$here/build-standalone.sh" "$input" "$stage/payload/legacy.sh"
hash=$(sha256sum "$stage/payload/legacy.sh" | cut -d' ' -f1)
sed -E "s/^LEGACY_HASH = .*/LEGACY_HASH = \"$hash\"/" "$here/migrate_all.py" > "$stage/payload/migrate_all.py"
grep -Fxq "LEGACY_HASH = \"$hash\"" "$stage/payload/migrate_all.py"
install -m644 "$here/channel_46.py" "$here/migrate_r4.py" "$here/preview-tag" "$stage/payload/"
chmod 644 "$stage/payload/migrate_all.py"
tar -C "$stage/payload" --sort=name --mtime="@$SOURCE_DATE_EPOCH" --mode='u=rwX,go=rX' \
    --owner=0 --group=0 --numeric-owner -cf - . | gzip -n > "$stage/payload.tgz"
{
    cat <<'LAUNCH'
#!/usr/bin/env bash
set -euo pipefail
export PATH=/usr/local/bin:/usr/bin:/bin
if (( $# > 1 )); then exit 2; fi
case "${1:-}" in
    --check|'') ;;
    -h|--help)
        printf '%s\n' 'FurrOS 4.6 · Arch и Ubuntu' \
            'Проверить систему без установки: bash FurrOS-Migrate-to-4.6.sh --check' \
            'Начать переход: bash FurrOS-Migrate-to-4.6.sh' \
            'Для старых выпусков после каждой запрошенной перезагрузки повторите ту же команду.'
        exit 0 ;;
    *) echo 'Допустим только параметр --check.' >&2; exit 2 ;;
esac
if (( EUID != 0 )); then
    exec /usr/bin/sudo -- /usr/bin/bash "$(realpath "$0")" "$@"
fi
umask 077
unset PYTHONHOME PYTHONPATH TAR_OPTIONS GZIP
export TMPDIR=/var/tmp
stage=$(mktemp -d /var/tmp/furros-46.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
base64 -d > "$stage/payload.tgz" <<'FURROS_46'
LAUNCH
    base64 "$stage/payload.tgz"
    echo FURROS_46
    printf 'echo "%s  $stage/payload.tgz" | sha256sum --check --status\n' "$(sha256sum "$stage/payload.tgz" | cut -d' ' -f1)"
    cat <<'LAUNCH'
tar --no-same-owner -xzf "$stage/payload.tgz" -C "$stage"
/usr/bin/python3 -I "$stage/migrate_all.py" "$@"
LAUNCH
} >"$stage/launcher"
bash -n "$stage/launcher"
install -m755 "$stage/launcher" "$out"
sha256sum "$out"
