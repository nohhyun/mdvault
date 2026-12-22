#!/bin/sh
# Runs smoke.js in the real app on a throwaway copy of a vault.
# Usage: smoke.sh <vault to copy> <new work folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$2
"$here/copy-vault.sh" "$1" "$work/vault"
mkdir "$work/vault/smoke"
cp "$here/../src-tauri/icons/128x128.png" "$work/vault/smoke/pic.png"
MDVAULT_PRINT_TO="$work/print.pdf" MDVAULT_DATA_DIR="$work/data" MDVAULT_SMOKE="$here/smoke.js" "$here/../target/smoke/release/mdvault" "$work/vault" &
app=$!
trap 'kill $app 2>/dev/null || true' EXIT
for _ in $(seq 400); do
  if [ -e "$work/vault/smoke/please-change.md" ] && [ ! -e "$work/changed" ]; then
    printf theirs > "$work/vault/smoke/moved/uno.md"
    touch "$work/changed"
  fi
  [ -e "$work/vault/smoke-report.md" ] && break
  kill -0 $app 2>/dev/null || { echo "the app stopped" >&2; exit 1; }
  sleep 0.1
done
cat "$work/vault/smoke-report.md"
for _ in $(seq 100); do [ -s "$work/print.pdf" ] && break; sleep 0.1; done
[ "$(head -c 5 "$work/print.pdf")" = "%PDF-" ] && echo "ok printed to a PDF" || { echo "FAILED no PDF"; exit 1; }
! grep -q '^FAILED' "$work/vault/smoke-report.md"
