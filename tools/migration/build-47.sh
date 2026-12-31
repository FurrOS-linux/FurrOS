#!/usr/bin/env bash
# Assemble the single Arch upgrade launcher. The detached release signature is added separately.
set -euo pipefail
export LC_ALL=C
mode=${3:-}
if (( $# < 2 || $# > 3 )) || [[ -n $mode && $mode != --native ]]; then
    echo "Usage: $0 SIGNED_INPUT NEW_LAUNCHER [--native]" >&2
    exit 2
fi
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
if [[ $mode == --native ]]; then
    # Compile for the host ABI. The verified boot component remains identical.
    cc="$root/src/update-center"
    build=$(realpath -m "${CARGO_TARGET_DIR:-$stage/target}")
    bins=(update_sources update_journal xorg_guard update_keys release_channel repair_mirrors)
    args=(--locked --release --offline --target-dir "$build" --target x86_64-unknown-linux-gnu)
    dirs="$build/x86_64-unknown-linux-gnu/release"
    tools=()
    for tool in "${bins[@]}"; do tools+=(--bin "$tool"); done
    cargo build "${args[@]}" --manifest-path "$cc/rust/Cargo.toml" --no-default-features "${tools[@]}"
    cargo build "${args[@]}" --manifest-path "$here/rust/Cargo.toml" --bin upgrade-47
    for tool in upgrade-47 "${bins[@]}"; do
        install -m755 "$dirs/$tool" "$payload/$tool"
    done
    for tool in upgrade-47 "${bins[@]}"; do
        readelf -V "$payload/$tool" | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | cut -d_ -f2
    done | sort -Vu | tail -1 > "$payload/native-min"
    [[ -s $payload/native-min ]]
    install -m644 "$cc/03-furros-xorg.hook" "$payload"
    for entry in furros-update update_safety.sh; do
        src="$root/profile/airootfs/usr/local/bin/furros-update"
        if [[ $entry == update_safety.sh ]]; then src=$cc/update_safety.sh; fi
        # Expand the payload location only when the installed script runs.
        # shellcheck disable=SC2016
        sed 's|/usr/lib/furros/update-center/|"$(dirname "$0")"/|g' "$src" > "$payload/$entry"
        bash -n "$payload/$entry"
        if grep -Eq '/usr/lib/furros/update-center/|python3|\.py([ "]+|$)' "$payload/$entry"; then
            echo "Non-portable helper in $entry" >&2
            exit 1
        fi
    done
    chmod 755 "$payload/furros-update"
    chmod 644 "$payload"/{legacy.sh,update_safety.sh}
else
    install -m644 "$here"/{channel_46.py,channel_47.py,migrate_all.py} "$payload/"
    install -m644 "$root"/src/update-center/{release_channel.py,update_journal.py,update_keys.py,update_sources.py,xorg_guard.py,03-furros-xorg.hook} "$payload/"
    # Preserve the portable 4.7 launcher on machines without the new ELF tools.
    portable_cli() {
        # shellcheck disable=SC2016
        sed -e 's|^source /usr/lib/furros/update-center/update_safety.sh$|source "$(dirname "$0")/update_safety.sh"|' \
            -e 's|^    guard=/usr/lib/furros/update-center/xorg_guard$|    guard="$(dirname "$0")/xorg_guard.py"|' \
            -e 's|hook_args=$("$guard" --hook-dirs)|hook_args=$(/usr/bin/python3 -I "$guard" --hook-dirs)|' \
            -e 's|^update_journal=/usr/lib/furros/update-center/update_journal$|update_journal="$(dirname "$0")/update_journal.py"|' \
            -e 's|"$update_journal"|python3 -I "$update_journal"|g' \
            -e 's|^source_helper=/usr/lib/furros/update-center/update_sources$|source_helper="$(dirname "$0")/update_sources.py"|' \
            -e 's|"$source_helper"|/usr/bin/python3 -I "$source_helper"|g' \
            -e 's|^release_channel=/usr/lib/furros/update-center/release_channel$|release_channel="$(dirname "$0")/release_channel.py"|' \
            -e 's|"$release_channel"|/usr/bin/python3 -I "$release_channel"|g' \
            -e 's|exec /usr/lib/furros/update-center/update_keys |exec /usr/bin/python3 -I "$(dirname "$0")/update_keys.py" |' \
            -e '/^    \/usr\/lib\/furros\/update-center\/repair_mirrors /{r '"$here/legacy-mirrors.sh" \
            -e 'd' -e '}' "$1"
    }
    portable_cli "$root/profile/airootfs/usr/local/bin/furros-update" > "$payload/furros-update"
    portable_cli "$root/src/update-center/update_safety.sh" > "$payload/update_safety.sh"
    for entry in furros-update update_safety.sh; do
        bash -n "$payload/$entry"
        if grep -Fq '/usr/lib/furros/update-center/' "$payload/$entry"; then
            echo "Non-portable update dependency in $entry" >&2
            exit 1
        fi
    done
    # shellcheck disable=SC2016
    grep -Fqx 'source "$(dirname "$0")/update_safety.sh"' "$payload/furros-update"
    # shellcheck disable=SC2016
    grep -Fqx 'update_journal="$(dirname "$0")/update_journal.py"' "$payload/update_safety.sh"
    # shellcheck disable=SC2016
    grep -Fqx '    guard="$(dirname "$0")/xorg_guard.py"' "$payload/furros-update"
    chmod 644 "$payload"/{legacy.sh,update_safety.sh}
    chmod 755 "$payload"/{furros-update,update_sources.py,release_channel.py}
fi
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
    # shellcheck disable=SC2016
    printf 'echo "%s  $stage/payload.tgz" | sha256sum --check --status\n' "$(sha256sum "$stage/payload.tgz" | cut -d' ' -f1)"
    cat <<'LAUNCH'
tar --no-same-owner -xzf "$stage/payload.tgz" -C "$stage"
# Point the private hook at the verified payload on systems that predate 4.7.
if [[ -f $stage/upgrade-47 ]]; then
    minimum=$(<"$stage/native-min")
    actual=$(getconf GNU_LIBC_VERSION 2>/dev/null || :)
    if [[ ! -x $stage/upgrade-47 ]]; then
        echo 'Запуск программы из /var/tmp запрещён. Установка не начата.' >&2
        exit 1
    fi
    if [[ ! $minimum =~ ^[0-9]+(\.[0-9]+)+$ || $actual != 'glibc '* ||
          $(vercmp "${actual#glibc }" "$minimum") != [01] ]]; then
        echo "Для этой сборки нужна glibc $minimum или новее. Используйте подписанный совместимый вариант перехода на 4.7." >&2
        exit 1
    fi
    sed -i "s|/usr/lib/furros/update-center/xorg_guard |$stage/xorg_guard |" "$stage/03-furros-xorg.hook"
    "$stage/upgrade-47" "$@"
    exit $?
fi
sed -i "s|/usr/lib/furros/update-center/xorg_guard |/usr/bin/python3 -I $stage/xorg_guard.py |" "$stage/03-furros-xorg.hook"
/usr/bin/python3 -I "$stage/channel_47.py" "$@"
LAUNCH
} >"$stage/launcher"
bash -n "$stage/launcher"
install -m755 "$stage/launcher" "$out"
sha256sum "$out"
