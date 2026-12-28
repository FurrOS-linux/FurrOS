#!/usr/bin/env bash
# Cargo passes rustc as the first argument. glutin embeds the absolute paths
# of its generated bindings in panic locations, including a random workdir.
set -euo pipefail
maps=("--remap-path-prefix=${FURROS_RUST_TARGET:?}=${FURROS_RUST_SOURCE_PREFIX:?}")
# Rust keeps dependency paths in panic locations. Use the same registry
# prefix as the signed packages, including when Cargo runs as root in CI.
cargo_home=${CARGO_HOME:-${HOME:?}/.cargo}
registry=${cargo_home%/}/registry
if [[ $registry != /home/builder/.cargo/registry ]]; then
    maps+=("--remap-path-prefix=$registry=/home/builder/.cargo/registry")
fi
if [[ -n ${FURROS_RUST_WRAPPER:-} ]]; then
    exec "$FURROS_RUST_WRAPPER" "$@" "${maps[@]}"
fi
exec "$@" "${maps[@]}"
