#!/usr/bin/env bash
# Exercise the real libalpm pre-transaction hook with data-only test packages.
# All package state, hooks, payloads and configuration live in a new namespace.
set -euo pipefail
[[ $EUID -ne 0 && $# == 1 && -x $1 ]]
src=$(realpath "$(dirname "$0")/../..")
bwrap --new-session --unshare-all --die-with-parent --uid 0 --gid 0 \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/bin sbin --symlink usr/lib lib --symlink usr/lib lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --tmpfs /run --tmpfs /etc --tmpfs /var \
    --tmpfs /opt --tmpfs /usr/share/libalpm/hooks --tmpfs /usr/lib/furros \
    --ro-bind "$src/03-furros-xorg.hook" /hook --ro-bind "$1" /guard --chdir /tmp \
    --clearenv --setenv PATH /usr/bin --setenv HOME /tmp --setenv LC_ALL C \
    bash -euo pipefail <<'SANDBOX'
hook=/usr/lib/furros/update-center
mkdir -p "$hook" /etc/pacman.d/hooks /var/log
install -m755 /guard "$hook/xorg_guard"
install -m644 /hook "$hook/03-furros-xorg.hook"
pacman --version | head -n 4
driver=nvidia-580xx-utils
server=xorg-server
old=580.196.11-1
future=580.196.12-2

# Each package installs only a text marker in this case's private folder.
make_pkg() {
    local pkg=$1 version=$2 abi=$3 path=$4 root
    root=$(mktemp -d)
    mkdir -p "$root/opt/$id"
    echo "$version" > "$root/opt/$id/$pkg"
    {
        printf 'pkgname = %s\npkgver = %s\narch = x86_64\nsize = 32\n' "$pkg" "$version"
        if [[ $pkg == "$server" ]]; then
            echo 'provides = x-server'
            if [[ -n $abi ]]; then echo "provides = X-ABI-VIDEODRV_VERSION=$abi"; fi
            echo 'provides = X-ABI-XINPUT_VERSION=26.0'
        fi
    } > "$root/.PKGINFO"
    bsdtar -cf "$path/$pkg-$version-x86_64.pkg.tar" -C "$root" .PKGINFO opt
}

trial() {
    local id=$1 from=$2 to=$3 current=$4 proposed=$5 result=$6 reason=$7
    shift 7
    local work="/tmp/$id" changed log="$id.log" rc=0
    mkdir -p "$work"/{seed,repo,cache,db/sync}
    cat >/etc/pacman.conf <<CONF
[options]
Architecture = x86_64
DBPath = $work/db
CacheDir = $work/cache
LogFile = $work/pacman.log
SigLevel = Optional TrustedOnly
[fixtures]
Server = file://$work/repo
CONF
    if [[ $from != absent ]]; then make_pkg "$server" 20-1 "$from" "$work/seed"; fi
    if [[ $current != absent ]]; then make_pkg "$driver" "$current" '' "$work/seed"; fi
    make_pkg unrelated 1-1 '' "$work/seed"
    make_pkg "$server" 26-1 "$to" "$work/repo"
    make_pkg "$driver" "$proposed" '' "$work/repo"
    make_pkg unrelated 2-1 '' "$work/repo"
    repo-add -q "$work/repo/fixtures.db.tar.gz" "$work/repo"/*.pkg.tar
    cp "$work/repo/fixtures.db.tar.gz" "$work/db/sync/fixtures.db"
    pacman --noconfirm -U "$work/seed"/*.pkg.tar > "$work/seed.log" 2>&1 || { cat "$work/seed.log"; exit 1; }
    pacman -Q > "$work/before"
    sha256sum "/opt/$id/"* > "$work/marks"
    pacman --noconfirm --hookdir="$hook" -S "$@" > "$log" 2>&1 || rc=$?
    [[ $result == allow || $result == warn ]] && changed=yes || changed=no
    if [[ $changed == no ]]; then
        [[ $rc != 0 ]] || { cat "$log"; exit 1; }
        pacman -Q | diff "$work/before" -
        sha256sum --status -c "$work/marks"
    else
        [[ $rc == 0 ]] || { cat "$log"; exit 1; }
        for pkg in "$@"; do
            case "$pkg" in
                "$server") ver=26-1 ;;
                "$driver") ver=$proposed ;;
                *) ver=2-1 ;;
            esac
            [[ $(cat "/opt/$id/$pkg") == "$ver" ]]
            [[ $(pacman -Q "$pkg") == "$pkg $ver" ]]
        done
    fi
    if [[ -n $reason ]]; then
        grep -Fq "$reason" "$log" || { cat "$log"; exit 1; }
    elif grep -Eq 'FurrOS Xorg:|The X11 login screen may fail' "$log"; then
        cat "$log"
        exit 1
    fi
    printf 'PASS %s %s\n' "$id" "$result"
}
trial upgrade-server 25.2 28.0 "$old" "$old" reject 'is incompatible' "$server" unrelated
trial new-legacy 28.0 28.0 absent "$old" reject 'is incompatible' "$driver"
trial first-install absent 28.0 absent "$old" reject 'is incompatible' "$server" "$driver"
trial future-driver 25.2 28.0 "$old" "$future" reject 'has not been verified' "$server" "$driver"
trial unknown-abi 25.2 '' "$old" "$future" reject 'Missing Xorg video driver ABI' "$server" "$driver"
trial current-broken 28.0 28.0 "$old" "$old" warn 'is incompatible' "$server"
trial current-unknown 28.0 28.0 "$future" "$future" warn 'has not been verified' "$server"
trial regression 28.0 28.0 "$future" "$old" reject 'is incompatible' "$driver"
trial restore 28.0 25.2 "$old" "$old" allow '' "$server"
trial driver-only 25.2 28.0 "$old" "$future" allow '' "$driver"
trial no-legacy 25.2 28.0 absent "$old" allow '' "$server"
trial no-server absent 28.0 absent "$old" allow '' "$driver"
trial unrelated 28.0 28.0 "$old" "$old" allow '' unrelated
SANDBOX
