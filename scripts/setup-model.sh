#!/usr/bin/env bash
set -euo pipefail
umask 077

revision=5c38ec7c405ec4b44b94cc5a9bb96e735b38267a
model_sha=828e1496d7fabb79cfa4dcd84fa38625c0d3d21da474a00f08db0f559940cf35
tokenizer_blob=688882a79f44442ddc1f60d70334a7ff5df0fb47
root="${MNEMO_MODEL_ROOT:-$HOME/Library/Application Support/com.localmemory.mnemo/models}"
destination="$root/bge-small-en-v1.5-$revision"
source_url="https://huggingface.co/BAAI/bge-small-en-v1.5"

case "${1:-}" in
  --download)
    [[ $# == 1 ]]
    printf '%s\n' "BAAI/bge-small-en-v1.5 (MIT), 133.8 MB from $source_url."
    read -r -p 'Type download to authorize this download: ' consent
    [[ "$consent" == download ]] || exit 1
    ;;
  --import)
    [[ $# == 2 && -d "$2" ]] || { printf '%s\n' 'Pass a directory containing model.onnx and tokenizer.json.' >&2; exit 2; }
    ;;
  *) printf '%s\n' "Usage: $0 --download | --import DIRECTORY" >&2; exit 2 ;;
esac

mkdir -p "$root"
[[ ! -e "$destination" ]] || { printf '%s\n' 'Pinned model directory already exists.' >&2; exit 1; }
staging="$(mktemp -d "$root/.install.XXXXXXXX")"
trap 'rm -f "$staging/model.onnx" "$staging/tokenizer.json"; rmdir "$staging" 2>/dev/null || true' EXIT

if [[ "$1" == --download ]]; then
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 300 \
    --max-filesize 133093490 --output "$staging/model.onnx" "$source_url/resolve/$revision/onnx/model.onnx"
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --max-time 60 \
    --max-filesize 711396 --output "$staging/tokenizer.json" "$source_url/resolve/$revision/tokenizer.json"
else
  for file in model.onnx tokenizer.json; do
    [[ -f "$2/$file" ]] || { printf '%s\n' 'Model assets are missing.' >&2; exit 1; }
  done
  [[ "$(stat -f '%z' "$2/model.onnx")" == 133093490 && "$(stat -f '%z' "$2/tokenizer.json")" == 711396 ]] ||
    { printf '%s\n' 'Model asset size does not match the pinned release.' >&2; exit 1; }
  cp "$2/model.onnx" "$2/tokenizer.json" "$staging/"
fi

actual_model_sha="$(shasum -a 256 "$staging/model.onnx" | cut -d ' ' -f 1)"
actual_tokenizer_blob="$(git hash-object "$staging/tokenizer.json")"
[[ "$actual_model_sha" == "$model_sha" && "$actual_tokenizer_blob" == "$tokenizer_blob" ]] ||
  { printf '%s\n' 'Model assets failed integrity verification.' >&2; exit 1; }
mv -n "$staging" "$destination"
printf '%s\n' "Installed pinned model at $destination"
