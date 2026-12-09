#!/usr/bin/env bash
# Build the migration archive on the release signing workstation.
set -euo pipefail
src=$(realpath -- "$(dirname "$0")")
out=$(realpath -e -- "${1:?Pass the existing release artifacts directory}")
mode=${2:-}
if (( $# > 2 )) || [[ -n $mode && $mode != --prepare ]]; then
    echo "Usage: $0 OUT_DIR [--prepare]" >&2
    exit 1
fi
: "${FURROS_REPO_SIGNER:?}"
: "${FURROS_REPO_URL:?}" "${SOURCE_DATE_EPOCH:?}"
repo=${FURROS_REPO_SIGNER^^}
revoked="$src/../../profile/airootfs/usr/share/furros/revoked-signers"
[[ $repo =~ ^[A-F0-9]{40}$ && -s $revoked ]]

stage=$(mktemp -d -- "$out/.migration.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir -- "$stage/bundle"
install -m 0755 "$src/furros-migrate-4.2.sh" "$stage/bundle/"
install -m 0644 "$src/migrate.py" "$stage/bundle/"
if [[ $mode == --prepare ]]; then
    : "${FURROS_REPO_PUBLIC_KEY:?}"
    bash "$src/../repository.sh" export "$FURROS_REPO_PUBLIC_KEY" "$repo" "$revoked" > "$stage/bundle/furros-repo-signing.gpg"
else
    : "${FURROS_ISO_SIGNER:?}" "${FURROS_ISO_SIGNING_HOME:?}" "${FURROS_REPO_SIGNING_HOME:?}"
    iso=${FURROS_ISO_SIGNER^^}
    [[ $iso =~ ^[A-F0-9]{40}$ && $iso != "$repo" ]]
    if grep -Fxiq -- "$iso" "$revoked" || grep -Fxiq -- "$repo" "$revoked"; then
        echo 'A selected signing key is revoked.' >&2
        exit 1
    fi
    gpg --homedir "$FURROS_REPO_SIGNING_HOME" --batch --export "$repo" > "$stage/bundle/furros-repo-signing.gpg"
    gpg --homedir "$FURROS_ISO_SIGNING_HOME" --batch --export "$iso" > "$stage/furros-iso-signing.gpg"
    test -s "$stage/furros-iso-signing.gpg"
fi
test -s "$stage/bundle/furros-repo-signing.gpg"
python3 - "$stage/bundle/repository.json" "$FURROS_REPO_URL" "$repo" <<'PY'
import json
from pathlib import Path
import re
import sys

path, url, fingerprint = sys.argv[1:]
if not re.fullmatch(r"https://[A-Za-z0-9.:-]+(?:/[A-Za-z0-9._/-]+)?", url):
    raise SystemExit("Expected a plain HTTPS repository URL")
Path(path).write_text(json.dumps({"url": url.rstrip("/"), "fingerprint": fingerprint}, indent=2) + "\n")
PY
name=furros-4.2-migration.tar.gz
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    -C "$stage/bundle" -cf - furros-migrate-4.2.sh migrate.py repository.json furros-repo-signing.gpg |
    gzip -n > "$stage/$name"
artifacts=("$stage/$name")
if [[ $mode != --prepare ]]; then
    gpg --homedir "$FURROS_ISO_SIGNING_HOME" --detach-sign --local-user "$iso" "$stage/$name"
    gpgv --keyring "$stage/furros-iso-signing.gpg" "$stage/$name.sig" "$stage/$name"
    artifacts+=("$stage/$name.sig" "$stage/furros-iso-signing.gpg" "$stage/bundle/furros-repo-signing.gpg")
fi
for artifact in "${artifacts[@]}"; do
    if [[ -e "$out/${artifact##*/}" || -L "$out/${artifact##*/}" ]]; then
        echo "Output already exists: ${artifact##*/}" >&2
        exit 1
    fi
done
install -m 0644 -t "$out" "${artifacts[@]}"
