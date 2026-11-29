#!/usr/bin/env bash
set -euo pipefail
REC_DIR=$(cd "$(dirname "$0")" && pwd)
REPO_DIR=$(dirname "$(dirname "$REC_DIR")")
cargo build --release -q --manifest-path "$REPO_DIR/Cargo.toml"
bash "$REC_DIR/assets.sh"
scenes=("$@")
if [[ ${#scenes[@]} -eq 0 ]]; then
  for f in "$REC_DIR"/scenes/*.sh; do
    n=$(basename "$f" .sh)
    [[ "$n" == smoke || "$n" == broken ]] || scenes+=("$n")
  done
fi
status=0
for s in "${scenes[@]}"; do
  echo "recording $s"
  if ! bash -c 'source "$1/lib.sh"; desktop_up; source "$1/scenes/$2.sh"' _ "$REC_DIR" "$s"; then
    echo "scene $s failed" >&2
    status=1
  fi
done
exit "$status"
