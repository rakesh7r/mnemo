#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
profile="$root/scripts/offline.sb"
sandbox-exec -f "$profile" python3 - <<'PY'
import errno
import socket
with socket.socket() as probe:
    try:
        probe.connect(("127.0.0.1", 9))
    except OSError as error:
        if error.errno not in (errno.EACCES, errno.EPERM):
            raise
    else:
        raise SystemExit("IP network unexpectedly available")
print("IP outbound restrictions enforced")
PY
CARGO_NET_OFFLINE=true sandbox-exec -f "$profile" "$root/scripts/test.sh"
