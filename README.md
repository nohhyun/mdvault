# mdvault

A small, offline Mac app for a folder of Markdown notes. Requirements and design are in
`~/Documents/work/mdvault`.

## Build

Needs Rust and Node. `cargo` may be in `~/.cargo/bin` without being on your PATH.

    cd ui && npm install && cd ..
    ui/node_modules/.bin/tauri build        # target/release/bundle/macos/mdvault.app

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
