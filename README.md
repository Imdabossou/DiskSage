# <img src="assets/disksage.png" width="36" align="top" alt=""> DiskSage

**Your disk is full. Something is huge. But can you delete it?**

DiskSage finds what is filling your disk, quickly, like other disk-space tools do. It also tells you in plain words what
each big thing *is* and whether it's safe to delete, and points you to the proper way to clean it up.

It runs on Windows, macOS and Linux.

![Folders view with advice for each item](docs/folders.png)

## What it does

- **Measures fast.** It scans on all CPU cores and counts what each file really takes on disk. Links and junctions
  aren't followed, hard-linked files count once (on macOS and Linux), and OneDrive "online only" files count as
  nothing.
- **Explains everything it recognises**, using about 170 built-in rules for Windows, macOS and Linux:
  Temp folders, browser caches, `node_modules`, Rust `target` folders, the Windows Update cache, WinSxS, the
  hibernation file, iPhone backups, Xcode files, package-manager caches, Docker, Steam games, virtual-machine disks and
  more. Every item gets one of five labels:

  | Label | Meaning |
  |---|---|
  | **Safe to delete** | Temporary files, caches and build output. Deleting them loses nothing. |
  | **Clean with a tool** | Space you can win back, but through the proper tool (Disk Cleanup, `apt clean`, `docker system prune`…). DiskSage says which one. |
  | **Check first** | Probably your own files. Only you know whether you still need them. |
  | **Don't delete** | Your system or a program needs it. |
  | **Not sure** | DiskSage doesn't recognise it, so it tells you not to delete it until you know what it is. |

- **Suggestions**: one list of the biggest things that can safely go, with the total you'd get back.
- **Map**: a treemap of the folder, coloured by those labels, so the safe areas stand out at a glance.
- **Largest files** and **File types** lists.
- **Deleting is careful.** Everything goes to the Recycle Bin / Trash, never straight to deletion. Your own and
  unrecognised files need an extra "I've checked" tick. DiskSage won't delete system files, programs or anything
  that should be cleaned with a tool, and it only empties folders like Temp instead of removing the folder itself.
- Light and dark mode, following your system (and its accent colour), or set it yourself.

![Map coloured by safety](docs/map.png)

![Suggestions](docs/suggestions.png)

## Download

Get the latest build for your system from the [releases page](../../releases/latest):

- **Windows**: `DiskSage-…-windows-x64.exe`. It's a single file and needs no installing. It isn't code-signed yet, so
  SmartScreen will warn you: click **More info → Run anyway**. Some folders can only be measured by an administrator;
  DiskSage offers **Restart as administrator** when it meets one.
- **macOS** (Apple Silicon and Intel): unzip `DiskSage-…-macos-universal.zip` and move DiskSage to Applications. It
  isn't notarised yet, so the first time, **right-click it and choose Open**.
- **Linux**: unpack `DiskSage-…-linux-x64.tar.gz` and run `DiskSage`. A `.desktop` file and icon are included.

## Command line

```
DiskSage [folder]              open the window (and start scanning the folder)
DiskSage --report <folder>     print a text report instead of opening a window
DiskSage --all-drives          also count other drives mounted inside the folder
DiskSage --demo                show a made-up example folder (nothing on disk is touched)
```

![Largest files](docs/largest-files.png)

## How the advice works

Rules match on where something is (`C:\Users\*\AppData\Local\Temp`, `~/Library/Caches`, `/var/cache/apt`), on folder
names next to a known file (`node_modules` beside `package.json`, `target` beside `Cargo.toml`) or on file types
(`.iso`, `.vhdx`, `.dmp`). Everything inside a recognised folder inherits its advice. System folders and installed
programs block the generic rules below them, so the `node_modules` folder inside an installed app is never called
"safe". The rules live in [`src/advice.rs`](src/advice.rs); corrections and new rules are welcome.

DiskSage only ever suggests. It can't know your situation, so when in doubt it says "check first".

## Build

You need [Rust](https://rustup.rs) (stable).

```
cargo run --release              # the app
cargo test                       # the tests
```

Linux builds need nothing extra beyond a desktop with OpenGL. Windows binaries can also be cross-built from Linux
with `cargo build --release --target x86_64-pc-windows-gnu` (needs mingw-w64).

## Licence

DiskSage is free software under the [GNU General Public License v3.0 or later](LICENSE). You can use, study, share
and change it. If you share a changed version, you must share its source under the same licence.
