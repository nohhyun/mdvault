# mdvault

A small, offline Mac app for a folder of Markdown notes, built with Rust, Tauri and CodeMirror.

- Notes open formatted. Edit shows the Markdown source.
- `[[wiki links]]`, relative Markdown links, and backlinks.
- Search across all notes, and a quick switcher.
- Renaming or moving a note updates the links to it, and can be undone.
- Notes stay plain files. If one changes on disk while you edit it, nothing is overwritten.
- No network access, account or sync.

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

Engine speed: `cargo run --release -p mdvault-bench -- <folder>`. iCloud: see
`crates/storage/tests/icloud.rs`.

`ui` runs in a browser with sample notes: `cd ui && npm run dev`.

## Releases

**Only pushing a tag that starts with `v` publishes a new version.** Everything else is just tested
(`.github/workflows/build.yml`):

| What happens | Tests | Builds the installer | Publishes a release |
|---|---|---|---|
| Push to `main`, or merge a pull request | yes | yes, as a download on the run's page | no |
| Open or update a pull request | yes | yes, as a download on the run's page | no |
| Change the version number without a tag | yes | yes, as a download on the run's page | no |
| Push a tag such as `v0.2.0` | yes | yes | **yes, if everything passes** |
| Push to another branch without a pull request | no | no | no |

To publish a version:

1. Set `"version"` in `src-tauri/tauri.conf.json`, such as `0.2.0`, and commit it.
2. Tag that commit with the same number and push both:

       git tag v0.2.0 && git push origin main v0.2.0

The release then appears on the Releases page, with the installer and a list of changes.

Nothing is published if a test fails or the tag doesn't match the version in the file. To try again
after a fix, commit it and move the tag:

    git tag -f v0.2.0 && git push origin main && git push -f origin v0.2.0

Only move a tag that has no release yet. After that, use a new version number.

The installer isn't signed by Apple, so macOS blocks it at first. Allow it in System Settings >
Privacy & Security.

## License

[MIT](LICENSE)
