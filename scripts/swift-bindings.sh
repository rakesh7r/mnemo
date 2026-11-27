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
"$CARGO_TARGET_DIR/$profile/generate-swift" "$CARGO_TARGET_DIR/$profile/libmnemo_core.a" "$output"
