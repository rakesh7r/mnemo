#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
case "${1:-core}" in
  core|workspace)
    test_name=benchmark_10k
    if [[ "${1:-core}" == workspace ]]; then test_name=benchmark_workspace; fi
    export MACOSX_DEPLOYMENT_TARGET=14.0
    /usr/sbin/sysctl -n machdep.cpu.brand_string hw.memsize
    /usr/bin/sw_vers -productVersion
    executable="$(
      cargo test --manifest-path "$root/core/Cargo.toml" --locked --release --lib \
        --no-run --message-format=json |
      python3 -c 'import json, sys
for row in sys.stdin:
    entry = json.loads(row)
    if entry.get("executable") and entry.get("profile", {}).get("test"):
        print(entry["executable"])'
    )"
    /usr/bin/time -l "$executable" "$test_name" --ignored --nocapture
    ;;
  idle)
    "$root/scripts/build.sh"
    profile="${MNEMO_BUILD_PROFILE:-debug}"
    directory="$(mktemp -d /tmp/mnemo-idle.XXXXXXXX)"
    cleanup() {
      rm -f "$directory/test.sqlite" "$directory/test.sqlite-wal" "$directory/test.sqlite-shm" \
        "$directory/test.sqlite.lock" "$directory/capture.sock"
      rmdir "$directory"
    }
    trap cleanup EXIT
    MNEMO_SMOKE_DB="$directory/test.sqlite" /usr/bin/time -l \
      "$root/apps/macos/.build/mnemo-$profile/Mnemo" --benchmark-idle
    ;;
  *) printf '%s\n' "Usage: $0 [core|workspace|idle]" >&2; exit 2 ;;
esac
