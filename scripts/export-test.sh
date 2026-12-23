#!/bin/sh
# Exports a difficult note in every format from the real app, and checks the files.
# Needs LaTeX, and the app built with the smoke feature (see README.md).
# Usage: export-test.sh <new work folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1/vault" "$1/data" "$1/out"
work=$(cd "$1" && pwd -P)
swiftc -O "$here/export-test.swift" -o "$work/describe" &
python3 "$here/export-note.py" > "$work/vault/export.md"
echo "# Other" > "$work/vault/other.md"
cp "$here/../src-tauri/icons/128x128.png" "$work/vault/pic.png"
sips -s format heic "$work/vault/pic.png" --out "$work/vault/photo.heic" > /dev/null
echo '<svg xmlns="http://www.w3.org/2000/svg" width="60" height="30"><rect width="60" height="30" rx="6" fill="teal"/></svg>' > "$work/vault/drawing.svg"
printf '{"last_vault":"%s","sessions":{"%s":{"tabs":["export.md"],"active":"export.md"}}}' "$work/vault" "$work/vault" > "$work/data/settings.json"
cat > "$work/export.js" <<'JS'
(async () => {
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  while (!document.querySelector(".preview h1")) await wait(50);
  const said = [];
  for (const id of ["html", "word", "latex", "pdf", "latex-pdf"]) {
    document.querySelector(".notices")?.replaceChildren();
    await invoke("choose_menu", { id: `export-${id}` });
    for (const end = Date.now() + 40000; !document.querySelector(".notice") && Date.now() < end;) await wait(50);
    said.push(`${id}: ${document.querySelector(".notice")?.textContent}`);
  }
  await invoke("create_note", { vaultId: 1, note: "report.md", text: said.join("\n") + "\n" });
})();
JS
MDVAULT_EXPORT_TO="$work/out" MDVAULT_DATA_DIR="$work/data" MDVAULT_SMOKE="$work/export.js" "$here/../target/smoke/release/mdvault" &
app=$!
trap 'kill $app 2>/dev/null || true' EXIT
for _ in $(seq 900); do [ -e "$work/vault/report.md" ] && break; kill -0 $app 2>/dev/null || break; sleep 0.1; done
cat "$work/vault/report.md"
wait %1 2>/dev/null || true
[ "$(grep -c 'Kept as source, because of mistakes: Line 3' "$work/vault/report.md")" = 5 ] || { echo "FAILED the mistake isn't reported"; exit 1; }
python3 "$here/export-test.py" "$work"
