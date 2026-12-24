#!/usr/bin/env bash
# Build the one-file launcher from a verified archive and the current migration sources.
set -euo pipefail

src=$(realpath -- "$(dirname -- "$0")")
bundle=$(realpath -e -- "${1:?Pass the directory containing the signed migration archive}")
output=${2:?Pass the output .sh path}
: "${SOURCE_DATE_EPOCH:?}"
[[ ! -e $output && ! -L $output ]] || { echo 'Output already exists.' >&2; exit 1; }
archive="$bundle/furros-4.3-migration.tar.gz"
fingerprint=37B416746728B351E93F41265FFA17E1067D5A38
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

gpgv --status-fd 1 --keyring "$bundle/furros-iso-signing.gpg" "$archive.sig" "$archive" >"$stage/status"
awk -v fingerprint="$fingerprint" '
    $1=="[GNUPG:]" && $2=="VALIDSIG" && ($3==fingerprint || $12==fingerprint) { verified=1 }
    $1=="[GNUPG:]" && $2 ~ /^(BADSIG|ERRSIG|EXPSIG|EXPKEYSIG|REVKEYSIG|KEYEXPIRED|KEYREVOKED)$/ { bad=1 }
    END { exit (!verified || bad) }
' "$stage/status"
mkdir -m 0755 "$stage/payload"
# The signed R4 archive ships a standalone launcher. Read only the two
# data files from its payload, without running any code from the archive.
prefix=
if tar -tzf "$archive" | grep -Fx 'FurrOS-4.3-Migrate.sh' >/dev/null; then
    tar -xOzf "$archive" FurrOS-4.3-Migrate.sh |
        sed -n "/^base64 -d .*<<'FURROS_PAYLOAD'$/,/^FURROS_PAYLOAD$/{ /^base64 /d; /^FURROS_PAYLOAD$/d; p; }" |
        base64 -d > "$stage/legacy.tar.gz"
    archive="$stage/legacy.tar.gz"
    prefix=./
fi
for item in repository.json furros-repo-signing.gpg; do
    tar -xOzf "$archive" "$prefix$item" >"$stage/payload/$item"
    test -s "$stage/payload/$item"
done
chmod 0644 "$stage/payload/repository.json" "$stage/payload/furros-repo-signing.gpg"
install -m 0644 "$src/migrate.py" "$src/../../tools/furros_data/repo_urls.py" "$src/../../tools/furros_data/mirrors.py" "$stage/payload/"
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner -C "$stage/payload" -cf - . |
    gzip -n > "$stage/payload.tar.gz"
digest=$(sha256sum "$stage/payload.tar.gz")
{
    cat <<'LAUNCHER'
#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
    --help|-h)
        printf '%s\n' '🐾 FurrOS · переход на 4.3' \
            "Запуск: bash ${0##*/}" \
            "Проверка без установки: bash ${0##*/} --check" \
            "Проверка локальной системы: bash ${0##*/} --inspect" \
            'После первого этапа старой FurrOS запустите тот же файл после перезагрузки.'
        exit 0 ;;
esac
for option in "$@"; do
    case "$option" in
        --check|--inspect|--from-legacy) ;;
        *) printf 'Неизвестный параметр: %s\n' "$option" >&2; exit 2 ;;
    esac
done
if (( EUID != 0 )); then
    exec sudo -- bash "$(realpath -- "$0")" "$@"
fi
umask 077
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
base64 -d >"$stage/bundle.tar.gz" <<'FURROS_PAYLOAD'
LAUNCHER
    base64 "$stage/payload.tar.gz"
    printf 'FURROS_PAYLOAD\n'
    printf 'printf "%%s  %%s\\n" %q "$stage/bundle.tar.gz" | sha256sum --check --status || { echo "Migration payload checksum failed." >&2; exit 1; }\n' "${digest%% *}"
    cat <<'LAUNCHER'
tar -xzf "$stage/bundle.tar.gz" -C "$stage"
python3 "$stage/migrate.py" --guided "$@"
LAUNCHER
} >"$stage/launcher"
bash -n "$stage/launcher"
install -m 0755 "$stage/launcher" "$output"
