#!/usr/bin/env bash
# Simulate a package replacement. Only the private mount namespace can be written.
set -euo pipefail

src=$(realpath "$(dirname "$0")/../../../..")
exec bwrap --die-with-parent --new-session --unshare-all --uid 0 --gid 0 \
    --ro-bind /usr /usr --symlink usr/bin bin --symlink usr/lib lib --symlink usr/lib lib64 \
    --dev /dev --proc /proc --tmpfs /tmp --tmpfs /var --tmpfs /run --tmpfs /etc \
    --tmpfs /usr/lib/furros --ro-bind "$src/src/update-center" /source \
    --ro-bind "$1" /journal --ro-bind "$2" /mirrors --chdir /tmp \
    --clearenv --setenv PATH /usr/bin --setenv LC_ALL C.UTF-8 --setenv HOME /tmp \
    /usr/bin/bash -euo pipefail <<'SANDBOX'
dir=/usr/lib/furros/update-center
mkdir -p "$dir" /var/lib
old="$dir/update_journal.py"
new="$dir/update_journal"
install -m755 /source/update_journal.py "$old"
previous() { python3 -I "$old" "$@"; }

previous init
previous begin v1 arch
previous stage v1 pacman
install -m755 /journal "$new"
install -m755 /source/legacy_journal.py "$old"
previous stage v1 snapshot 42
previous finish v1 0
previous status | grep -q '"result": "success"'
cmp <(previous status) <("$new" status)
if previous stage v1 stale; then exit 1; fi

# A boot check that failed after replacement must still block a new transaction.
previous begin v2 ubuntu
previous stage v2 boot-mounts
previous finish v2 1
"$new" status | grep -q '"result": "recovery-required"'
if "$new" begin v3 arch; then exit 1; fi
"$new" acknowledge
"$new" begin v3 arch
"$new" stage v3 preparation
install -m755 /source/update_journal.py "$old"
previous finish v3 130
previous status | grep -q '"signal": 2'
cmp <(previous history) <("$new" history)

conf=/etc/pacman.conf
printf '%s\n' '[extra]' 'Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch' > "$conf"
chmod 640 "$conf"
/mirrors print < "$conf" > expected
cp "$conf" before
echo '# changed' >> "$conf"
if /mirrors apply < before; then exit 1; fi
grep -q '# changed' "$conf"
cp before "$conf"
/mirrors apply < "$conf"
/mirrors apply < "$conf"
cmp expected "$conf"
test "$(stat -c %a "$conf")" = 640
echo 'Journal handover, rollback and mirror repair passed.'
SANDBOX
