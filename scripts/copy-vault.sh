#!/bin/sh
# Copies a vault for testing: notes, PDFs and HTML as they are, everything else as empty
# stand-ins. Only reads from the vault, and never downloads anything from iCloud.
# Usage: copy-vault.sh <vault> <new folder>
set -eu
[ -d "$1" ] || { echo "no such folder: $1" >&2; exit 1; }
[ ! -e "$2" ] || { echo "$2 already exists" >&2; exit 1; }
mkdir -p "$2"
to=$(cd "$2" && pwd)
cd "$1"
find . -name '.?*' -prune -o -type d -print | while IFS= read -r d; do mkdir -p "$to/$d"; done
find . -name '.?*' -prune -o -type f -print | while IFS= read -r f; do : > "$to/$f"; done
find . -name '.?*' -prune -o -type f ! -flags +dataless \
  \( -iname '*.md' -o -iname '*.pdf' -o -iname '*.html' \) -print |
  while IFS= read -r f; do cat "$f" > "$to/$f"; done
