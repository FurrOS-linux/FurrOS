#!/usr/bin/env bash
# End-to-end parity with the previous tools using disposable packages only.
set -euo pipefail
export PYTHONDONTWRITEBYTECODE=1
root=$(realpath -- "$(dirname -- "$0")/../../..")
cd "$root"
manifest=tools/rust-tools/Cargo.toml
tool_dir=$(realpath -- "${CARGO_TARGET_DIR:-tools/rust-tools/target}")/debug
for bin in arch_release compose_repository verify_repository_index; do
    [[ -x "$tool_dir/$bin" ]] || { echo "Build the three repository tools first." >&2; exit 2; }
done
unset GPG_AGENT_INFO
test_root=$(mktemp -d)
export GNUPGHOME=$test_root/signing FURROS_TEST_REPOS=$test_root
mkdir -m 700 "$GNUPGHOME"
cleanup() {
    gpgconf --kill gpg-agent || true
    rm -rf -- "$test_root"
}
trap cleanup EXIT
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
    'QA packages <tests@example.invalid>' ed25519 sign 1d
pin=$(gpg --batch --with-colons --list-keys | awk -F: '$1=="fpr" {print $10; exit}')
[[ $pin =~ ^[0-9A-F]{40}$ ]]
gpg --batch --export "$pin" >"$test_root/qa.gpg"
revoked=$root/profile/airootfs/usr/share/furros/revoked-signers
repo=$root/tools/repository.sh
sign() {
    gpg --batch --local-user "$pin" --detach-sign "$1"
}
index() {
    bash "$repo" index "$1" "$pin" "$revoked"
    sign "$1/furros.db"
    sign "$1/furros.files"
}
mkdir "$test_root"/{lite,offline,delta,old,extra}
for dest in lite offline; do
    cp "$test_root/qa.gpg" "$test_root/$dest/furros.gpg"
    printf '%s\n' "$pin" >"$test_root/$dest/furros.fingerprint"
done
test "$(cat VERSION)" = '1.0-beta.4.7-rc2' || test "$(cat VERSION)" = '1.0-beta.4.7'
recipe=$(sha256sum kernel/linux-cachyos/PKGBUILD | cut -d' ' -f1)
pkg() {
    local dir=$1 name=$2 revision=$3 base=$2
    local output=$dir/$name-$revision-x86_64.pkg.tar.zst
    local payload
    payload=$(mktemp -d "$test_root/payload-XXXXXXXX")
    if [[ $name == linux-cachyos-headers ]]; then base=linux-cachyos; fi
    mkdir -p "$payload/usr/share/furros"
    printf '%s\n' "$name $revision" >"$payload/usr/share/furros/$name.txt"
    if [[ $name == furros-branding && $dir == "$test_root/arch46" ]]; then
        printf '1.0-beta.4.6\n' >"$payload/usr/share/furros/build-version"
    fi
    if [[ $name == furros-core ]]; then cp VERSION "$payload/usr/share/furros/build-version"; fi
    cat >"$payload/.PKGINFO" <<PKG
pkgname = $name
pkgbase = $base
pkgver = $revision
pkgdesc = Offline QA fixture
builddate = 1700000000
packager = QA
size = 128
arch = x86_64
license = MIT
PKG
    if [[ $name == linux-cachyos-headers ]]; then echo 'depend = linux-cachyos' >>"$payload/.PKGINFO"; fi
    echo "pkgbuild_sha256sum = $recipe" >"$payload/.BUILDINFO"
    bsdtar --zstd -cf "$output" -C "$payload" .PKGINFO .BUILDINFO usr
    sign "$output"
}
# The Python tools act only as a historical reference in this test.
python3 -B - >"$test_root/rows" <<'PY'
import json,sys
from pathlib import Path
sys.path.insert(0,"tools")
import arch_release as m
for n in sorted(m.SHARED | m.DRIVERS):
    if n in m.cachy.PACKAGES:
        v=m.cachy.version()
    elif n.startswith('furros-'):
        data=json.loads(Path("packages/staged",n+".json").read_bytes())
        v=f"{data['pkgver']}-{data['pkgrel']}"
    elif n in m.DRIVERS:
        v='580.196.11-1'
    else:
        v='1-1'
    print(n,v,"offline" if n in m.DRIVERS else "both")
PY
while read -r name ver edition; do
    pkg "$test_root/offline" "$name" "$ver"
    if [[ $edition == both ]]; then
        cp "$test_root/offline/$name-$ver-x86_64.pkg.tar.zst"{,.sig} "$test_root/lite/"
    fi
