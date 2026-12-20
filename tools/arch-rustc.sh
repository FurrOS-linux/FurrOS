#!/usr/bin/env bash
# Cargo passes rustc as the first argument. glutin embeds the absolute paths
# of its generated bindings in panic locations, including a random workdir.
set -euo pipefail
map="--remap-path-prefix=${FURROS_RUST_TARGET:?}=${FURROS_RUST_SOURCE_PREFIX:?}"
if [[ -n ${FURROS_RUST_WRAPPER:-} ]]; then
    exec "$FURROS_RUST_WRAPPER" "$@" "$map"
fi
exec "$@" "$map"
