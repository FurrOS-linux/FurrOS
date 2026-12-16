#!/usr/bin/env bash
# Produce a new, unpublished asset directory. Never overwrite an existing set.
set -euo pipefail
version=$(<"$(dirname "$0")/../VERSION")
image="furros-ubuntu-$version-x86_64.iso"
src=$(realpath "${1:?build output directory}")
dest=$(realpath -m "${2:?new assets directory}")
cd "$src"
sha256sum --check --strict "$image.sha256"
# A valid development signature must not be enough to publish an ISO.
fingerprint=${FURROS_RELEASE_FINGERPRINT:?expected release primary key fingerprint}
[[ $fingerprint =~ ^([A-Fa-f0-9]{40}|[A-Fa-f0-9]{64})$ ]] || exit 1
gpg --batch --status-fd=1 --verify "$image.sig" "$image" |
    awk -v expected="${fingerprint^^}" '$1 == "[GNUPG:]" && $2 == "VALIDSIG" && $NF == expected {valid++} END {exit valid != 1}'
mkdir "$dest"
size=$(stat -c %s "$image")
chunk=$((768*1024*1024))
count=$(((size+chunk-1)/chunk))
(( count > 0 && count <= 999 ))
prefix="$dest/$image.ubuntu"
split -b "$chunk" --numeric-suffixes=1 -a 3 "$image" "$prefix.tmp"
files=()
for ((i=1;i<=count;i++)); do
    f="$prefix.part$i-of-$count"
    mv "$prefix.tmp$(printf '%03d' "$i")" "$f"
    files+=("$f")
done
cat "${files[@]}" | cmp - "$image"
cp "$image.sha256" "$prefix.sha256"
cp "$image.sig" "$dest/"
