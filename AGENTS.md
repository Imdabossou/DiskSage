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
- System folders and installed programs are sticky "Don't delete" rules that block generic rules below them. Inside a "Safe" folder, generic rules are ignored. Inside other "Don't delete" folders (app data), a file type alone never makes something deletable.
- A folder that holds a protected place (`Rule::protects_parents`) can't be deleted as a whole.
- Follow the system light/dark theme and accent colour, with an override in the app.
- Keep README.md short. User how-to goes in `docs/guide.md`, developer detail in BUILDING.md.

## Traps

- Unit tests must not use `/tmp`. It matches a "Safe" temp rule, so every other rule changes inside it.
- Emptying the scanned root folder is only allowed when it's labelled Safe. A scanned home folder must never be offered for emptying.
- A folder called `cache` is only "Safe" where programs keep their data (`app_cache()`). Source code uses that name too.
- `000003.log` and similar are live LevelDB databases, not logs.
- Never trash a folder with a drive mounted inside: emptying the bin would delete the drive's files. `actions::mount_inside` checks at delete time.
- `trash` must stay at 5.4.1 or newer: older versions permanently delete on Windows what the Recycle Bin can't take. The crate is unmaintained since 5.4.2.
- On Windows `C:` is the current folder on that drive, not `C:\`.
- Removing items re-sorts the tree, so stored paths must be mapped again (`tree::names`, `tree::find`).
- Global npm `lib/node_modules` must stay "Don't delete". It holds installed programs.
- Test deletion with a sandbox `HOME` under `target/`, so the real Trash isn't touched.
- Wine runs the Windows build with `WINEDLLOVERRIDES="mscoree,mshtml="`.
- The ignored tests use the real bin and mount drives, and change the Recycle Bin size limit. Run them on CI's Windows and macOS machines, not on someone's PC.
- Not yet verified on real machines: OneDrive placeholders and the UAC prompt of the admin relaunch.
