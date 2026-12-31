#!/usr/bin/env bash
# End-to-end archive and transition tests. All writes happen in private tmpfs.
# Input files are the local unsigned native launcher, its Python equivalent,
# and the directory containing the published signed index and core package.
set -euo pipefail
export LC_ALL=C
(( EUID != 0 && $# == 3 )) || { echo "Run unprivileged with LAUNCHER REFERENCE SIGNED_REPO" >&2; exit 2; }
command -v bwrap >/dev/null
test -f "$1" && test -f "$2" && test -f "$3/furros.gpg"
fixtures=$(mktemp -d)
trap 'rm -rf -- "$fixtures"' EXIT
cp "$3"/{furros.db,furros.db.sig,furros.gpg,furros-core-1.0.r202612260000-9-any.pkg.tar.zst,furros-core-1.0.r202612260000-9-any.pkg.tar.zst.sig} "$fixtures"
cat > "$fixtures/curl" <<'FETCH'
#!/usr/bin/bash
set -eu
while [[ $# -gt 0 && $1 != -o ]]; do shift; done
[[ $1 == -o && $3 == -- && $4 == https://*/1.0-beta.4.7/x86_64/* || $4 == https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta.4.7/* ]]
printf '%s\n' "$4" >> /run/downloads
if [[ -f /run/fallback && $4 == https://furros.xyz/* ]]; then exit 7; fi
if [[ -f /run/change-version ]]; then echo 'furros-new 1.0-1' >> /run/packages; fi
if [[ -f /run/change-source ]]; then echo '# edited' >> /etc/pacman.d/furros-mirrorlist; fi
cp "/fixtures/${4##*/}" "$2"
if [[ -f /run/bad-index && $4 == */furros.db ]]; then
    printf x >> "$2"
fi
FETCH
cat > "$fixtures/pacman" <<'QUERY'
#!/usr/bin/bash
set -eu
case "$1" in
    -Q) cat /run/packages;;
    -Dk) test ! -f /run/bad-db;;
    -Qq) cut -d' ' -f1 /run/packages | grep '^furros-';;
    -Qqo)
        if [[ -f /run/wrong-owner ]]; then echo other; exit; fi
        if grep -q '^furros-core ' /run/packages; then
            case "$2" in
              */build-version) echo furros-core;;
              */furros-report) echo furros-report;;
              */furros-control-center) echo furros-control-center;;
              */furros-update) echo furros-update;;
              *) exit 3;;
            esac
        else
            echo furros-branding
        fi;;
    *) echo "Unexpected real operation $*" >&2; exit 89;;
esac
QUERY
cat > "$fixtures/oldlib" <<'OLD'
#!/usr/bin/bash
echo glibc 2.10
OLD
chmod 755 "$fixtures"/{curl,pacman,oldlib}
wrap=(bwrap --unshare-all --uid 0 --gid 0 --die-with-parent --new-session
    --clearenv --setenv PATH /usr/bin:/bin --setenv HOME /tmp --setenv LC_ALL C.UTF-8
    --ro-bind /usr /usr --tmpfs /run --tmpfs /etc --dev /dev --proc /proc
    --tmpfs /tmp --tmpfs /var --symlink usr/bin bin --symlink usr/lib lib --symlink usr/lib lib64
    --tmpfs /usr/local --tmpfs /usr/share/furros --tmpfs /usr/share/pacman/keyrings
    --ro-bind "$fixtures" /fixtures --ro-bind "$fixtures/pacman" /usr/bin/pacman
    --ro-bind "$fixtures/curl" /usr/bin/curl --ro-bind "$1" /launch --ro-bind "$2" /reference)
"${wrap[@]}" --ro-bind "$fixtures/oldlib" /usr/bin/getconf /usr/bin/bash -euc '
    mkdir /var/tmp
    if bash /launch --check >/tmp/msg 2>&1; then exit 1;fi
    grep -q "glibc" /tmp/msg
    test ! -e /run/furros-migration.lock
    echo "PASS: incompatible glibc stopped before changes"'
