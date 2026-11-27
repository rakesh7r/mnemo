#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="${MNEMO_BUILD_PROFILE:-debug}"
binary="${MNEMO_APP_BINARY:-$root/apps/macos/.build/mnemo-$profile/Mnemo}"
if [[ -z "${MNEMO_APP_BINARY:-}" ]]; then "$root/scripts/build.sh"; fi
directory="$(mktemp -d "${TMPDIR:-/tmp}/mnemo-app-smoke.XXXXXXXX")"
pid=""
cleanup() {
  if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; fi
  rm -f "$directory/test.sqlite" "$directory/test.sqlite-wal" "$directory/test.sqlite-shm"
  rm -f "$directory/test.sqlite.lock"
  rmdir "$directory"
}
trap cleanup EXIT
MNEMO_SMOKE_DB="$directory/test.sqlite" MNEMO_SMOKE_IMPORT="$root/fixtures/chatgpt-export.json" "$binary" --smoke-launch &
pid=$!
for ((attempt=0; attempt<40; attempt++)); do
  if ! kill -0 "$pid" 2>/dev/null; then
    wait "$pid"
    pid=""
    exit 0
  fi
  sleep 0.25
done
printf '%s\n' 'Mnemo launch smoke timed out.' >&2
exit 124
