#!/usr/bin/env bash
# Exercise the launcher without a network, privileges or any host package operation.
set -euo pipefail
export LC_ALL=C
unset FURROS_KEEP_UPDATE_CHANNEL BASH_ENV ENV
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cd "$(dirname "$(realpath "$0")")"
export fixture=$scratch
# Redirect only absolute system paths. Keep the actual plan, parsing and consent logic.
sed -e 's|/etc/os-release|$fixture/release|g' -e 's|/proc/cmdline|$fixture/cmdline|g' \
    -e 's|/usr/share/furros/|$fixture/|g' -e 's|/var/lib/furros-migration|$fixture/state|g' \
    -e 's|/usr/local/bin/furros-update|$fixture/update|g' -e 's|/run/archiso|$fixture/live|g' \
    -e 's|/var/tmp/furros-beta5|$fixture/legacy|g' beta5.sh > "$fixture/launcher"
grep -Fq 'readonly updater=$fixture/update' "$fixture/launcher"
cat >> "$fixture/launcher" <<'STUB'
uname() { echo x86_64; }
findmnt() { echo "${fs:-ext4}"; }
pacman() {
    [[ $1 == -Qqo ]] || exit 80
    case "$2" in
      "$fixture/update") echo furros-update ;;
      "$fixture/build-version") echo furros-core ;;
      *) exit 81 ;;
    esac
}
emit_bridge() { echo 'exit 87'; }
main "$@"
STUB
cat > "$fixture/update" <<'STUB'
#!/usr/bin/env bash
set -eu
case "${1:-}" in
  --plan) cat "$fixture/plan" ;;
  '') touch "$fixture/applied" ;;
  *) exit 82 ;;
esac
STUB
chmod +x "$fixture/update"
touch "$fixture/cmdline"
release() {
    printf 'ID=furros\nID_LIKE="arch"\nVERSION_ID="%s"\n' "$1" > "$fixture/release"
    echo "$1" > "$fixture/build-version"
}
reject() {
    local msg=$1
    shift
    if bash "$fixture/launcher" "$@" > "$fixture/out" 2>&1; then
        echo "Expected refusal: $msg"; exit 1
    fi
    grep -Fq -- "$msg" "$fixture/out" || { cat "$fixture/out"; exit 1; }
    test ! -e "$fixture/applied"
}
release 1.0-beta.4.7
reject 'только параметр' --force
fs=overlay reject 'временного снимка' --check
touch "$fixture/live"
reject 'установленной FurrOS' --check
rm "$fixture/live"
echo 'ID=furros' >> "$fixture/release"
if bash "$fixture/launcher" --check > "$fixture/out" 2>&1; then exit 1; fi
test ! -e "$fixture/applied"
release 1.0-beta.4.7
echo 'furros-branding 1 -> 1.0.r202612310000-3' > "$fixture/plan"
reject 'В плане нет' --check
echo 'FurrOS · 1.0.r202612310000-3 · https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta5' > "$fixture/plan"
reject 'В плане нет' --check
echo 'furros-branding 1 -> 1.0.r202612310000-3' >> "$fixture/plan"
FURROS_KEEP_UPDATE_CHANNEL=1 reject 'проверка канала' --check
bash "$fixture/launcher" --check > "$fixture/out"
reject 'Переход отменён' <<< no
release 1.0-beta.4.6
reject 'Переход отменён' <<< no
reject 'Встроенный мигратор повреждён' --check
release 1.0-beta.6
reject 'не поддерживается' --check
release 1.0-beta5
bash "$fixture/launcher" > "$fixture/out"
grep -Fq 'уже установлена' "$fixture/out"
test ! -e "$fixture/applied"
echo LAUNCHER_GUARDS_OK
