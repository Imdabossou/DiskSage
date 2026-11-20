# <img src="assets/disksage.png" width="36" align="top" alt=""> DiskSage

**Your disk is full. Something is huge. But can you delete it?**

DiskSage finds what's filling your disk, fast, and tells you in plain words what each big thing is, whether it's safe to delete, and the proper way to clean it up. For Windows, macOS and Linux.

![Folders view with advice for each item](docs/folders.png)

## Features

- **Fast scans** on all CPU cores, counting what each file really takes on disk
- **Plain-English advice** for about 170 kinds of files and folders, from browser caches to old iPhone backups
- **Suggestions**: the biggest things that can safely go, and how much space you'd get back
- **A colour-coded map** so the safe-to-delete areas stand out
- **Largest files and file types** at a glance
- **Careful deleting**: everything goes to the Recycle Bin or Trash, and system files are protected
- **Light and dark themes** that follow your system

Every item gets one of five labels:

| Label | Meaning |
|---|---|
| **Safe to delete** | Temporary files, caches and build output. Deleting them loses nothing. |
| **Clean with a tool** | Space you can win back through the proper tool, like Disk Cleanup or `docker system prune`. DiskSage says which one. |
| **Check first** | Probably your own files. Only you know whether you still need them. |
| **Don't delete** | Your system or a program needs it. |
| **Not sure** | DiskSage doesn't recognise it, so leave it until you know what it is. |

<p>
  <img src="docs/map.png" width="385" alt="Map coloured by safety">
  <img src="docs/suggestions.png" width="385" alt="Suggestions">
</p>

## Download

Get the build for your system from the [releases page](../../releases):

- **Windows:** `DiskSage-…-windows-x64.exe`, a single file with nothing to install. It isn't code-signed yet, so SmartScreen will warn you: click **More info → Run anyway**.
- **macOS** (Apple Silicon and Intel): unzip `DiskSage-…-macos-universal.zip` and move DiskSage to Applications. It isn't notarised yet, so the first time, **right-click it and choose Open**.
- **Linux:** unpack `DiskSage-…-linux-x64.tar.gz` and run `DiskSage`.

The [user guide](docs/guide.md) covers deleting safely, the command line and how the advice works.

## Licence

Free and open source under the [GNU GPL v3 or later](LICENSE). Want to build it yourself? See [BUILDING.md](BUILDING.md).
