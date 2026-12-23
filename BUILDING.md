# Building DiskSage

## Requirements

- [Rust](https://rustup.rs) (stable)
- Linux: a desktop with OpenGL. Nothing else extra.
- To cross-build Windows binaries from Linux: mingw-w64 and the `x86_64-pc-windows-gnu` target

## Commands

```sh
cargo run --release                                     # the app
cargo run --release -- --demo                           # a made-up folder, nothing on disk touched
cargo test --locked                                     # tests
cargo test --locked -- --ignored --test-threads 1       # Windows, macOS: uses the real bin, mounts a drive
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --target x86_64-pc-windows-gnu    # Windows exe from Linux
```

CI runs fmt, clippy and the tests on Linux, Windows and macOS, then builds the bundles (Linux `.tar.gz`, Windows `.exe`, macOS universal `.app` in a zip). Pushing a `v*` tag publishes them as a release.

## Source layout

| File | What |
| --- | --- |
| `src/scan.rs` | The parallel scanner. Stays on one drive, handles hard links and cloud placeholders |
| `src/advice.rs` | The rules that label each item |
| `src/disks.rs` | The drives, and what is mounted where |
| `src/actions.rs` | Moving to the Recycle Bin or Trash, with the safety checks |
| `src/app.rs` | The window: Folders, Map, Suggestions, Largest files, File types and the details panel |
| `src/treemap.rs` | The map layout |
| `src/report.rs` | `--report` text output |
| `src/demo.rs` | The `--demo` folder, also used for the README screenshots |
| `src/elevate.rs` | Windows "Restart as administrator" |
| `src/theme.rs`, `src/system_accent.rs` | Light, dark and the system accent colour |
| `packaging/` | macOS `Info.plist` and the Linux `.desktop` file |
