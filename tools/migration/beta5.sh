#!/usr/bin/env bash
# FurrOS Arch. Append the original signed bridge with build-beta5.sh.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/local/bin
umask 077
unset BASH_ENV ENV TAR_OPTIONS PYTHONHOME PYTHONPATH
readonly target=1.0-beta5 bridge=1.0-beta.4.7
readonly updater=/usr/local/bin/furros-update state=/var/lib/furros-migration
readonly bridge_hash=4354c00486e6f9c82ba581055285017df6cb140762c08df29d76aaa40f0e208c
say() { printf '%s\n' "$@"; }
stop() { say "$@" >&2; exit 1; }

# Never source /etc/os-release or evaluate its contents as shell code.
field() {
    awk -v key="$1" 'index($0,key "=")==1 {
        if(++n>1) exit 1
        value=substr($0,length(key)+2)
        if(value ~ /^"[^"]*"$/ || value ~ /^\047[^\047]*\047$/)
            value=substr(value,2,length(value)-2)
        print value
    }' /etc/os-release
}

confirm() {
    local answer
    say 'Сохраните копию важных файлов и подключите питание.' \
        'Цель — FurrOS 1.0-beta5, открытый бета-тест. После перехода активен тестовый канал.'
    printf '%s' 'Чтобы продолжить, введите 5 и нажмите Enter. Любой другой ответ отменит переход. '
    IFS= read -r answer && [[ $answer == 5 ]] || stop 'Переход отменён.'
}

from_bridge() {
    local plan expected
    [[ -f $updater && -x $updater && ! -L $updater &&
       -f /usr/share/furros/build-version && ! -L /usr/share/furros/build-version &&
       $(cat /usr/share/furros/build-version) == "$bridge" &&
       $(pacman -Qqo "$updater") == furros-update &&
       $(pacman -Qqo /usr/share/furros/build-version) == furros-core ]] ||
        stop 'Не удалось подтвердить установленную систему. Проверьте пакеты FurrOS.'
    [[ -z ${FURROS_KEEP_UPDATE_CHANNEL:-} ]] || stop 'Отключена проверка канала. Откройте новый терминал.'
    # The shipped updater checks the repo signature and plans in an isolated db.
    # Require the release and its branding transaction, not just a successful refresh.
    say 'Проверяю доступность подписанных пакетов Beta 5…'
    plan=$("$updater" --plan) || stop 'Не удалось составить план. Проверьте сеть и выполните furros-update --plan.'
    expected='FurrOS · 1.0.r202612310000-3 · https://github.com/FurrOS-linux/FurrOS/releases/download/v1.0-beta5'
    if ! grep -Fxq -- "$expected" <<<"$plan" ||
       ! grep -Eq '^furros-branding [^ ]+ -> 1\.0\.r202612310000-3$' <<<"$plan"; then
        stop 'В плане нет ожидаемой Beta 5. Проверьте furros-update --plan и настройки источников.'
    fi
    say "$plan"
    if [[ $mode == --check ]]; then return; fi
    confirm
    "$updater" || stop 'Обновление прервано. Проверьте furros-update --status и журнал pacman.'
    [[ $(field VERSION_ID) == "$target" && $(cat /usr/share/furros/build-version) == "$target" ]] ||
        stop 'Обновление до Beta 5 не подтверждено. Проверьте furros-update --status.'
    say 'Установлена FurrOS 1.0-beta5. Перезагрузите компьютер.'
}

legacy() {
    if [[ $mode != --check ]]; then
        say 'Сначала штатный мигратор обновит старую систему до промежуточного выпуска.' \
            'Он запросит отдельное подтверждение. После каждой требуемой перезагрузки повторите эту команду.'
        confirm
    fi
    work=$(mktemp -d /var/tmp/furros-beta5.XXXXXXXX)
    trap 'rm -f -- "$work/bridge.sh"; rmdir -- "$work"' EXIT
    emit_bridge >"$work/bridge.sh"
    printf '%s  %s\n' "$bridge_hash" "$work/bridge.sh" | sha256sum --strict --check --status ||
        stop 'Встроенный мигратор повреждён. Скачайте файл заново.'
    /usr/bin/bash "$work/bridge.sh" "$@"
    if [[ $mode == --check ]]; then
        say 'Проверен ближайший этап. Для перехода повторите команду без --check.'
    else
        say 'До Beta 5 остался ещё один или несколько этапов.' \
            'Перезагрузите компьютер и повторите ту же команду в установленной FurrOS.'
    fi
}

main() {
    (( $# <= 1 )) || stop 'Допустим только параметр --check.'
    mode=${1:-}
    case "$mode" in
        -h|--help)
            say 'FurrOS Arch x86_64 → 1.0-beta5 · ОТКРЫТЫЙ БЕТА-ТЕСТ' \
                'Без параметров — интерактивный переход. --check — проверка ближайшего этапа.' \
                'После запрошенной перезагрузки повторите ту же команду.'
            return ;;
        --check|'') ;;
        *) stop 'Допустим только параметр --check.' ;;
    esac
    [[ $(uname -m) == x86_64 && -r /etc/os-release && -r /proc/cmdline &&
       ! -e /run/archiso && ! -e /usr/share/furros/ubuntu-live && ! -L $state ]] ||
        stop 'Запустите команду в установленной FurrOS Arch x86_64.'
    if [[ " $(cat /proc/cmdline) " == *' systemd.volatile=overlay '* || $(findmnt -n -o FSTYPE /) == overlay ]]; then
        stop 'Загрузите обычную FurrOS. Переход из Live или временного снимка отключён.'
    fi
    local id version bases
    id=$(field ID)
    version=$(field VERSION_ID)
    bases=$(field ID_LIKE)
    [[ -z $bases || ( " $bases " == *' arch '* && " $bases " != *' ubuntu '* ) ]] ||
        stop 'Этот мигратор предназначен только для FurrOS на базе Arch.'
    # The historical migration can temporarily expose the base Arch os-release.
    if [[ $id == arch && -d $state/4.3 && ! -L $state/4.3 && ! -e $state/4.3/guided-complete ]]; then
        legacy "$@"
        return
    fi
    [[ $id == furros ]] || stop 'Обнаружена другая система. Нужна установленная FurrOS.'
    case "$version" in
        "$target")
            [[ $(cat /usr/share/furros/build-version) == "$target" ]] || stop 'Проверьте furros-update --status.'
            say 'Beta 5 уже установлена. Для следующих обновлений используйте furros-update.' ;;
        "$bridge")
            [[ " $bases " == *' arch '* ]] || stop 'Не удалось подтвердить основу Arch.'
            from_bridge ;;
        1.0|1.0-beta.[1-4]|1.0-beta.[1-4].*) legacy "$@" ;;
        *) stop 'Версия не поддерживается. Откат не выполняется.' ;;
    esac
}
