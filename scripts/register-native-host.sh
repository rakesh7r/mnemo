#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 ]]; then
  printf '%s\n' "Usage: $0 EXTENSION_ID /absolute/path/to/Mnemo.app/Contents/Helpers/mnemo-native-host" >&2
  exit 2
fi
python3 - "$@" <<'PY'
import json
import os
from pathlib import Path
import re
import stat
import sys

extension_id, executable = sys.argv[1:]
target = Path(executable)
if not re.fullmatch(r"[a-p]{32}", extension_id):
    sys.exit("Use the 32-character ID shown by Chrome for this unpacked extension.")
if not target.is_absolute() or not target.is_file() or not os.access(target, os.X_OK):
    sys.exit("Pass the absolute path to the executable packaged native host.")

os.umask(0o077)
support = Path.home() / "Library" / "Application Support"
app_directory = support / "com.localmemory.mnemo"
manifest_directory = support / "Google" / "Chrome" / "NativeMessagingHosts"
app_directory.mkdir(parents=True, exist_ok=True)
metadata = app_directory.lstat()
if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.getuid() or metadata.st_mode & 0o077:
    sys.exit("Mnemo's data directory must be owner-only.")
manifest_directory.mkdir(parents=True, exist_ok=True)

manifest = manifest_directory / "com.localmemory.mnemo.json"
registration = app_directory / "browser-extension-id"
documents = {
    registration: extension_id + "\n",
    manifest: json.dumps({
        "name": "com.localmemory.mnemo",
        "description": "Mnemo local conversation capture",
        "path": str(target),
        "type": "stdio",
        "allowed_origins": [f"chrome-extension://{extension_id}/"]
    }, indent=2) + "\n",
}
for path, contents in documents.items():
    if path.is_symlink() or (path.exists() and (not path.is_file() or path.read_text() != contents)):
        sys.exit(f"Registration differs at {path}. Remove the old Mnemo registration before replacing it.")

for path, contents in documents.items():
    try:
        with path.open("x") as handle:
            handle.write(contents)
    except FileExistsError:
        continue
print(f"Registered {manifest}")
PY
