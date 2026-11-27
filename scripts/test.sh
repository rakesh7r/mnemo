#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo test --locked --manifest-path "$root/core/Cargo.toml"
"$root/scripts/swift-bindings.sh"
profile="${MNEMO_BUILD_PROFILE:-debug}"
output="$root/apps/macos/.build/mnemo-$profile"
swiftc -target arm64-apple-macosx14.0 -module-cache-path "$output/clang-cache" \
  -Xcc "-fmodule-map-file=$output/mnemo_coreFFI.modulemap" \
  -parse-as-library "$output/mnemo_core.swift" "$root/apps/macos/Tests/CoreSmoke.swift" \
  "$root/core/target/$profile/libmnemo_core.a" -o "$output/core-smoke"
"$output/core-smoke"
swiftc -target arm64-apple-macosx14.0 -module-cache-path "$output/clang-cache" \
  -parse-as-library "$root/apps/macos/Sources/Mnemo/AXDiscovery.swift" \
  "$root/apps/macos/Sources/Mnemo/AXTree.swift" \
  "$root/apps/macos/Sources/Mnemo/ChatGPTAXAdapter.swift" \
  "$root/apps/macos/Sources/Mnemo/ClaudeAXAdapter.swift" \
  "$root/apps/macos/Sources/Mnemo/GeminiAXAdapter.swift" \
  "$root/apps/macos/Sources/Mnemo/NativeCaptureScheduler.swift" "$root/apps/macos/Tests/AXSmoke.swift" -o "$output/ax-smoke"
"$output/ax-smoke"
npm --prefix "$root/browser-extension" test