done <"$test_root/rows"
for edition in lite offline; do
    dir=$test_root/$edition
    index "$dir"
    "$tool_dir/arch_release" --check-names "$edition" "$dir"
    bash "$repo" stage "$dir" "$pin" "$revoked" "$test_root/checked-$edition" \
        --index-tool "$tool_dir/verify_repository_index"
    diff -qr "$dir" "$test_root/checked-$edition"
done
echo "Both signed repositories staged and checked"
cargo test --locked --offline --manifest-path "$manifest" --lib arch::tests::signed_editions -- --ignored --exact
python3 -B - "$test_root" "$pin" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0,"tools")
import arch_release as m
root=Path(sys.argv[1])
from functools import partial
m.feeds.channel.SIGNER=sys.argv[2]
m.feeds.channel.validate_signer=partial(m.feeds.channel.validate_signer,signer=sys.argv[2])
m.stage(root/"lite",root/"offline",root/"reference")
PY
diff -qr "$test_root/reference" "$test_root/native"
"$tool_dir/arch_release" --validate "$test_root/native/arch-inputs-$(cat VERSION).json"
echo "Archives and manifest match the reference byte for byte"
if [[ $(cat VERSION) == 1.0-beta.4.7-rc2 ]]; then
    cargo test --locked --offline --manifest-path "$manifest" --lib mirror_check::packages::tests::signed_candidate_paths -- --ignored --exact --nocapture
    cargo test --locked --offline --manifest-path "$manifest" --lib payload::mirrors::tests::both_editions_use_the_offline_index -- --ignored --exact --nocapture
    for edition in lite offline; do
        snapshot="$test_root/native/arch-$edition-4.7-rc2.tar"
        checksum=$(sha256sum "$snapshot")
        other=offline
        if [[ $edition == offline ]]; then other=lite; fi
        unpack=( "$tool_dir/arch_release" --unpack-draft )
        if "${unpack[@]}" "$other" "$snapshot" "${checksum%% *}" "$test_root/bad-edition"; then exit 12; fi
        if "${unpack[@]}" "$edition" "$snapshot" "$(printf '%064d' 0)" "$test_root/bad-sha"; then exit 13; fi
        [[ ! -e $test_root/bad-edition && ! -e $test_root/bad-sha ]]
        "${unpack[@]}" "$edition" "$snapshot" "${checksum%% *}" "$test_root/extracted-$edition"
        diff -qr --exclude=furros.files.tar.zst --exclude=furros.db.tar.zst "$test_root/$edition" "$test_root/extracted-$edition"
    done
    echo "Both draft archives checked by edition and hash"
    python3 -B tools/rust-tools/tests/draft-fixture.py "$test_root" "$pin"
    cargo test --locked --offline --manifest-path "$manifest" --lib media::draft::tests::signed_draft -- --ignored --exact
    diff -qr "$test_root/original" "$test_root/rs-pair"
    echo "Paired ISO parts, downloader metadata, links and draft attestations match"
fi
pkg "$test_root/delta" mpvpaper 1-2
pkg "$test_root/old" mpvpaper 1-0
pkg "$test_root/extra" additional 1-1
mkdir "$test_root/unchanged" "$test_root/incomplete"
cp "$test_root/lite/mpvpaper-1-1-x86_64.pkg.tar.zst"{,.sig} "$test_root/unchanged/"
cp "$test_root/delta/mpvpaper-1-2-x86_64.pkg.tar.zst" "$test_root/incomplete/"
native=( "$tool_dir/compose_repository" "$test_root/lite" )
for bad in old extra unchanged incomplete; do
    log=$test_root/$bad.log
    if "${native[@]}" "$test_root/$bad" "$test_root/out-$bad" --fingerprint "$pin" >"$log" 2>&1; then exit 6; fi
    case $bad in
        old) why="would downgrade" ;;
        extra) why="must replace existing packages" ;;
        unchanged) why="No version changes" ;;
        incomplete) why="Cannot stage detached signature for" ;;
    esac
    grep -F "$why" "$log" || { tail -n 10 "$log"; exit 7; }
    test ! -e "$test_root/out-$bad"
    echo "Rejected $bad with no destination left behind"
done
"${native[@]}" "$test_root/delta" "$test_root/combined" --fingerprint "$pin"
python3 -B tools/compose_repository.py "$test_root/lite" "$test_root/delta" "$test_root/python" --fingerprint "$pin"
# repo-add may stamp different times on the indexes. Compare package bytes
# directly, then compare the verified index records instead of tar mtimes.
diff -qr --exclude=furros.db --exclude=furros.files "$test_root/combined" "$test_root/python"
python3 -B - "$test_root" <<'PY'
import sys
from pathlib import Path
sys.path.insert(0,"tools")
from verify_repository_index import describe_index
d=Path(sys.argv[1])
for name in ("furros.db","furros.files"):
    assert describe_index(d/"combined"/name) == describe_index(d/"python"/name)