"${wrap[@]}" /usr/bin/bash -euo pipefail -s <<'INSIDE'
trap 'r=$?; echo "Failure on line $LINENO" >&2; tail -10 /run/msg >&2 || :; exit $r' ERR
mkdir -p /var/tmp /var/lib/pacman/{local,sync} /etc/pacman.d /usr/local/bin /var/lib/furros-migration
mkdir /tmp/payload
cd /tmp/payload
sed -n "/<<'FURROS_47'\$/,/^FURROS_47\$/{ /FURROS_47/d; p; }" /launch | base64 -d | tar --no-same-owner -xz
chmod 700 .
test -f upgrade-47
sha256sum legacy.sh
state=/var/lib/furros-migration
marker=$state/arch-47-running
source=/etc/pacman.d/furros-mirrorlist
brand=/usr/share/furros/build-version
legacy=1.0-beta.4.6
target=1.0-beta.4.7
function release() {
    printf 'ID=furros\nID_LIKE=arch\nVERSION_ID=%s\n' "$1" >/etc/os-release
    printf '%s\n' "$1" > "$brand"
}
release "$legacy"
cp /fixtures/furros.gpg /usr/share/pacman/keyrings/
echo '5F0751FABFB70AB57362FFB4B72F620D0762C85A:4:' >/usr/share/pacman/keyrings/furros-trusted
cat >/etc/pacman.conf <<'PACMAN'
[options]
Architecture = auto
SigLevel = Required TrustedOnly
[furros]
SigLevel = Required TrustedOnly
Include = /etc/pacman.d/furros-mirrorlist
PACMAN
printf '# preserved\nServer = https://furros.xyz/repo/%s/x86_64\n' "$legacy" > /run/original
cp /run/original "$source"
echo -e '#!/usr/bin/bash\necho resumed >>/run/resumed\ntest ! -e /run/resume-failed' >/usr/local/bin/furros-update
chmod +x /usr/local/bin/furros-update
touch /usr/local/bin/{furros-control-center,furros-report}
printf 'furros-%s 1.0-1\n' academy branding drivers keyring mirrorlist staya wallpapers > /run/baseline
printf 'nvidia-580xx-utils 580.196.11-1\nlinux 7.3.11-2\n' >>/run/baseline
cp /run/baseline /run/packages
function run_ok() {
    "$@" >/run/msg 2>&1 < /dev/null
    printf 'PASS: %s\n' "$*"
}
function reject() {
    local phrase=$1
    shift
    if "$@" >/run/msg 2>&1 < /dev/null; then echo "Unexpected acceptance $*" >&2; return 1;fi
    grep -Fq "$phrase" /run/msg || { cat /run/msg >&2; return 1; }
    printf 'PASS: refused %s\n' "$phrase"
}
function approved() { printf '4.7\n' | ./upgrade-47; }
function joined() { printf '4.7\n' | bash /launch; }

run_ok bash /reference --check
cp /run/msg /run/reference
run_ok bash /launch --check
diff -u /run/reference /run/msg
grep -q '580xx' /run/msg
test ! -e "$marker"
cmp "$source" /run/original
cmp /run/packages /run/baseline
test ! -e "$source.before-47"
echo 'PASS: signed source check matches reference, no writes to packages or sources'
cp legacy.sh /tmp/reference-legacy
printf x >>legacy.sh
release 1.0-beta.4.1
reject 'Неверная сумма компонента перехода' ./upgrade-47 --check
cmp /run/packages /run/baseline
cp /tmp/reference-legacy legacy.sh
release "$legacy"
touch /run/fallback
run_ok ./upgrade-47 --check
grep -q 'https://furros.ru/' /run/msg
touch /run/bad-index
reject 'Нет проверенного источника' ./upgrade-47 --check
rm /run/bad-index
reject 'Отменено' bash /launch
test ! -e "$marker"
cmp "$source" /run/original
touch /run/archiso
reject 'Запустите через sudo' ./upgrade-47 --check
rm /run/archiso
echo 'ID_LIKE=ubuntu' >>/etc/os-release
reject 'только для FurrOS Arch' ./upgrade-47 --check
for v in 1.0-beta.4.2 1.0-beta.4.3 1.0-beta.4.3.2 1.0-beta.4.3.2.1 1.0-beta.4.5;do
    release "$v"
    run_ok bash /reference --check
    cp /run/msg /run/reference
    run_ok ./upgrade-47 --check
    diff -u /run/reference /run/msg
    grep -q 'Подтверждена подпись 4.7' /run/msg
done
release "$legacy"
touch /run/wrong-owner
reject 'подтвердить пакеты' ./upgrade-47 --check
rm /run/wrong-owner
for name in arch-47-reboot preview-46-reboot preview-45-reboot; do
    cat /proc/sys/kernel/random/boot_id >"$state/$name"
    reject 'перезагрузитесь' ./upgrade-47 --check
    printf 'previous-boot\n' >"$state/$name"
