#!/usr/bin/env bash
# Build the reviewed NVIDIA 580xx package set on Arch Linux for release signing.
set -euo pipefail

if (( $# != 1 )); then
    echo "Usage: $0 PACKAGE_OUTPUT_DIR" >&2
    exit 2
fi
if (( EUID == 0 )); then
    echo 'Build the NVIDIA packages as an unprivileged user.' >&2
    exit 1
fi

output=$(realpath -m -- "$1")
if [[ -e $output || -L $1 ]]; then
    echo "Output path already exists: $output" >&2
    exit 1
fi
mkdir -p -- "$(dirname -- "$output")"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -- "$work/packages"
source_cache=${SRCDEST:-"$work/sources"}
mkdir -p -- "$source_cache"
source_cache=$(realpath -- "$source_cache")

build_packages() {
    local package=$1 revision=$2
    local checkout="$work/$package"
    git init --quiet "$checkout"
    git -C "$checkout" fetch --quiet --depth=1 "https://aur.archlinux.org/$package.git" "$revision"
    git -C "$checkout" checkout --quiet --detach FETCH_HEAD
    if [[ $(git -C "$checkout" rev-parse HEAD) != "$revision" ]]; then
        echo "Unexpected recipe revision for $package" >&2
        exit 1
    fi
    (
        cd -- "$checkout"
        export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git show -s --format=%ct HEAD)}
        PKGDEST="$work/packages" SRCDEST="$source_cache" PKGEXT=.pkg.tar.zst \
            makepkg --noconfirm --cleanbuild --clean --nosign
    )
}

# Both recipes package the same NVIDIA release and verify the vendor download's digest.
# Update these pins together after testing DKMS against the ISO's kernel(s).
build_packages nvidia-580xx-utils a008e21bc4a0eb9f96d1bba6951d97e13e1f9ff4
build_packages lib32-nvidia-580xx-utils ba5d41b7a2b123ba2ad516b8c82f75028c640d8c

packages=()
for package in nvidia-580xx-utils nvidia-580xx-dkms lib32-nvidia-580xx-utils; do
    matches=("$work/packages/$package"-[0-9]*.pkg.tar.zst)
    if [[ ${#matches[@]} -ne 1 || ! -f ${matches[0]} ]]; then
        echo "Expected exactly one build output for $package" >&2
        exit 1
    fi
    packages+=("${matches[0]}")
done
mkdir -- "$output"
install -m 0644 -- "${packages[@]}" "$output/"
