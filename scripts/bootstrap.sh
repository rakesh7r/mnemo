#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
xcrun --sdk macosx --show-sdk-path
swift --version
rustc --version
cargo --version
node --version
cargo fetch --locked --manifest-path "$root/core/Cargo.toml"
npm --prefix "$root/browser-extension" ci --ignore-scripts --no-audit --no-fund
