# Contributing to DiskSage

Thanks for helping! A few things to know first.

- **Wrong or missing advice:** open an issue with the full path, what the item really is, and the label you'd expect. New rules and corrections to [`src/advice.rs`](src/advice.rs) are very welcome.
- **Other bugs:** include your operating system and the output of `DiskSage --report <folder>` if it helps.
- **Branches:** open pull requests against `development`. `main` only gets tested releases.
- **Checks:** `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked` must pass. CI runs them on Linux, Windows and macOS. See [BUILDING.md](BUILDING.md).
- **Caution first:** a rule may only call something "Safe to delete" if deleting it loses nothing. When in doubt, use "Check first". New rules need a test.
- **Deleting stays reversible:** everything goes to the Recycle Bin or Trash. Changes must not add permanent deletion or let protected items be deleted.
- **Licence:** contributions are accepted under the project's licence (GPL-3.0-or-later). Third-party code must be GPL-compatible.
- **Security issues:** please report them privately, see [SECURITY.md](SECURITY.md).
