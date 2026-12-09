#!/usr/bin/env bash
# Build the one-file launcher from a verified archive and the current migration sources.
set -euo pipefail

src=$(realpath -- "$(dirname -- "$0")")
bundle=$(realpath -e -- "${1:?Pass the directory containing the signed migration archive}")
output=${2:?Pass the output .sh path}
archive="$bundle/furros-4.2-migration.tar.gz"
fingerprint=37B416746728B351E93F41265FFA17E1067D5A38
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT

gpgv --status-fd 1 --keyring "$bundle/furros-iso-signing.gpg" "$archive.sig" "$archive" >"$stage/status"
awk -v fingerprint="$fingerprint" '
    $1=="[GNUPG:]" && $2=="VALIDSIG" && $3==fingerprint { verified=1 }
    END { exit !verified }
' "$stage/status"
mkdir "$stage/payload"
for item in repository.json furros-repo-signing.gpg; do
    tar -xOzf "$archive" "$item" >"$stage/payload/$item"
done
install -m 0644 "$src/migrate.py" "$src/../../src/installer/repo_urls.py" "$stage/payload/"
tar --sort=name --owner=0 --group=0 -czf "$stage/payload.tar.gz" -C "$stage/payload" .
digest=$(sha256sum "$stage/payload.tar.gz")
{
    cat <<'LAUNCHER'
#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
    --help|-h)
        printf '%s\n' '🐾 FurrOS · переход на 4.2' \
            'Запуск: bash FurrOS-4.2-Migrate.sh' \
            'Проверка без установки: bash FurrOS-4.2-Migrate.sh --check' \
            'После первого этапа старой FurrOS запустите тот же файл после перезагрузки.'
        exit 0 ;;
    ''|--check) ;;
    *) printf 'Неизвестный параметр: %s\n' "$1" >&2; exit 2 ;;
esac
(( $# <= 1 )) || exit 2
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
    printf 'printf "%%s  %%s\\n" %q "$stage/bundle.tar.gz" | sha256sum --check --status\n' "${digest%% *}"
    cat <<'LAUNCHER'
tar -xzf "$stage/bundle.tar.gz" -C "$stage"
python3 "$stage/migrate.py" --guided "$@"
LAUNCHER
} >"$stage/launcher"
bash -n "$stage/launcher"
install -m 0755 "$stage/launcher" "$output"
