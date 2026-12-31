#!/usr/bin/env bash
# Prepare or stage release artifacts without a private key.
set -euo pipefail
export LC_ALL=C.UTF-8
tool_dir=$(dirname "$(realpath "$0")")
mode=${1:?Use export, index, stage, or verify-signatures}
source=${2:?Set a public certificate file or repository directory}
key=${3:?Set the independently known package-signing fingerprint}
revoked=${4:?Set the list of revoked signing fingerprints}
key=${key^^}
if [[ $mode == stage ]]; then
    destination=$(realpath -m -- "${5:?Set a new destination directory}")
fi

fail() { printf '%s\n' "$*" >&2; exit 1; }
[[ $key =~ ^[0-9A-F]{40}$ && -s $revoked ]] || fail 'Missing or invalid fingerprint or revocation list.'
if grep -Fxiq -- "$key" "$revoked"; then
    fail 'The selected repository signing key is retired.'
fi

scratch=$(mktemp -d)
index_lock=
publishing_indexes=0
cleanup() {
    if [[ -n $index_lock ]]; then
        if (( publishing_indexes )); then
            rm -f -- furros.db furros.files
        fi
        rmdir -- "$index_lock"
    fi
    rm -rf -- "$scratch"
}
trap cleanup EXIT
gpg=(gpg --no-options --homedir "$scratch" --batch --no-auto-key-retrieve)

import_public() {
    local certificate=$1 packets records fingerprints
    [[ -s $certificate && ! -L $certificate ]] || fail 'Public certificate is missing or is a symlink.'
    packets=$("${gpg[@]}" --list-packets -- "$certificate")
    if grep -Eq '^:secret (sub )?key packet:' <<< "$packets"; then
        fail 'Input contains private key material.'
    fi
    records=$("${gpg[@]}" --with-colons --show-keys -- "$certificate")
    fingerprints=$(awk -F: '$1=="pub" {primary=1} $1=="fpr" && primary {print $10; primary=0}' <<< "$records")
    [[ $fingerprints == "$key" ]] || fail 'Public certificate does not match the pinned fingerprint.'
    if awk -F: '$1=="pub" && ($2 ~ /^[redi]/ || $12 ~ /D/) {unusable=1} END {exit !unusable}' <<< "$records"; then
        fail 'Repository certificate is revoked, expired or unusable.'
    fi
    "${gpg[@]}" --import -- "$certificate"
}

packages() {
    local package
    shopt -s nullglob
    archives=(*.pkg.tar.zst)
    (( ${#archives[@]} > 0 )) || fail 'No repository package archives found.'
    for package in "${archives[@]}"; do
        [[ $package =~ ^[A-Za-z0-9][A-Za-z0-9.+_:-]*\.pkg\.tar\.zst$ &&
           -f $package && ! -L $package && -f $package.sig && ! -L $package.sig ]] ||
            fail "Invalid or unsigned package: $package"
    done
}

verify_signature() {
    local artifact=$1 status
    status=$("${gpg[@]}" --assert-signer "$key" --status-fd 1 --verify "$artifact.sig" "$artifact")
    if ! grep -q '^\[GNUPG:\] VALIDSIG ' <<< "$status" ||
        grep -Eq '^\[GNUPG:\] (EXPSIG|EXPKEYSIG|REVKEYSIG) ' <<< "$status"; then
        fail "Expired, revoked or invalid signature: $artifact"
    fi
}

verify_packages() {
    local package
    for package in "${archives[@]}"; do
        verify_signature "$package"
    done
}

if [[ $mode == export ]]; then
    import_public "$source"
    "${gpg[@]}" --export "$key"
    exit
fi

cd -- "$source"
[[ -f furros.fingerprint && ! -L furros.fingerprint && $(cat furros.fingerprint) == "$key" ]] ||
    fail 'Repository fingerprint file does not match the pinned fingerprint.'
import_public furros.gpg
packages

case $mode in
    verify-signatures)
        [[ $# == 4 ]] || fail 'Expected a repository, fingerprint and revocation list.'
        verify_packages
        for index in furros.db furros.files; do
            [[ -f $index && ! -L $index && -f $index.sig && ! -L $index.sig ]] ||
                fail "Invalid or unsigned index: $index"
            verify_signature "$index"
        done
        ;;
    index)
        mkdir -- .indexing || fail 'Another index build already holds the repository lock.'
        index_lock=$PWD/.indexing
        verify_packages
        for index in furros.db furros.files; do
            [[ ! -e $index && ! -L $index && ! -e $index.sig && ! -L $index.sig ]] ||
                fail "Found $index or its signature. Start from the package-only directory."
        done
        repo-add -q --include-sigs "$scratch/furros.db.tar.zst" "${archives[@]}"
        # Windows should receive real archives rather than repo-add's symlinks.
        publishing_indexes=1
        install -m 0644 "$scratch/furros.db.tar.zst" furros.db
        install -m 0644 "$scratch/furros.files.tar.zst" furros.files
        publishing_indexes=0
        ;;
    stage)
        mkdir -- "$destination"
        for index in furros.db furros.files; do
            [[ -f $index && ! -L $index && -f $index.sig && ! -L $index.sig ]] ||
                fail "Invalid or unsigned index: $index"
            install -m 0644 -- "$index" "$index.sig" "$destination/"
        done
        for package in "${archives[@]}"; do
            install -m 0644 -- "$package" "$package.sig" "$destination/"
        done
        cd -- "$destination"
        verify_packages
        for index in furros.db furros.files; do
            verify_signature "$index"
        done
        if (( $# == 5 )); then
            python3 "$tool_dir/verify_repository_index.py" "${archives[@]}"
        else
            [[ $# == 7 && $6 == --index-tool && $7 == /*/verify_repository_index && -x $7 ]] ||
                fail 'Set --index-tool to the absolute path of the compiled repository checker.'
            "$7" "${archives[@]}"
        fi
        printf '%s\n' "$key" > furros.fingerprint
        "${gpg[@]}" --export "$key" > furros.gpg
        ;;
    *)
        fail "Unknown repository command: $mode"
        ;;
esac
