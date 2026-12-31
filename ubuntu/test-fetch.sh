#!/usr/bin/env bash
# Test the installer's download phase without a network or administrator access.
set -euo pipefail
# shellcheck source=ubuntu/target.sh
source <(sed -n '/^fetch_with_fallback() {$/,/^}$/p' "$(dirname "$0")/target.sh")
box=$(mktemp -d)
trap 'rm -rf -- "$box"' EXIT
cat > "$box/original" <<'LIST'
deb https://mirror.invalid/ubuntu resolute main
deb https://mirror.invalid/ubuntu resolute-updates main
deb https://mirror.invalid/ubuntu resolute-backports main
deb https://mirror.invalid/ubuntu resolute-security main
deb [signed-by=/usr/share/keyrings/third.gpg] https://third.invalid stable main
LIST
apt-get() {
    [[ "$*" == *"Dir::Etc::sourcelist=$box/list"* ]] || exit 1
    case "$*" in
        *'APT::Update::Error-Mode=any update') step=index ;;
        *'--download-only --no-remove install pkg1 pkg2') step=packages ;;
        *) exit 1 ;;
    esac
    echo "$step" >> "$box/log"
    if [[ $fail == always ]]; then return 1; fi
    if [[ $fail == "$step" ]] && [[ $(<"$box/original") == "$(<"$box/list")" ]]; then return 1; fi
    return 0
}
for fail in never index packages always; do
    cp "$box/original" "$box/list"
    : > "$box/log"
    apt_opts=()
    status=0
    fetch_with_fallback "$box/list" pkg1 pkg2 || status=$?
    [[ ${apt_opts[*]} == "-o Dir::Etc::sourcelist=$box/list" ]]
    steps=$(paste -sd, "$box/log")
    case "$fail" in
        never) [[ $(<"$box/original") == "$(<"$box/list")" ]]; [[ $steps == index,packages ]] ;;
        index) [[ $steps == index,index,packages ]] ;;
        packages) [[ $steps == index,packages,index,packages ]] ;;
        always) [[ $steps == index,index && $status == 1 ]]; continue ;;
    esac
    [[ $status == 0 ]]
    if [[ $fail != never ]]; then
        [[ $(grep -c '^deb https://archive.ubuntu.com/ubuntu resolute' "$box/list") == 3 ]]
        grep -Fxq 'deb https://security.ubuntu.com/ubuntu resolute-security main' "$box/list"
        grep -Fxq -- "$(tail -n 1 "$box/original")" "$box/list"
    fi
done
echo 'APT fallback tests passed'
