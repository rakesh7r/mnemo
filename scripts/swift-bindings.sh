#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${MNEMO_BUILD_PROFILE:-debug}"
case "$profile" in
  debug) set -- ;;
  release) set -- --release ;;
  *) printf '%s\n' 'Invalid MNEMO_BUILD_PROFILE' >&2; exit 2 ;;
esac
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="$root/core/target"
cargo build --locked --manifest-path "$root/core/Cargo.toml" --features swift-bindings "$@"
output="$root/apps/macos/.build/mnemo-$profile"
mkdir -p "$output"
for generated in mnemo_core.swift mnemo_coreFFI.h mnemo_coreFFI.modulemap; do
  if [[ ! -s "$output/$generated" || "$CARGO_TARGET_DIR/$profile/libmnemo_core.a" -nt "$output/$generated" ||
        "$CARGO_TARGET_DIR/$profile/generate-swift" -nt "$output/$generated" ]]; then
    "$CARGO_TARGET_DIR/$profile/generate-swift" "$CARGO_TARGET_DIR/$profile/libmnemo_core.a" "$output"
    break
  fi
done
