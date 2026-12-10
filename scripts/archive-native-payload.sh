#!/usr/bin/env bash
# Archive a staged desktop payload and compare its extracted executable to the input.
set -euo pipefail
label=${1:?platform label}
payload=${2:?payload directory}
entry=${3:?desktop executable}
output=${4:?absolute path for new archive}
extracted=${5:?absolute path for extracted executable}
[[ ! -e "$output" ]] || { echo "Candidate archive already exists: $output" >&2; exit 1; }
parent=$(dirname "$payload")
folder=$(basename "$payload")
member="$folder/${entry#"$payload/"}"
shopt -s dotglob
case "$label" in
  Windows-x64)
    (cd "$parent" && 7z a -tzip -mm=Deflate -mx=9 "$output" "$folder"/* >/dev/null)
    7z x -so "$output" "$member" > "$extracted" ;;
  Linux-x64)
    (cd "$parent" && tar -cf - "$folder"/*) | gzip -n -9 > "$output"
    tar -xOzf "$output" "$member" > "$extracted" ;;
  macOS-arm64|macOS-x64)
    ditto -c -k --keepParent "$payload" "$output"
    unzip -p "$output" "$member" > "$extracted" ;;
  *) exit 2 ;;
esac
cmp "$entry" "$extracted"
