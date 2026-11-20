# AGENTS.md

Disk space analyser with beginner-friendly "safe to delete" advice, for Windows, macOS and Linux. Rust, egui.

## Commands

- Tests: `cargo test --locked`
- Lint: `cargo fmt --check` and `cargo clippy --all-targets --locked -- -D warnings`
- Run: `cargo run --release`, or `-- --demo` for a made-up folder
- Headless: `DiskSage --report <folder>`
- Screenshot flags: `--demo --theme light|dark --size WxH --tab folders|map|suggestions|files|types --select a/b/c`
- More in [BUILDING.md](BUILDING.md)

## Conventions

- Branches: work on `development`; `main` only gets tested releases.
- Advice must err on the side of caution. Anything unrecognised is "Not sure", and anything that might be the user's own is "Check first".
- Deleting only ever moves to the Recycle Bin or Trash. Never add permanent deletion.
- System folders and installed programs are sticky "Don't delete" rules that block generic rules below them. Inside a "Safe" folder, generic rules are ignored.
- Follow the system light/dark theme and accent colour, with an override in the app.
- Keep README.md short. User how-to goes in `docs/guide.md`, developer detail in BUILDING.md.

## Traps

- Unit tests must not use `/tmp`. It matches a "Safe" temp rule, so every other rule changes inside it.
- Emptying the scanned root folder is only allowed when it's labelled Safe. A scanned home folder must never be offered for emptying.
- Global npm `lib/node_modules` must stay "Don't delete". It holds installed programs.
- Test deletion with a sandbox `HOME` under `target/`, so the real Trash isn't touched.
- Wine runs the Windows build with `WINEDLLOVERRIDES="mscoree,mshtml="`.
- Not yet verified on real macOS and Windows machines: Recycle Bin behaviour for huge folders, OneDrive placeholders and the admin relaunch.
