#!/usr/bin/env bash
# Openbox startup for the two Live X11 fallbacks only.
set -u
export PATH=/usr/local/bin:/usr/bin:/bin
[[ $EUID != 0 && -n ${DISPLAY:-} ]] || exit 1
[[ -d /run/archiso || -f /usr/share/furros/ubuntu-live ]] || exit 1
grep -qFw furros.live=safe /proc/cmdline || exit 1

network() {
    local language='' locale='' runtime=${XDG_RUNTIME_DIR:-}
    local file="$runtime/furros-live-language"
    if [[ $runtime == /* && -f $file && ! -L $file ]]; then
        IFS= read -r -n 3 language < "$file" || :
    fi
    case "$language" in
        ru) locale=ru_RU.UTF-8 ;;
        en) locale=en_US.UTF-8 ;;
        de) locale=de_DE.UTF-8 ;;
        es) locale=es_ES.UTF-8 ;;
        pl) locale=pl_PL.UTF-8 ;;
    esac
    if [[ $locale ]]; then
        env -u LANGUAGE LANG="$locale" LC_ALL="$locale" nmtui connect
    else
        nmtui connect
    fi
}

if [[ ${1:-} == --menu ]]; then
    while true; do
        printf '\nFurrOS Live\n'
        printf '  Enter   Установщик / Open installer\n'
        printf '  n       Сеть / Network\n'
        printf '  d       Диагностика / Diagnostics\n'
        printf '  t       Терминал / Shell\n'
        read -r -p '> ' action || exit 0
        case "$action" in
            '') /usr/local/bin/furros-installer ;;
            n|N) network ;;
            d|D) /usr/local/bin/furros-live-report ;;
            t|T) /bin/bash -i ;;
        esac
    done
fi

xset s off -dpms >/dev/null 2>&1 || :
# shellcheck source=/dev/null
if source /usr/lib/furros/x11-output.sh; then
    furros_enable_output
    (sleep 3; furros_enable_output) &
fi
/usr/local/bin/furros-installer
# Openbox stays alive after its startup application exits. Keep a way back
# to the installer even if the user closed the terminal window by mistake.
rapid=0
while true; do
    started=$SECONDS
    /usr/bin/xfce4-terminal --disable-server -x "$0" --menu
    if (( SECONDS - started < 2 )); then
        ((rapid+=1))
        (( rapid >= 3 )) && break
    else
        rapid=0
    fi
    sleep 1
    timeout 4 xrandr --query >/dev/null 2>&1 || break
done
