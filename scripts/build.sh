#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${MNEMO_BUILD_PROFILE:-debug}"
"$root/scripts/swift-bindings.sh"
output="$root/apps/macos/.build/mnemo-$profile"
swiftc -target arm64-apple-macosx14.0 -module-cache-path "$output/clang-cache" \
  -Xcc "-fmodule-map-file=$output/mnemo_coreFFI.modulemap" \
  -parse-as-library "$output/mnemo_core.swift" "$root"/apps/macos/Sources/Mnemo/*.swift \
  "$root/core/target/$profile/libmnemo_core.a" -o "$output/Mnemo"
npm --prefix "$root/browser-extension" run build
