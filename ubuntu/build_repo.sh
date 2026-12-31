#!/usr/bin/env bash
# Builds the signed local [furros] APT repository (.deb packages) from the staged rootfs (called by build.sh).
#   usage: build_repo.sh <chroot-dir> <out-dir>
# Packages: furros-keyring, furros-branding, furros-wallpapers, furros-staya, furros-academy, furros-drivers, furrboot
set -euo pipefail
AIR=$1
OUT=$2
export GNUPGHOME=${FURROS_GPG_HOME:-/root/furros-gpg}
KEY=${FURROS_SIGN_KEY:?FURROS_SIGN_KEY must be set by build.sh}
BUILD_VERSION=$(<"$AIR/usr/share/furros/build-version")
[[ $BUILD_VERSION =~ ^[0-9A-Za-z.-]+$ ]] || exit 1
B=$(mktemp -d -t furros-debbuild-XXXXXX)
trap 'rm -rf "$B"' EXIT
[[ ! -e $OUT && ! -L $OUT ]] || exit 1
gpg --export "$KEY" > "$B/furros-archive-keyring.gpg"
test -s "$B/furros-archive-keyring.gpg"
bash "$(dirname "$0")/build_debs.sh" "$AIR" "$OUT" "$B/furros-archive-keyring.gpg"

# 4. Generate APT repository metadata and GPG signatures (InRelease + Release.gpg)
cd "$OUT"
apt-ftparchive packages . > Packages
gzip -n9c Packages > Packages.gz
# Writing to ./Release here would index the partially written file itself.
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin="FurrOS" \
    -o APT::FTPArchive::Release::Label="FurrOS" \
    -o APT::FTPArchive::Release::Suite="stable" \
    -o APT::FTPArchive::Release::Version="$BUILD_VERSION" \
    -o APT::FTPArchive::Release::Codename="resolute" \
    -o APT::FTPArchive::Release::Architectures="amd64 all" \
    release . > "$B/Release"
install -m644 "$B/Release" Release

if [[ -n ${FURROS_EXTERNAL_SIGNER:-} ]]; then
    "$FURROS_EXTERNAL_SIGNER" apt "$PWD/Release"
else
    gpg --batch --yes --default-key "$KEY" -abs -o Release.gpg Release
    gpg --batch --yes --default-key "$KEY" --clearsign -o InRelease Release
fi
gpgv --keyring "$B/furros-archive-keyring.gpg" Release.gpg Release
gpgv --keyring "$B/furros-archive-keyring.gpg" --output "$B/plain" InRelease
# Cleartext signers may include the framing newline in the verified text.
cmp -s "$B/plain" Release || { cat Release; printf '\n'; } | cmp - "$B/plain"
cp "$B/furros-archive-keyring.gpg" "$OUT/furros-archive-keyring.gpg"
ls -lh "$OUT"
