#!/bin/sh
# Prints a note to a PDF in the real app, and measures the result.
# Needs the app built with the smoke feature (see README.md).
#
#   print-test.sh <new work folder>                 takes a few seconds
#   print-test.sh --self-check <new work folder>    also breaks the layout on purpose, in several
#                                                   ways, and makes sure that each is noticed
set -eu
here=$(cd "$(dirname "$0")" && pwd)
self_check=
[ "$1" = "--self-check" ] && { self_check=1; shift; }
mkdir -p "$1"
work=$(cd "$1" && pwd -P)
swiftc -O "$here/print-test.swift" -o "$work/measure"

# print <name> <CSS to add>
print() {
  dir=$work/$1
  mkdir -p "$dir/vault" "$dir/data"
  python3 "$here/print-note.py" > "$dir/vault/print.md"
  cat > "$dir/print.js" <<JS
(async () => {
  while (!document.querySelector(".preview h1")) await new Promise((r) => setTimeout(r, 50));
  const style = document.createElement("style");
  style.textContent = \`@media print { $2 }\`;
  document.head.append(style);
  document.dispatchEvent(new KeyboardEvent("keydown", { key: "p", metaKey: true, shiftKey: true, bubbles: true }));
})();
JS
  printf '{"last_vault":"%s","sessions":{"%s":{"tabs":["print.md"],"active":"print.md"}}}' \
    "$dir/vault" "$dir/vault" > "$dir/data/settings.json"
  MDVAULT_PRINT_TO="$dir/print.pdf" MDVAULT_DATA_DIR="$dir/data" MDVAULT_SMOKE="$dir/print.js" \
    "$here/../target/smoke/release/mdvault" &
  app=$!
  trap 'kill $app 2>/dev/null || true' EXIT
  for _ in $(seq 200); do
    # Complete once its end is written.
    [ -s "$dir/print.pdf" ] && tail -c 16 "$dir/print.pdf" | grep -q '%%EOF' && break
    sleep 0.1
  done
  kill $app 2>/dev/null || true
  wait $app 2>/dev/null || true
}

print normal ""
"$work/measure" "$work/normal/print.pdf" "$work/normal/vault/print.md"
[ -n "$self_check" ] || exit 0

echo "Broken on purpose:"
missed=0
# broken <name> <what has to fail> <CSS>
broken() {
  print "$1" "$3"
  "$work/measure" "$work/$1/print.pdf" "$work/$1/vault/print.md" > "$work/$1/result" || true
  if grep "^FAILED" "$work/$1/result" | grep -q "$2"; then
    echo "ok noticed: $1"
  else
    echo "FAILED not noticed: $1"
    missed=1
  fi
}
broken cut-off-letters "cut off" ".sheet { padding: 0 !important; }"
broken uneven-gaps "gaps" ".sheet p { text-wrap: pretty; }"
broken no-hyphens "hyphenated" ".sheet { -webkit-hyphens: manual !important; hyphens: manual !important; }"
broken stranded-headings "alone" ".sheet .keep { break-inside: auto !important; padding: 0 !important; margin: 0 !important; }"
broken ragged-lines "right edge" ".sheet { text-align: left !important; }"
broken missing-text "words" ".sheet td:last-child { display: none; }"
broken narrow-page "margins" ".sheet { margin-right: 60pt; }"
exit $missed
