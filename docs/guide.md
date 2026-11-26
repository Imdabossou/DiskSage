# Using DiskSage

## Scanning

Open DiskSage and pick a folder or drive. It scans on all CPU cores and counts what each file really takes on disk:

- Links and junctions aren't followed.
- Hard-linked files count once (on macOS and Linux).
- OneDrive "online only" files count as nothing, because they aren't on your disk.
- Other drives mounted inside the folder aren't counted unless you ask (`--all-drives`).

On Windows, some folders can only be measured by an administrator. DiskSage offers **Restart as administrator** when it meets one.

## The views

- **Folders**: the folder tree, biggest first, with the advice for each item.
- **Map**: a treemap of the folder, coloured by the advice labels.
- **Suggestions**: one list of the biggest things that can safely go, with the total you'd get back.
- **Largest files** and **File types**.

![Largest files](largest-files.png)

## Deleting

- Everything goes to the Recycle Bin or Trash, never straight to deletion.
- Your own files and anything DiskSage doesn't recognise need an extra "I've checked" tick.
- DiskSage won't delete system files, programs, or anything that should be cleaned with a tool. For those, it tells you which tool to use.
- For folders like Temp, it empties the folder instead of removing the folder itself.
- **Advanced mode** (Settings → "Advanced mode: let me delete anything") is for when you know better. Items DiskSage would refuse get a "Delete anyway (advanced)…" button and the Delete key works on them too. It still goes to the bin, shows why DiskSage advises against it, and needs a tick first. Links and other drives are never offered. The view updates straight away, with no rescan.

## Command line

```
DiskSage [folder]              open the window (and start scanning the folder)
DiskSage --report <folder>     print a text report instead of opening a window
DiskSage --all-drives          also count other drives mounted inside the folder
DiskSage --demo                show a made-up example folder (nothing on disk is touched)
```

## How the advice works

Rules match on where something is (`C:\Users\*\AppData\Local\Temp`, `~/Library/Caches`, `/var/cache/apt`), on folder names next to a known file (`node_modules` beside `package.json`, `target` beside `Cargo.toml`), or on file types (`.iso`, `.vhdx`, `.dmp`). Everything inside a recognised folder inherits its advice. System folders and installed programs block the generic rules below them, so the `node_modules` folder inside an installed app is never called "safe".

DiskSage only ever suggests. It can't know your situation, so when in doubt it says "check first". Corrections and new rules are welcome: see [CONTRIBUTING.md](../CONTRIBUTING.md).
