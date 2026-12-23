# mdvault

A small, offline Mac app for a folder of Markdown notes, built with Rust, Tauri and CodeMirror.

- Notes open formatted. Edit shows the Markdown source.
- `[[wiki links]]`, relative Markdown links, and backlinks.
- LaTeX math: `$E = mc^2$` within a line, `$$…$$` on its own. Exports have it too; Word and LaTeX
  keep the source of a formula they can't have, and say so.
- Mermaid diagrams, drawn offline.
- Printing, with book-like typography.
- Export to a web page, Word (which Google Docs opens), PDF and LaTeX.
- Search across all notes, and a quick switcher.
- Large folders open fast. Folders can be left out of the vault without touching them on disk.
- Renaming or moving a note updates the links to it, and can be undone.
- Notes stay plain files. If one changes on disk while you edit it, nothing is overwritten.
- Offline, with no account or sync. mdvault goes online only when you choose Check for Updates….

Needs macOS 14 or later. This is an early version: keep a backup of your notes.

## Build

Needs Rust and Node. `cargo` may be in `~/.cargo/bin` without being on your PATH.

    cd ui && npm install && cd ..
    ui/node_modules/.bin/tauri build        # target/release/bundle/macos/mdvault.app
    scripts/make-pkg.sh                     # target/release/bundle/pkg/mdvault-<version>.pkg

To try a vault without any risk to it, open it read-only:

    target/release/mdvault --read-only <folder>

## Checks

    cargo test && cargo clippy --all-targets
    cd ui && npm run check && npm test

These use the real app, built with the test hook:

    CARGO_TARGET_DIR=target/smoke cargo build --release -p mdvault --features smoke,tauri/custom-protocol
    scripts/smoke.sh <vault> <new folder>       # drives the window on a copy of the vault
    scripts/measure.py <vault> <work folder>    # launch time and memory, read-only

Printing, in the real app. Measures the PDF: margins, letters cut off at the edge, missing text, line
and page breaks, spacing, hyphenation and page numbers. After changing the test itself, `--self-check`
makes sure that it still notices when each of these is broken:

    scripts/print-test.sh [--self-check] <new folder>

Exports, in the real app. Exports a difficult note in every format and checks the files. Needs LaTeX:

    scripts/export-test.sh <new folder>

Updates, in the real app. Builds a release and a preview with a test key, and tries to update them
from servers on this Mac:

    scripts/update-test.py <new folder>

Engine speed: `cargo run --release -p mdvault-bench -- <folder>`. iCloud: see
`crates/storage/tests/icloud.rs`.

`ui` runs in a browser with sample notes: `cd ui && npm run dev`.

## Releases

**A new version is out once its draft release is published on GitHub, and not before.** Pushing a tag
that starts with `v` makes that draft. Everything else is just tested (`.github/workflows/build.yml`):

| What happens | Tests | Builds the installer | Makes a draft release |
|---|---|---|---|
| Push to `main`, or merge a pull request | yes | yes, as a download on the run's page | no |
| Open or update a pull request | yes | yes, as a download on the run's page | no |
| Push a tag such as `v0.2.0` | yes | yes | yes, if everything passes |
| Push to another branch without a pull request | no | no | no |

To release a version:

1. Set `"version"` in `src-tauri/tauri.conf.json`, and say what changed in `CHANGELOG.md`. Commit both.
2. Tag that commit with the same number and push both:

       git tag v0.2.0 && git push origin main v0.2.0

3. Run the checks that need a real Mac: `scripts/smoke.sh`, `scripts/print-test.sh`, `scripts/export-test.sh`,
   `scripts/measure.py`, and the iCloud test
   if `crates/storage` changed.
4. Install the `.pkg` from the draft on the Releases page, and try it.
5. Publish the draft. From then on, Check for Updates… offers it.

No draft is made if a test fails, the tag doesn't match the version, or the changelog doesn't mention
it. To try again after a fix, delete the draft if there is one, commit, and move the tag:

    git tag -f v0.2.0 && git push origin main && git push -f origin v0.2.0

To release a preview first, do the same with a version such as `0.4.0-beta.1`, and its own part in
`CHANGELOG.md`. The draft is marked as a pre-release: leave it that way when publishing. Only copies
with Include Preview Versions turned on are offered it, or people who install its `.pkg`. The finished
`0.4.0` is then offered to everyone, previews included. Updates never go back to a lower version.

Never move the tag of a published version. If a published version is bad, turn it back into a draft,
so nobody else gets it, and publish a higher number.

If GitHub has no free Mac, jobs are cancelled after 15 minutes: `gh run rerun <id> --failed`.

Updates are signed. The key is in the repository's `release` environment, which only builds of `v*`
tags can use. `update-keys/` holds the public keys. When the key changes, the old one signs the new
one, and installed copies of any age follow that to the key in use (`src-tauri/src/keys.rs`). If the
key is lost, a new version has to be installed by hand on every Mac.

The installer isn't signed by Apple, so macOS blocks it at first. Allow it in System Settings >
Privacy & Security.

## License

[MIT](LICENSE)
