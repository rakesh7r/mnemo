#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cargo build --locked --manifest-path "$root/core/Cargo.toml"
swift build --package-path "$root/apps/macos"