PY
test ! -e "$test_root/combined/furros.db.sig"
test ! -e "$test_root/combined/furros.files.sig"
test ! -e "$test_root/combined/mpvpaper-1-1-x86_64.pkg.tar.zst"
test -s "$test_root/combined/mpvpaper-1-2-x86_64.pkg.tar.zst"
sign "$test_root/combined/furros.db"
sign "$test_root/combined/furros.files"
bash "$repo" stage "$test_root/combined" "$pin" "$revoked" "$test_root/restaged" \
    --index-tool "$tool_dir/verify_repository_index"
echo "Composed indexes and packages match the reference. Re-signing and revalidation succeeded."

# Exercise both the frozen migration and a release matching this checkout.
base=(furros-branding furros-academy furros-wallpapers furros-keyring furros-staya furros-drivers furrboot)
arch46=$test_root/arch46
mkdir "$arch46"
cp "$test_root/qa.gpg" "$arch46/furros.gpg"
printf '%s\n' "$pin" >"$arch46/furros.fingerprint"
for n in "${base[@]}" furros-mirrorlist nvidia-580xx-utils lib32-nvidia-580xx-utils nvidia-580xx-dkms \
    mpvpaper xwinwrap-git plasma6-wallpapers-smart-video-wallpaper-reborn; do
    pkg "$arch46" "$n" 1-1
done
index "$arch46"

make_apt() (
    local dir=$1 version=$2 stamp=$3 variant=${4:-}
    local name data file
    mkdir "$dir"
    cp "$test_root/qa.gpg" "$dir/furros-archive-keyring.gpg"
    for name in "${base[@]}"; do
        data=$(mktemp -d "$test_root/deb-XXXXXXXX")
        mkdir -p "$data/DEBIAN" "$data/usr/share/furros"
        cat >"$data/DEBIAN/control" <<DEB
Package: $name
Version: 1.0.202612300001
Architecture: amd64
Maintainer: QA <tests@example.invalid>
Description: Offline QA fixture
DEB
        if [[ $name == furros-branding ]]; then
            printf '%s\n' "$stamp" >"$data/usr/share/furros/build-version"
        fi
        dpkg-deb --build --root-owner-group -Zxz "$data" "$dir/" >/dev/null
    done
    cd "$dir"
    dpkg-scanpackages . /dev/null >Packages
    if [[ $variant == broken-index ]]; then
        printf 'stale\n' | gzip -n9c >Packages.gz
    else
        gzip -n9c Packages >Packages.gz
    fi
    {
        printf 'Codename: resolute\nOrigin: FurrOS\nVersion: %s\nSHA256:\n' "$version"
        for file in Packages Packages.gz; do
            printf ' %s %s %s\n' "$(sha256sum "$file" | cut -d' ' -f1)" "$(stat -c %s "$file")" "$file"
        done
    } >Release
    gpg --batch --local-user "$pin" --armor --detach-sign --output Release.gpg Release
    gpg --batch --local-user "$pin" --clearsign --output InRelease Release
)

checkout_version=$(cat VERSION)
make_apt "$test_root/apt46" 1.0-beta.4.6 1.0-beta.4.6
make_apt "$test_root/apt47" "$checkout_version" "$checkout_version"
make_apt "$test_root/apt47-stale" "$checkout_version" 1.0-beta.4.6
make_apt "$test_root/apt47-index" "$checkout_version" "$checkout_version" broken-index
cp -R "$test_root/apt47" "$test_root/apt47-swap"
cp "$test_root/apt46/InRelease" "$test_root/apt47-swap/"
python3 -B - "$test_root" "$pin" <<'PY'
from functools import partial
from pathlib import Path
import sys
sys.path.insert(0,"tools")
import update_feeds as m
root=Path(sys.argv[1])
m.channel.SIGNER=sys.argv[2]
m.channel.validate_signer=partial(m.channel.validate_signer,signer=sys.argv[2])
m.stage(root/"arch46",root/"apt46",root/"feeds-reference")
PY
cargo test --locked --offline --manifest-path "$manifest" --lib feeds::tests::signed_feeds -- --ignored --exact
cargo test --locked --offline --manifest-path "$manifest" --lib ubuntu_sources::tests::signed_subscription -- --ignored --exact
diff -qr "$test_root/feeds-reference" "$test_root/feeds"
echo "Migration repositories match. The current APT release and three inconsistent variants were checked."
