#!/usr/bin/env bash
# Run only inside a throwaway Arch container. Exercise actual package transactions
# separately from boot migration, never run the installer or touch a host ESP.
set -euo pipefail
[[ -f /.dockerenv && $EUID == 0 && $1 == --disposable-container ]] || exit 2
export LC_ALL=C
key=5F0751FABFB70AB57362FFB4B72F620D0762C85A
hosts=(furros.xyz furros.online furros.ru)
printf 'Server = https://archive.archlinux.org/repos/2026/12/01/$repo/os/$arch\n' >/etc/pacman.d/mirrorlist
pacman-key --init
pacman-key --populate archlinux
for host in "${hosts[@]}"; do
    if curl --proto '=https' --connect-timeout 10 --max-time 30 --retry 2 -fsS \
            "https://$host/repo/1.0-beta.4.7/x86_64/furros.gpg" -o /tmp/project.gpg.part; then
        mv /tmp/project.gpg.part /tmp/project.gpg
        break
    fi
done
test -s /tmp/project.gpg
gpg --batch --show-keys --with-colons /tmp/project.gpg |
    awk -F: -v expected="$key" '$1=="pub" {n++} $1=="fpr" && !f {f=$10} END {exit !(n==1 && f==expected)}'
pacman-key --add /tmp/project.gpg
pacman-key --lsign-key "$key"
cp /etc/pacman.conf /tmp/original.conf
# Avoid ten-second libcurl stalls when the ISO jobs share mirror bandwidth.
# Limit only the disposable container and bound each transaction below.
sed -i '/^\[options\]$/a DisableDownloadTimeout' /tmp/original.conf
sed -Ei 's/^#?ParallelDownloads\s*=.*/ParallelDownloads = 2/' /tmp/original.conf
base=(furros-{academy,branding,drivers,keyring,mirrorlist,staya,wallpapers})
declare -A previous=()
for version in "$@"; do
    [[ $version != --disposable-container ]] || continue
    case "$version" in
        4.2|4.3|4.3.2|4.3.2.1|4.5|4.6|4.7) ;;
        *) exit 2 ;;
    esac
    cp /tmp/original.conf /etc/pacman.conf
    printf '\n[furros]\nSigLevel = Required\n' >>/etc/pacman.conf
    for host in "${hosts[@]}"; do
        printf 'Server = https://%s/repo/1.0-beta.%s/x86_64\n' "$host" "$version" >>/etc/pacman.conf
    done
    echo "Checking signed Arch packages for $version"
    if [[ $version == 4.7 ]]; then
        base+=(furros-core furros-update furros-control-center furros-report furros-desktop)
    fi
    if [[ $version == 4.5 || $version == 4.7 ]]; then
        tag="v1.0-beta.$version"
        printf 'Server = https://github.com/FurrOS-linux/FurrOS/releases/download/%s\n' "$tag" >>/etc/pacman.conf
    fi
    timeout 12m pacman --noconfirm --noprogressbar -Syyu --needed "${base[@]}"
    pacman -Dk
    pacman -Q "${base[@]}"
    for package in "${base[@]}"; do
        current=$(pacman -Q "$package" | cut -d' ' -f2)
        target=$(pacman -Si "furros/$package" | awk '/^Version +:/ {print $3}')
        [[ -n $current && $current == "$target" ]]
        if [[ -n ${previous[$package]:-} ]]; then
            [[ $(vercmp "$current" "${previous[$package]}") != -1 ]]
        fi
        previous[$package]=$current
    done
    if [[ $version == 4.6 ]]; then
        test -x /usr/local/bin/furros-control-center
        [[ $(pacman -Qoq /usr/local/bin/furros-control-center) == furros-branding ]]
        [[ -s /usr/share/furros/build-version ]]
    fi
    if [[ $version == 4.7 ]]; then
        [[ $(pacman -Qoq /usr/local/bin/furros-control-center) == furros-control-center ]]
        [[ $(pacman -Qoq /usr/local/bin/furros-update) == furros-update ]]
        [[ $(pacman -Qoq /usr/share/furros/build-version) == furros-core ]]
    fi
    if [[ -f /usr/share/furros/build-version ]]; then
        [[ $(cat /usr/share/furros/build-version) == "1.0-beta.$version" ]]
    fi
done
[[ ${#previous[@]} -eq ${#base[@]} ]]
