#!/usr/bin/env bash
# File-level upgrade rehearsal. Use makepkg output from build_repo.sh --package.
# The separate disposable-VM test covers scriptlets, hooks and external packages.
set -euo pipefail
if (( EUID == 0 || $# != 4 )); then
    echo "Usage (unprivileged): $0 OLD_REPO PUBLIC_KEYRING CANDIDATE_DIR STAGED_PACKAGES_BIN" >&2
    exit 2
fi
before=$(realpath -e -- "$1")
key=$(realpath -e -- "$2")
candidate=$(realpath -e -- "$3")
tool=$(realpath -e -- "$4")
[[ -d $before && -s $key && -d $candidate && -f $tool && -x $tool ]]
# No network, user home, devices or writable host files. The old repository
# is authenticated independently before any local archive is installed.
bwrap --new-session --unshare-all --die-with-parent --uid 0 --gid 0 \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/bin sbin \
    --symlink usr/lib lib --symlink usr/lib lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --tmpfs /etc --tmpfs /var --tmpfs /run \
    --ro-bind "$candidate" /candidate --ro-bind "$before" /prev \
    --ro-bind "$key" /furros.gpg --ro-bind "$tool" /plan-tool \
    --chdir /tmp --clearenv --setenv PATH /usr/bin --setenv HOME /tmp bash <<'LAB'
set -euo pipefail
export LC_ALL=C
umask 022
cd /tmp
mkdir old new
for f in /prev/furr*.pkg.tar.zst; do
    gpgv --status-fd 1 --keyring /furros.gpg "$f.sig" "$f" 2>/dev/null |
        awk '$2=="VALIDSIG"&&$NF=="5F0751FABFB70AB57362FFB4B72F620D0762C85A"{n++} END{exit n!=1}'
    cp "$f" old/
    cmp -s "$f" "old/${f##*/}"
done
old=(old/*.pkg.tar.zst)
[[ ${#old[@]} == 13 ]]
echo "VERIFIED signed baseline ${#old[@]}"
# Published versions must keep their original bytes. Compare the rebuilt
# payload, permissions, scripts and dependency metadata before reusing them.
equivalent() {
    local package=$1 work
    work=$(mktemp -d)
    bsdtar -xpf "$package" -C "$work"
    (
        cd "$work"
        sed '/^builddate = /d' .PKGINFO
        rm -f .PKGINFO .BUILDINFO .MTREE
        find . -type f -print0 | sort -z | xargs -0r sha256sum
        find . -not -type d -printf '%y %m %U:%G %p %l\n' | sort
    )
}
for f in /candidate/furr*/*.pkg.tar.zst; do
    name=${f##*/}
    if [[ -f old/$name ]]; then
        equivalent "old/$name" >prior.payload
        equivalent "$f" >next.payload
        cmp prior.payload next.payload
        ln "old/$name" "new/$name"
    else
        cp "$f" new/
    fi
done
new=(new/*.pkg.tar.zst)
[[ ${#new[@]} == 13 ]]
mkdir -p /var/lib/pacman/{sync,local}
printf '[options]\nArchitecture = x86_64\n' >/etc/pacman.conf
/plan-tool --verify-revisions /tmp/old /tmp/new
echo "VERIFIED versions unchanged archives retained"
for path in "${new[@]}" "${old[@]}"; do bsdtar -xOf "$path" .PKGINFO; done |sed -n 's/^depend = //p' |grep -v '^furr' |sort -u >external
while read -r pkg; do [[ $pkg =~ ^[a-z0-9][a-z0-9._-]+$ ]]; done < external
echo "ASSUMED_EXTERNAL $(wc -l <external)"
mkdir -p /tmp/empty-hooks /etc/pacman.d/gnupg /var/log
for h in 62-furros-deepin-lock 95-furrboot 96-furrboot-limine 98-furros-lapa; do ln -s /dev/null "/tmp/empty-hooks/$h.hook"; done
cat >/tmp/config <<'EOF'
[options]
Architecture = x86_64
SigLevel = Required DatabaseOptional
LocalFileSigLevel = Optional
LogFile = /tmp/events.log
HookDir = /tmp/empty-hooks
EOF

target(){
    root=/tmp/$1
    mkdir -p "$root"/{var/lib/pacman/{sync,local},var/log,tmp,usr/share/libalpm/hooks,usr/bin,etc/pacman.d/hooks,etc,dev}
    p=(pacman --root "$root" --config /tmp/config --dbpath "$root/var/lib/pacman" --cachedir /tmp --noconfirm)
}
options=(--noscriptlet)
while read -r pkg; do options+=(--assume-installed "$pkg"); done < external
install_packages(){
    local label=$1
    shift
    if ! "${p[@]}" -U "${options[@]}" "$@" >"$label.log" 2>&1; then head -22 "$label.log";tail -5 "$label.log";return 1;fi
    if grep -Eq '^error:|failed to run transaction hooks' "$label.log"; then cat "$label.log";return 1;fi
    "${p[@]}" -Q >"/tmp/$label.list"
    [[ $(wc -l <"/tmp/$label.list") == 13 ]]
    "${p[@]}" -Qk >"$label.count"
    if grep -Ev ' 0 missing files' "$label.count"; then exit 3;fi
    echo "$label $(sha256sum "/tmp/$label.list" | cut -c1-16) packages=13 missing=0"
}
payload(){
    (cd "$root";find etc usr -type f -print0|sort -z|xargs -0 sha256sum;find etc usr -type l -printf 'link %p -> %l\n'|sort;find etc usr -type f -printf 'mode %m %U:%G %p\n'|sort)
}
target trial
install_packages seed "${old[@]}"
payload >seed.tree
if "${p[@]}" -U "${options[@]}" new/furros-control-center-* >deps.log 2>&1; then exit 2;fi
grep -E 'could not satisfy dependencies|cannot resolve|unable to satisfy dependency' deps.log | head -3
"${p[@]}" -Q|cmp seed.list -
echo REJECTED_PARTIAL_CC
printf 'test marker\n' >"$root/etc/local-setting"
upgrade=()
for f in "${new[@]}"; do if [[ ! -e old/${f##*/} ]]; then upgrade+=("$f"); fi; done
[[ ${#upgrade[@]} == 10 ]]
install_packages upgrade "${upgrade[@]}"
grep -Fxq 'test marker' "$root/etc/local-setting"
rm "$root/etc/local-setting"
test -z "$(find "$root" -name '*.pacnew')"
grep -q '4.7-rc2' "$root/etc/pacman.d/furros-mirrorlist"
payload >upgrade.tree
target fresh
install_packages clean "${new[@]}"
cmp upgrade.list clean.list
payload >clean.tree
if ! diff -u clean.tree upgrade.tree >tree.diff; then head -30 tree.diff;exit 4;fi
echo PAYLOAD_MATCH $(sha256sum clean.tree|cut -c1-32)
target trial
install_packages return "${old[@]}"
cmp seed.list return.list
grep -q '/1.0-beta.4.7/' "$root/etc/pacman.d/furros-mirrorlist"
payload >return.tree
diff -u seed.tree return.tree
echo ROLLED_BACK
LAB