done
mkdir "$state/4.2"
echo pending >"$state/4.2/legacy-boot"
reject 'загрузчика 4.2' ./upgrade-47 --check
echo complete >"$state/4.2/legacy-boot"
touch /var/lib/pacman/db.lck
reject 'другую операцию pacman' ./upgrade-47 --check
rm /var/lib/pacman/db.lck
echo 'Server = https://example.invalid/repo/x86_64' >>"$source"
reject 'Пользовательские настройки сохранены' ./upgrade-47 --check
cp /run/original "$source"
exec 8>>/run/furros-migration.lock
flock -n 8
reject 'Другой экземпляр мигратора' ./upgrade-47 --check
flock -u 8
./update_journal init
exec 9</run/furros-update
flock -n 9
reject 'идёт системное обновление' joined
flock -u 9
touch /run/change-version
reject 'изменилась во время проверки' approved
cp /run/baseline /run/packages
rm /run/change-version
touch /run/change-source
reject 'изменилась во время проверки' approved
rm /run/change-source
grep -q '# edited' "$source"
cp /run/original "$source"
test ! -e "$marker"
test ! -e "$source.before-47"
# Only replace subprocess endpoints in the private extracted test copy.
# Signed index, verification, pacman-conf, update_journal and source writes stay real.
cat >furros-update <<'UP'
#!/usr/bin/bash
set -euo pipefail
source "$(dirname "$0")"/update_safety.sh
[[ ${FURROS_KEEP_UPDATE_CHANNEL:-} == 1 && -n ${FURROS_UPDATE_FD:-} ]]
update_acquire
test -e /var/lib/furros-migration/arch-47-running
grep -q '^Server = https://furros.ru/repo/1.0-beta.4.7' /etc/pacman.d/furros-mirrorlist
echo inherited > /run/lock-result
case "$(cat /run/result)" in
    nochange) exit 7;;
    nochange-edit) echo '# user' >>/etc/pacman.d/furros-mirrorlist; exit 7;;
    partial) echo "unrelated 1.2-1" >>/run/packages; exit 7;;
    success)
        sed -i 's/^VERSION_ID=.*/VERSION_ID=1.0-beta.4.7/' /etc/os-release
        echo '1.0-beta.4.7' > /usr/share/furros/build-version
        printf 'furros-%s 1.0-1\n' control-center core report update desktop >>/run/packages
        ;;
esac
UP
cat > update_keys <<'KEYS'
#!/usr/bin/bash
test ! -f /run/trust-failed
KEYS
chmod +x update_keys furros-update
echo nochange >/run/result
printf 'foreign\n' >"$source.before-47"
reject 'предыдущую копию' approved
test ! -e "$marker"
cmp "$source" /run/original
grep -qx 'foreign' "$source.before-47"
rm "$source.before-47"
touch "$marker"
reject 'Прежние источники сохранены' approved
test -e "$marker"
rm "$marker"
ln -s /run/baseline "$marker"
reject 'Вместо файла обнаружена ссылка' approved
cmp /run/packages /run/baseline
rm "$marker"
reject 'Прежние источники сохранены' approved
test -e /run/lock-result
cmp "$source" /run/original
cmp "$source.before-47" /run/original
test ! -e "$marker"
echo nochange-edit >/run/result
reject 'Source configuration changed' approved
grep -q '# user' "$source"
test -e "$marker"
cp /run/original "$source"
echo partial >/run/result
reject 'Пакеты изменились' approved
grep -q '1.0-beta.4.7' "$source"
test -e "$marker"
echo success >/run/result
run_ok approved
test ! -e "$marker"
grep -q 'Установлена FurrOS 4.7' /run/msg
cmp "$source.before-47" /run/original
run_ok ./upgrade-47 --check
test ! -e /run/resumed
touch "$marker"
run_ok ./upgrade-47 --check
grep -q 'Осталась проверка' /run/msg
test -e "$marker"
test ! -e /run/resumed
touch /run/resume-failed
reject 'Проверьте журнал' ./upgrade-47
test -e "$marker"
rm /run/resume-failed
run_ok ./upgrade-47
test ! -e "$marker"
test "$(wc -l </run/resumed)" = 2
touch /run/trust-failed
reject 'verify-keys' ./upgrade-47 --check
rm /run/trust-failed
sed -i '/^furros-control-center /d' /run/packages
reject 'furros-control-center' ./upgrade-47 --check
sed -i '/^furros-branding /d' /run/packages
run_ok ./upgrade-47 --check
grep -q 'Используйте furros-update' /run/msg
echo 'PASS: complete transition, fail-closed resume, partial rollback policy'
INSIDE
