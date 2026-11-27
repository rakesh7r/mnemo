#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${1:-release}"
case "$profile" in debug|release) ;; *) printf '%s\n' 'Use debug or release.' >&2; exit 2 ;; esac
MNEMO_BUILD_PROFILE="$profile" "$root/scripts/build.sh"

destination="$root/dist/$profile"
app="$destination/Mnemo.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$destination/extension"
install -m 0755 "$root/apps/macos/.build/mnemo-$profile/Mnemo" "$app/Contents/MacOS/Mnemo"
install -m 0755 "$root/core/target/$profile/mnemo-native-host" "$app/Contents/Helpers/mnemo-native-host"
install -m 0644 "$root/apps/macos/Info.plist" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app/Contents/Helpers/mnemo-native-host"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
/usr/bin/ditto "$root/browser-extension/build" "$destination/extension"
/usr/bin/ditto -c -k --keepParent "$app" "$destination/Mnemo.zip"
printf '%s\n' "$app" "$destination/Mnemo.zip" "$destination/extension"
