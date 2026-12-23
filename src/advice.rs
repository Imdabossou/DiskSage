//! Plain-language advice: what a folder or file is, whether it is safe to delete, and the proper
//! way to clean it. Rules match on path components (case-insensitive), so they work for any user
//! name and any drive letter.
//!
//! A rule matches a node in one of three ways:
//! - `Abs`: the whole path from the drive root (Windows) or `/` (macOS, Linux), with `*` globs.
//! - `Tail`: the last few names anywhere, such as `node_modules` next to a `package.json`.
//! - `Ext`: a file extension.
//!
//! Everything inside a matched folder inherits its advice unless a deeper rule matches. A
//! "sticky" rule (system folders, installed programs) stops the generic `Tail`/`Ext` rules from
//! applying below it, so `C:\Program Files\App\node_modules` is never called safe to delete.

use std::path::{Component, Path};

pub type RuleId = u16;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Temporary or rebuildable: deleting it loses nothing.
    Safe,
    /// Space you can win back, but through the proper tool, not by deleting files.
    Tool,
    /// Probably yours: only you know if you still need it.
    Review,
    /// Needed by the system or a program.
    Keep,
    /// No rule matched.
    Unknown,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::Safe => "Safe to delete",
            Level::Tool => "Clean with a tool",
            Level::Review => "Check first",
            Level::Keep => "Don't delete",
            Level::Unknown => "Not sure",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Level::Safe => "Safe",
            Level::Tool => "Tool",
            Level::Review => "Check",
            Level::Keep => "Keep",
            Level::Unknown => "",
        }
    }
}

/// What the app may do with the matched item itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Nothing: the advice explains the right way instead.
    None,
    /// Move the item to the Recycle Bin / Trash.
    Trash,
    /// Move what's inside to the Recycle Bin / Trash, but keep the folder (Temp, caches).
    Contents,
}

pub const WIN: u8 = 1;
pub const MAC: u8 = 2;
pub const LINUX: u8 = 4;
pub const ALL: u8 = WIN | MAC | LINUX;
/// Windows and macOS both keep home folders under `Users`.
const WM: u8 = WIN | MAC;

#[derive(Clone, Copy, Debug)]
pub enum Pat {
    Abs(&'static [&'static str]),
    Tail(&'static [&'static str]),
    Ext(&'static [&'static str]),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Any,
    Dir,
    File,
}

#[derive(Debug)]
pub struct Rule {
    pub os: u8,
    pub pat: Pat,
    pub level: Level,
    pub title: &'static str,
    pub why: &'static str,
    pub how: &'static str,
    pub sticky: bool,
    pub act: Act,
    /// Whether things inside this folder may be moved to the bin one by one.
    pub children_ok: bool,
    target: Target,
    sibling: Option<&'static str>,
    /// Generic rules only: may mark something deletable inside app data that is otherwise "Keep".
    ok_in_app_data: bool,
    /// Only matches where programs keep their data. Elsewhere the name says too little: a source
    /// tree can have a folder called `cache` too.
    needs_app_data: bool,
    /// Applies even inside installed programs (Steam keeps its games in Program Files).
    anywhere: bool,
}

impl Rule {
    /// Matches by name or file type anywhere, rather than by a known place.
    pub fn is_generic(&self) -> bool {
        !matches!(self.pat, Abs(_))
    }

    /// A folder holding something with this rule can't be deleted as a whole: a known place that
    /// must stay or needs its own tool, or a mailbox.
    pub fn protects_parents(&self) -> bool {
        match self.pat {
            Abs(_) => matches!(self.level, Level::Keep | Level::Tool),
            Ext(_) => self.level == Level::Keep,
            Tail(_) => false,
        }
    }

    /// Shown on the Suggestions tab.
    pub fn suggest(&self) -> bool {
        matches!(self.level, Level::Safe | Level::Tool)
    }

    const fn sticky(mut self) -> Rule {
        self.sticky = true;
        self
    }
    const fn contents(mut self) -> Rule {
        self.act = Act::Contents;
        self
    }
    /// The folder itself stays, only its contents may go (Downloads, Documents).
    const fn keep_self(mut self) -> Rule {
        self.act = Act::None;
        self
    }
    /// Nothing inside may be deleted from here either.
    const fn hands_off(mut self) -> Rule {
        self.act = Act::None;
        self.children_ok = false;
        self
    }
    const fn dir(mut self) -> Rule {
        self.target = Target::Dir;
        self
    }
    const fn file(mut self) -> Rule {
        self.target = Target::File;
        self
    }
    const fn ok_in_app_data(mut self) -> Rule {
        self.ok_in_app_data = true;
        self
    }
    /// A program's cache folder, recognised by its name alone.
    const fn app_cache(mut self) -> Rule {
        self.target = Target::Dir;
        self.needs_app_data = true;
        self.ok_in_app_data = true;
        self.contents()
    }
    const fn anywhere(mut self) -> Rule {
        self.anywhere = true;
        self
    }
    const fn next_to(mut self, sibling: &'static str) -> Rule {
        self.sibling = Some(sibling);
        self.target = Target::Dir;
        self
    }
}

const fn r(os: u8, pat: Pat, level: Level, title: &'static str, why: &'static str, how: &'static str) -> Rule {
    let (act, children_ok) = match level {
        Level::Safe | Level::Review => (Act::Trash, true),
        _ => (Act::None, false),
    };
    Rule {
        os,
        pat,
        level,
        title,
        why,
        how,
        sticky: false,
        act,
        children_ok,
        target: Target::Any,
        sibling: None,
        ok_in_app_data: false,
        needs_app_data: false,
        anywhere: false,
    }
}

use Level::*;
use Pat::*;

const UNINSTALL_WIN: &str =
    "Uninstall programs you don't use from Settings > Apps > Installed apps. That removes them properly, including the bits stored elsewhere.";
const UNINSTALL_LINUX: &str = "Remove software you don't use with your package manager or software centre (for example `sudo apt remove name`, `sudo dnf remove name` or `sudo pacman -Rns name`).";
const YOUR_FILES: &str = "These are your own files. DiskSage can't know which ones you still want, so it won't call them safe. Sort by size and look at the biggest first.";
const YOUR_FILES_HOW: &str = "Delete what you're sure you don't need. Photos and videos you want to keep but rarely look at can go to an external drive or cloud storage instead.";
const CACHE_WHY: &str =
    "A cache: copies a program keeps so it can start or load things faster. The program rebuilds it when needed, so nothing is lost.";
const CACHE_HOW: &str = "Close the program first. It may be a little slower the next time it starts while it rebuilds the cache.";

const HOMES_WHY: &str = "Holds the home folder of every user on this computer: all their files and settings.";
const HOMES_HOW: &str = "Open a home folder and look at the biggest items inside it.";
const GO_WHY: &str = "Source code of modules Go downloaded. It fetches them again when a project needs them.";
const GO_HOW: &str = "`go clean -modcache`. The files are write-protected, so deleting them by hand often fails halfway.";
const OLLAMA_WHY: &str = "AI models you downloaded with Ollama. Each one can take many GB.";
const OLLAMA_HOW: &str = "`ollama list` shows them and `ollama rm name` removes one. You can download it again later.";

/// Order matters: at any one folder the first matching rule wins, so specific rules come first.
pub static RULES: &[Rule] = &[
    // ---------------------------------------------------------------- Windows
    r(WIN, Abs(&["windows", "temp"]), Safe, "Windows temporary files",
        "Leftovers from installers and updates. Windows doesn't need them once those have finished.",
        "Empty the folder but keep the folder itself. A few files may be in use and refuse to move; that's normal, just skip them. Settings > System > Storage > Temporary files does the same.").contents(),
    r(WIN, Abs(&["windows", "softwaredistribution", "download"]), Tool, "Windows Update downloads",
        "Update files Windows has already downloaded. Once the updates are installed they aren't needed any more.",
        "Open Disk Cleanup from the Start menu, click \"Clean up system files\" and tick \"Windows Update Cleanup\". Or use Settings > System > Storage > Temporary files."),
    r(WIN, Abs(&["windows", "winsxs"]), Tool, "Windows component store",
        "Holds the parts of Windows and older copies of updated parts. Many files here are hard links that also appear elsewhere, so it looks bigger than the space it really takes. Never delete from it by hand: Windows may stop updating or starting.",
        "Disk Cleanup > \"Clean up system files\" > \"Windows Update Cleanup\". Advanced users can run `DISM /Online /Cleanup-Image /StartComponentCleanup` in an administrator terminal.").sticky(),
    r(WIN, Abs(&["windows", "installer"]), Keep, "Windows Installer cache",
        "Programs need these files to update, repair or uninstall themselves. Deleting them can leave programs you can never cleanly remove.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["windows", "memory.dmp"]), Safe, "Crash dump",
        "Saved when Windows crashed, so the cause could be investigated. It is not needed to run anything.",
        "Delete it if you aren't troubleshooting a crash. Disk Cleanup can also remove it (\"System error memory dump files\").").file(),
    r(WIN, Abs(&["windows", "minidump"]), Safe, "Small crash dumps",
        "Small reports saved when Windows crashed. Only useful for troubleshooting.",
        "Safe to empty.").contents(),
    r(WIN, Abs(&["windows", "logs"]), Tool, "Windows logs",
        "Records of updates and repairs. Occasionally they grow large.",
        "Disk Cleanup > \"Clean up system files\" removes the ones that are safe to go."),
    r(WIN, Abs(&["windows"]), Keep, "Windows itself",
        "This is the Windows operating system. Deleting things here by hand can stop your PC from starting.",
        "To free space here safely, open Disk Cleanup from the Start menu and click \"Clean up system files\", or use Settings > System > Storage > Temporary files.").sticky(),
    r(WIN, Abs(&["windows.old"]), Tool, "Previous Windows installation",
        "Kept after a big Windows upgrade so you can go back. Windows deletes it on its own after about 10 days.",
        "If you're happy with the upgrade: Settings > System > Storage > Temporary files > \"Previous Windows installation(s)\". Deleting it in Explorer usually fails on permissions.").sticky(),
    r(WIN, Abs(&["$windows.~bt"]), Tool, "Windows upgrade files",
        "Temporary files from a Windows upgrade.",
        "Settings > System > Storage > Temporary files, or Disk Cleanup > \"Clean up system files\".").sticky(),
    r(WIN, Abs(&["$windows.~ws"]), Tool, "Windows upgrade files",
        "Temporary files from a Windows upgrade.",
        "Settings > System > Storage > Temporary files, or Disk Cleanup > \"Clean up system files\".").sticky(),
    r(WIN, Abs(&["$getcurrent"]), Tool, "Windows upgrade files",
        "Temporary files from a Windows upgrade.",
        "Settings > System > Storage > Temporary files, or Disk Cleanup > \"Clean up system files\".").sticky(),
    r(WIN, Abs(&["pagefile.sys"]), Keep, "Page file (virtual memory)",
        "Windows uses this file as overflow when your RAM is full. It is always in use and can't be deleted.",
        "Its size is set in System Properties > Advanced > Performance > Settings > Advanced > Virtual memory. \"Automatically manage\" is best for almost everyone.").file(),
    r(WIN, Abs(&["swapfile.sys"]), Keep, "Swap file",
        "Used by Windows to page modern apps in and out of memory. Always in use.",
        "Leave it; Windows manages it together with the page file.").file(),
    r(WIN, Abs(&["hiberfil.sys"]), Tool, "Hibernation file",
        "Holds what's in your RAM while the PC hibernates or uses Fast Startup. It is usually close to half your RAM size.",
        "If you never hibernate, `powercfg /hibernate off` in an administrator terminal removes it. That also turns off Fast Startup, so the PC may boot a few seconds slower. Don't delete the file itself.").file(),
    r(WIN, Abs(&["$recycle.bin"]), Tool, "Recycle Bin",
        "Things you deleted go here first, and they still take up space until the bin is emptied.",
        "Right-click the Recycle Bin on your desktop and choose \"Empty Recycle Bin\". Check nothing in it is still wanted first.").sticky().hands_off(),
    r(WIN, Abs(&["system volume information"]), Tool, "System Restore points",
        "Snapshots Windows takes so it can roll back after a bad update or driver. Usually locked, so its size may show as unknown.",
        "Search the Start menu for \"Create a restore point\", pick the drive, click Configure, then lower \"Max Usage\" or delete the old points.").sticky(),
    r(WIN, Abs(&["program files"]), Keep, "Installed programs",
        "Programs live here. Deleting their folders leaves them half-installed and broken.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["program files (x86)"]), Keep, "Installed programs (32-bit)",
        "Older and 32-bit programs live here. Deleting their folders leaves them half-installed and broken.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["programdata", "microsoft", "windows", "wer"]), Safe, "Windows error reports",
        "Crash reports waiting to be sent to Microsoft, or already sent.",
        "Safe to empty. Disk Cleanup can also remove them (\"Windows error reports\").").contents(),
    r(WIN, Abs(&["programdata", "package cache"]), Keep, "Installer cache",
        "Copies of installers that programs need to repair or uninstall themselves.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["programdata"]), Keep, "Shared program data",
        "Settings and data that programs share between all users of this PC. Deleting things here can break programs.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["msocache"]), Keep, "Microsoft Office installer",
        "Office keeps its installer here to repair and update itself.",
        "Leave it, or uninstall Office if you don't use it.").sticky(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "temp"]), Safe, "Your temporary files",
        "Programs put short-lived files here and often forget to tidy up. Nothing here is needed once the program has closed.",
        "Close your programs, then empty the folder (keep the folder itself). Files still in use will refuse to move; just skip them. Settings > System > Storage > Temporary files does the same.").contents(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "programs"]), Keep, "Programs installed just for you",
        "Some programs (VS Code, Discord and others) install here instead of Program Files.",
        UNINSTALL_WIN).sticky(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "microsoft", "windows", "inetcache"]), Safe, "Internet cache",
        CACHE_WHY, CACHE_HOW).contents(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "microsoft", "windows", "explorer"]), Safe, "Thumbnail cache",
        "Small preview pictures Explorer saves for your files. They're made again when needed.",
        "Disk Cleanup > \"Thumbnails\" clears it properly while Explorer is running.").hands_off(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "crashdumps"]), Safe, "Program crash dumps",
        "Saved when a program crashed. Only useful for troubleshooting that crash.",
        "Safe to empty.").contents(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "d3dscache"]), Safe, "DirectX shader cache",
        CACHE_WHY, "Disk Cleanup > \"DirectX Shader Cache\" clears it, or empty the folder.").contents(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "packages"]), Keep, "Store app data",
        "Settings and data for apps from the Microsoft Store.",
        "Uninstall an app from Settings > Apps to remove its data, or use the app's own settings to clear its cache.").sticky(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "docker", "wsl"]), Tool, "Docker Desktop data",
        "Docker's images and containers live in a virtual disk here. Deleting the file loses all of them.",
        "In Docker Desktop: Troubleshoot > Clean / Purge data. Or run `docker system prune -a` to remove unused images.").sticky(),
    r(WIN, Abs(&["users", "*", "appdata"]), Keep, "App data",
        "Settings, saves and data for your programs. Deleting folders here can reset or break them.",
        "Only remove a program's folder here after uninstalling that program. Caches inside are fine to clear; DiskSage marks the ones it recognises."),
    r(WIN, Abs(&["users", "*", "onedrive*"]), Review, "OneDrive",
        "Files here sync with OneDrive. Deleting them here deletes them from OneDrive and your other devices too.",
        "To free space without deleting anything, right-click the folder and choose \"Free up space\". The files stay online and download again when you open them.").keep_self(),
    r(WIN, Abs(&["users", "default"]), Keep, "Default user template",
        "Windows copies this folder for every new user account.",
        "Leave it alone.").sticky(),
    r(WIN, Abs(&["users", "public"]), Review, "Shared files",
        "Files shared between everyone who uses this PC.",
        YOUR_FILES_HOW).keep_self(),

    // ---------------------------------------------------------------- macOS
    r(MAC, Abs(&["system"]), Keep, "macOS itself",
        "Part of macOS. It's protected, so it can't be deleted even if you try.",
        "Nothing to do here. System Settings > General > Storage shows what macOS thinks can go.").sticky(),
    r(MAC, Abs(&["library", "caches"]), Safe, "System-wide caches",
        CACHE_WHY, CACHE_HOW).contents(),
    r(MAC, Abs(&["library"]), Keep, "Shared app data",
        "Support files for apps and macOS that are shared between all users.",
        "Remove an app the proper way and its files here usually go with it."),
    r(MAC, Abs(&["applications"]), Keep, "Installed apps",
        "Your installed apps.",
        "To remove an app you don't use, drag it from Applications to the Bin (or run its uninstaller if it came with one).").sticky(),
    r(MAC, Abs(&["private", "var", "vm"]), Keep, "Swap and sleep image",
        "macOS uses these files as overflow for memory and to save memory while the Mac sleeps.",
        "Leave them; they shrink again after a restart.").sticky(),
    r(MAC, Abs(&["private", "var", "folders"]), Keep, "System temporary files",
        "Temporary files and caches that macOS manages itself.",
        "Restart your Mac; macOS clears out what it no longer needs.").sticky(),
    r(MAC, Abs(&["private"]), Keep, "System files",
        "Part of macOS.",
        "Leave it alone.").sticky(),
    r(MAC, Abs(&["users", "*", "library", "caches"]), Safe, "App caches",
        CACHE_WHY, CACHE_HOW).contents(),
    r(MAC, Abs(&["users", "*", "library", "logs"]), Safe, "App logs",
        "Records of what apps did. Rarely needed by anyone.",
        "Safe to empty.").contents(),
    r(MAC, Abs(&["users", "*", "library", "developer", "xcode", "deriveddata"]), Safe, "Xcode build files",
        "Build output and indexes. Xcode makes them again the next time you build.",
        "Delete it, or in Xcode use Product > Clean Build Folder."),
    r(MAC, Abs(&["users", "*", "library", "developer", "xcode", "ios devicesupport"]), Safe, "iOS device support files",
        "Debugging files Xcode copies from each iPhone or iPad you connect. Old iOS versions are rarely needed.",
        "Delete the folders for iOS versions you no longer test on; Xcode copies them again if needed.").keep_self(),
    r(MAC, Abs(&["users", "*", "library", "developer", "xcode", "archives"]), Review, "Xcode archives",
        "Builds you archived for release. You may need them to read crash reports for those versions.",
        "Delete old ones from Xcode's Organizer window.").keep_self(),
    r(MAC, Abs(&["users", "*", "library", "developer", "coresimulator"]), Tool, "iOS simulators",
        "Simulated iPhones and iPads for app development, each with its own copy of iOS.",
        "Run `xcrun simctl delete unavailable` to remove simulators for SDKs you no longer have, or delete them in Xcode > Window > Devices and Simulators.").sticky(),
    r(MAC, Abs(&["users", "*", "library", "application support", "mobilesync", "backup"]), Review, "iPhone and iPad backups",
        "Full backups of your devices. An old one may be the only copy of some photos or messages.",
        "Open Finder, select your device, click Manage Backups and delete the ones you don't need.").sticky().hands_off(),
    r(MAC, Abs(&["users", "*", "library", "mail"]), Keep, "Your email",
        "Apple Mail keeps your messages and attachments here.",
        "Delete large old emails or attachments in Mail itself, then empty Mail's Bin.").sticky(),
    r(MAC, Abs(&["users", "*", "library", "mobile documents"]), Review, "iCloud Drive",
        "Files here sync with iCloud. Deleting them here deletes them from iCloud and your other devices.",
        "Turn on System Settings > Apple ID > iCloud > \"Optimise Mac Storage\" to keep big files online only.").sticky().keep_self(),
    r(MAC, Abs(&["users", "*", "library", "containers"]), Keep, "App data",
        "Data for sandboxed apps (most apps from the App Store).",
        "Remove the app to remove its data.").sticky(),
    r(MAC, Abs(&["users", "*", "library", "group containers"]), Keep, "Shared app data",
        "Data shared between apps from the same maker.",
        "Remove the apps to remove their data.").sticky(),
    r(MAC, Abs(&["users", "*", "library"]), Keep, "Your app data",
        "Settings and data for your apps. Deleting folders here can reset or break apps.",
        "Remove an app's folder here only after deleting the app. Caches are fine to clear; DiskSage marks the ones it recognises."),
    r(MAC, Abs(&["users", "*", ".trash"]), Tool, "Bin",
        "Things you deleted go here first and still take space until you empty it.",
        "Right-click the Bin in the Dock and choose Empty Bin. Check nothing in it is still wanted first.").sticky().hands_off(),
    r(MAC, Abs(&["users", "*", "pictures", "*.photoslibrary"]), Review, "Photos library",
        "Your Photos app library. It's a database: deleting things inside it from Finder can corrupt it.",
        "Delete photos and videos in the Photos app, then empty its Recently Deleted album. Turning on iCloud Photos with \"Optimise Mac Storage\" keeps full copies online only.").sticky().hands_off(),
    r(MAC, Tail(&["*.app"]), Keep, "An app",
        "This is an app; everything inside it belongs together.",
        "If you don't use the app, delete the whole app from Applications instead.").dir().sticky(),

    // ---------------------------------------------------------------- Linux
    r(LINUX, Abs(&["proc"]), Keep, "Not real files", "Windows into the running system, made up by the kernel. They take no disk space.", "Nothing to do.").sticky().hands_off(),
    r(LINUX, Abs(&["sys"]), Keep, "Not real files", "Windows into the running system, made up by the kernel. They take no disk space.", "Nothing to do.").sticky().hands_off(),
    r(LINUX, Abs(&["dev"]), Keep, "Devices", "Your hardware as files. They take no disk space.", "Nothing to do.").sticky().hands_off(),
    r(LINUX, Abs(&["run"]), Keep, "Runtime files", "Short-lived files for running services, kept in memory.", "Nothing to do; it's cleared on every restart.").sticky().hands_off(),
    r(LINUX, Abs(&["usr"]), Keep, "Installed software", "Programs and libraries installed by your package manager.", UNINSTALL_LINUX).sticky(),
    r(LINUX, Abs(&["bin"]), Keep, "System programs", "Core programs of your Linux system.", UNINSTALL_LINUX).sticky(),
    r(LINUX, Abs(&["sbin"]), Keep, "System programs", "Core programs of your Linux system.", UNINSTALL_LINUX).sticky(),
    r(LINUX, Abs(&["lib"]), Keep, "System libraries", "Code shared by the programs on your system.", UNINSTALL_LINUX).sticky(),
    r(LINUX, Abs(&["lib64"]), Keep, "System libraries", "Code shared by the programs on your system.", UNINSTALL_LINUX).sticky(),
    r(LINUX, Abs(&["etc"]), Keep, "System settings", "Configuration for your system and its services. Small, and important.", "Leave it alone.").sticky(),
    r(LINUX, Abs(&["boot"]), Keep, "Boot files", "The kernel and what your computer needs to start.",
        "Old kernels are removed by your package manager (on Ubuntu and Debian: `sudo apt autoremove`).").sticky(),
    r(LINUX, Abs(&["opt"]), Keep, "Add-on software", "Programs installed outside the package manager, often by their own installers.",
        "Uninstall them the way they were installed.").sticky(),
    r(LINUX, Abs(&["snap"]), Keep, "Snap apps", "Apps installed with Snap.",
        "Remove apps with `sudo snap remove name`. Keep fewer old versions with `sudo snap set system refresh.retain=2`.").sticky(),
    r(LINUX, Abs(&["var", "cache", "pacman", "pkg"]), Tool, "Pacman package cache",
        "Copies of every package version you've installed, kept so you can downgrade.",
        "`sudo paccache -rk1` (from pacman-contrib) keeps only the newest version of each package. `sudo pacman -Sc` also drops packages that aren't installed any more.").sticky(),
    r(LINUX, Abs(&["var", "cache", "apt"]), Tool, "APT package cache",
        "Downloaded packages that are already installed.",
        "`sudo apt clean`").sticky(),
    r(LINUX, Abs(&["var", "cache", "dnf"]), Tool, "DNF package cache",
        "Downloaded package data that DNF can fetch again.",
        "`sudo dnf clean all`").sticky(),
    r(LINUX, Abs(&["var", "cache", "yum"]), Tool, "YUM package cache",
        "Downloaded package data that YUM can fetch again.",
        "`sudo yum clean all`").sticky(),
    r(LINUX, Abs(&["var", "cache", "zypp"]), Tool, "Zypper package cache",
        "Downloaded package data that zypper can fetch again.",
        "`sudo zypper clean --all`").sticky(),
    r(LINUX, Abs(&["var", "log", "journal"]), Tool, "System journal",
        "Logs of everything your system has done. They're trimmed automatically, but the limit can be generous.",
        "`sudo journalctl --vacuum-size=200M` keeps the newest 200 MB.").sticky(),
    r(LINUX, Abs(&["var", "lib", "docker"]), Tool, "Docker data",
        "Docker's images, containers and volumes. Deleting files here by hand corrupts Docker.",
        "`docker system prune` removes stopped containers and unused data; add `-a` to also remove every image no container uses. Volumes are kept unless you add `--volumes`.").sticky(),
    r(LINUX, Abs(&["var", "lib", "containers"]), Tool, "Podman data",
        "Podman's images and containers.",
        "`podman system prune` (add `-a` for unused images).").sticky(),
    r(LINUX, Abs(&["var", "lib", "flatpak"]), Tool, "Flatpak apps",
        "Apps installed with Flatpak, plus the shared runtimes they need.",
        "`flatpak uninstall --unused` removes runtimes no app needs any more.").sticky(),
    r(LINUX, Abs(&["var", "lib", "snapd"]), Tool, "Snap packages",
        "Snap apps and their older versions.",
        "`sudo snap set system refresh.retain=2` keeps fewer old versions; remove apps with `sudo snap remove name`.").sticky(),
    r(LINUX, Abs(&["var", "lib", "libvirt", "images"]), Review, "Virtual machine disks",
        "Disks of your virtual machines.",
        "Delete a VM you no longer need in virt-manager (or `virsh undefine --remove-all-storage name`).").sticky().hands_off(),
    r(LINUX, Abs(&["var", "tmp"]), Safe, "Temporary files",
        "Temporary files that survive restarts. Programs should clean up after themselves but don't always.",
        "Empty what's old; anything still in use will be recreated.").contents(),
    r(LINUX, Abs(&["var"]), Keep, "System data",
        "Logs, caches, databases and other data your system and services keep.",
        "DiskSage marks the parts inside that can be cleaned."),
    r(LINUX, Abs(&["tmp"]), Safe, "Temporary files",
        "Short-lived files. Cleared on every restart on most systems.",
        "Restarting is the simplest way to empty it.").contents(),
    r(LINUX, Abs(&["swapfile"]), Keep, "Swap file", "Overflow for your RAM. In use while the system runs.", "Its size is set when it's made; leave it.").file(),
    r(LINUX, Abs(&["swap.img"]), Keep, "Swap file", "Overflow for your RAM. In use while the system runs.", "Its size is set when it's made; leave it.").file(),
    r(LINUX, Abs(&["lost+found"]), Keep, "Recovered file pieces", "Where the disk checker puts pieces of files it rescued.", "Usually empty. Look before deleting anything here.").sticky(),
    r(LINUX, Abs(&["home", "*", ".cache"]), Safe, "App caches", CACHE_WHY, CACHE_HOW).contents(),
    r(LINUX, Abs(&["root", ".cache"]), Safe, "App caches", CACHE_WHY, CACHE_HOW).contents(),
    r(LINUX, Abs(&["home", "*", ".local", "share", "trash"]), Tool, "Trash",
        "Things you deleted go here first and still take space until you empty it.",
        "Empty the Trash from your file manager. Check nothing in it is still wanted first.").sticky().hands_off(),
    r(LINUX, Abs(&["home", "*", ".local", "share", "flatpak"]), Tool, "Flatpak apps (just for you)",
        "Apps installed with Flatpak for your user only.",
        "`flatpak uninstall --user --unused` removes runtimes no app needs any more.").sticky(),
    r(LINUX, Abs(&["home", "*", ".var", "app"]), Keep, "Flatpak app data",
        "Settings and data for your Flatpak apps. Their caches are inside each app's `cache` folder.",
        "Uninstall an app with `flatpak uninstall --delete-data name` to remove its data too."),
    r(LINUX, Abs(&["home", "*", ".local", "share", "containers"]), Tool, "Podman data (rootless)",
        "Your Podman images and containers.",
        "`podman system prune` (add `-a` for unused images).").sticky(),

    // ---------------------------------------------------------------- Home folders (all systems)
    r(WM, Abs(&["users", "*", "downloads"]), Review, "Downloads",
        "Everything you've downloaded. It tends to collect old installers and zip files nobody needs.",
        "Sort by size or date and delete what you don't need. Installers can usually go once the program is installed.").keep_self(),
    r(LINUX, Abs(&["home", "*", "downloads"]), Review, "Downloads",
        "Everything you've downloaded. It tends to collect old installers and archives nobody needs.",
        "Sort by size or date and delete what you don't need.").keep_self(),
    r(WM, Abs(&["users", "*", "documents"]), Review, "Documents", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(WM, Abs(&["users", "*", "desktop"]), Review, "Desktop", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(WM, Abs(&["users", "*", "pictures"]), Review, "Pictures", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(WM, Abs(&["users", "*", "videos"]), Review, "Videos", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(WM, Abs(&["users", "*", "movies"]), Review, "Movies", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(WM, Abs(&["users", "*", "music"]), Review, "Music", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(LINUX, Abs(&["home", "*", "documents"]), Review, "Documents", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(LINUX, Abs(&["home", "*", "desktop"]), Review, "Desktop", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(LINUX, Abs(&["home", "*", "pictures"]), Review, "Pictures", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(LINUX, Abs(&["home", "*", "videos"]), Review, "Videos", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(LINUX, Abs(&["home", "*", "music"]), Review, "Music", YOUR_FILES, YOUR_FILES_HOW).keep_self(),
    r(ALL, Abs(&["users", "*", ".cache"]), Safe, "App caches", CACHE_WHY, CACHE_HOW).contents(),
    r(WM, Abs(&["users", "*", ".npm"]), Safe, "npm download cache",
        "Packages npm downloaded before. It fetches them again when a project needs them.",
        "`npm cache clean --force`, or delete the folder."),
    r(LINUX, Abs(&["home", "*", ".npm"]), Safe, "npm download cache",
        "Packages npm downloaded before. It fetches them again when a project needs them.",
        "`npm cache clean --force`, or delete the folder."),
    r(WM, Abs(&["users", "*", ".cargo", "registry"]), Safe, "Rust package downloads",
        "Source code of crates Cargo downloaded. It fetches them again when a project needs them.",
        "Delete the folder; Cargo downloads what it needs on the next build."),
    r(LINUX, Abs(&["home", "*", ".cargo", "registry"]), Safe, "Rust package downloads",
        "Source code of crates Cargo downloaded. It fetches them again when a project needs them.",
        "Delete the folder; Cargo downloads what it needs on the next build."),
    r(WM, Abs(&["users", "*", ".gradle", "caches"]), Safe, "Gradle download cache",
        "Libraries and build caches Gradle downloaded. It fetches them again when needed.",
        "Delete the folder while no Gradle build is running."),
    r(LINUX, Abs(&["home", "*", ".gradle", "caches"]), Safe, "Gradle download cache",
        "Libraries and build caches Gradle downloaded. It fetches them again when needed.",
        "Delete the folder while no Gradle build is running."),
    r(WM, Abs(&["users", "*", ".m2", "repository"]), Safe, "Maven download cache",
        "Libraries Maven downloaded. It fetches them again when needed.", "Delete the folder."),
    r(LINUX, Abs(&["home", "*", ".m2", "repository"]), Safe, "Maven download cache",
        "Libraries Maven downloaded. It fetches them again when needed.", "Delete the folder."),
    r(WM, Abs(&["users", "*", ".rustup", "toolchains"]), Review, "Rust toolchains",
        "Installed versions of the Rust compiler. Old nightly builds pile up here.",
        "`rustup toolchain list`, then `rustup toolchain uninstall name` for the ones you don't use.").hands_off(),
    r(LINUX, Abs(&["home", "*", ".rustup", "toolchains"]), Review, "Rust toolchains",
        "Installed versions of the Rust compiler. Old nightly builds pile up here.",
        "`rustup toolchain list`, then `rustup toolchain uninstall name` for the ones you don't use.").hands_off(),
    r(WM, Abs(&["users", "*", ".android", "avd"]), Review, "Android emulators",
        "Virtual Android phones for app development. Each one can take several GB.",
        "Delete unused ones in Android Studio's Device Manager.").hands_off(),
    r(LINUX, Abs(&["home", "*", ".android", "avd"]), Review, "Android emulators",
        "Virtual Android phones for app development. Each one can take several GB.",
        "Delete unused ones in Android Studio's Device Manager.").hands_off(),
    r(LINUX, Abs(&["home", "*", ".local", "opt"]), Keep, "Programs installed just for you",
        "Software unpacked into your home folder, outside the package manager.",
        "Remove a program the way it was installed.").sticky(),
    r(LINUX, Abs(&["home", "*", ".local", "lib"]), Keep, "Programs installed just for you",
        "Libraries and tools installed into your home folder (for example with `pip install --user`).",
        "Uninstall with the tool that installed them.").sticky(),
    r(LINUX, Abs(&["home", "*", ".local", "bin"]), Keep, "Programs installed just for you",
        "Commands installed into your home folder.",
        "Uninstall with the tool that installed them.").sticky(),
    r(LINUX, Abs(&["home", "*", ".local", "share"]), Keep, "App data",
        "Data your apps keep: game saves, mail, libraries, browser profiles and more.",
        "Only remove an app's folder here after uninstalling the app. Caches and the Trash inside are marked separately."),
    r(LINUX, Abs(&["home", "*", ".local", "state"]), Keep, "App state",
        "History and state your apps keep between runs.",
        "Leave it, or remove an uninstalled app's folder."),
    r(LINUX, Abs(&["home", "*", ".config"]), Keep, "App settings",
        "Your settings for every app. Small, and deleting it resets apps to their defaults.",
        "Leave it, or remove the folder of an app you've uninstalled."),
    r(LINUX, Abs(&["home", "*", ".wine"]), Review, "Wine (Windows programs)",
        "A pretend Windows drive with the Windows programs you've run through Wine.",
        "Uninstall programs with `wine uninstaller`, or delete the whole folder if you no longer use Wine (it starts fresh next time).").sticky().hands_off(),
    r(LINUX, Abs(&["home", "*", "android", "sdk"]), Review, "Android SDK",
        "Tools and emulator images for building Android apps. Old platforms and system images take a lot of space.",
        "Remove unused platforms and system images in Android Studio > Settings > Android SDK (SDK Manager).").sticky().hands_off(),
    r(MAC, Abs(&["users", "*", "library", "android", "sdk"]), Review, "Android SDK",
        "Tools and emulator images for building Android apps. Old platforms and system images take a lot of space.",
        "Remove unused platforms and system images in Android Studio > Settings > Android SDK (SDK Manager).").sticky().hands_off(),
    r(WIN, Abs(&["users", "*", "appdata", "local", "android", "sdk"]), Review, "Android SDK",
        "Tools and emulator images for building Android apps. Old platforms and system images take a lot of space.",
        "Remove unused platforms and system images in Android Studio > Settings > Android SDK (SDK Manager).").sticky().hands_off(),
    r(WIN, Abs(&["users", "*", "appdata", "roaming", "npm"]), Keep, "Globally installed npm tools",
        "Command-line tools installed with `npm install -g`. Deleting files here breaks those tools.",
        "Remove a tool with `npm uninstall -g name`.").sticky(),
    r(WM, Abs(&["users", "*", "go", "pkg", "mod"]), Tool, "Go module downloads", GO_WHY, GO_HOW).sticky(),
    r(LINUX, Abs(&["home", "*", "go", "pkg", "mod"]), Tool, "Go module downloads", GO_WHY, GO_HOW).sticky(),
    r(WM, Abs(&["users", "*", ".gradle", "wrapper", "dists"]), Safe, "Gradle versions",
        "Copies of Gradle itself, one per version your projects use. Downloaded again when needed.",
        "Delete the folder while no Gradle build is running."),
    r(LINUX, Abs(&["home", "*", ".gradle", "wrapper", "dists"]), Safe, "Gradle versions",
        "Copies of Gradle itself, one per version your projects use. Downloaded again when needed.",
        "Delete the folder while no Gradle build is running."),
    r(WM, Abs(&["users", "*", ".ollama", "models"]), Review, "Ollama AI models", OLLAMA_WHY, OLLAMA_HOW).sticky().hands_off(),
    r(LINUX, Abs(&["home", "*", ".ollama", "models"]), Review, "Ollama AI models", OLLAMA_WHY, OLLAMA_HOW).sticky().hands_off(),
    r(WM, Abs(&["users"]), Keep, "Everyone's home folders", HOMES_WHY, HOMES_HOW),
    r(LINUX, Abs(&["home"]), Keep, "Everyone's home folders", HOMES_WHY, HOMES_HOW),
    r(LINUX | MAC, Abs(&["nix"]), Tool, "Nix store",
        "Software installed with Nix, including older versions you could roll back to. Nothing here may be deleted by hand.",
        "`nix-collect-garbage -d` removes old versions and whatever nothing uses any more.").sticky(),
    r(LINUX, Tail(&[".trash-*"]), Tool, "Trash on this drive",
        "Things you deleted from this drive go here first and still take space until you empty the Trash.",
        "Empty the Trash from your file manager while the drive is connected. Check nothing in it is still wanted first.").dir().sticky().hands_off(),
    r(MAC, Tail(&[".trashes"]), Tool, "Bin on this drive",
        "Things you deleted from this drive go here first and still take space until you empty the Bin.",
        "Empty the Bin while the drive is connected. Check nothing in it is still wanted first.").dir().sticky().hands_off(),
    r(WM, Abs(&["users", "*"]), Review, "A user's home folder",
        "Everything here belongs to you (or someone else who uses this computer). Only they can say what's still needed.",
        "Open it and look at the biggest folders first; DiskSage explains the ones it recognises.").keep_self(),
    r(LINUX, Abs(&["home", "*"]), Review, "A user's home folder",
        "Everything here belongs to you (or someone else who uses this computer). Only they can say what's still needed.",
        "Open it and look at the biggest folders first; DiskSage explains the ones it recognises.").keep_self(),
    r(LINUX, Abs(&["root"]), Review, "The administrator's home folder",
        "Files belonging to the root (administrator) account.",
        "Look inside before deleting anything.").keep_self(),

    // ---------------------------------------------------------------- Anywhere
    r(ALL, Tail(&["steamapps", "common"]), Review, "Installed Steam games",
        "Your installed games. Deleting a game's folder here confuses Steam.",
        "Uninstall games you don't play from Steam: right-click the game > Manage > Uninstall. You can download them again any time.").sticky().hands_off().anywhere(),
    r(ALL, Tail(&["steamapps", "shadercache"]), Safe, "Steam shader cache",
        "Graphics code compiled for your GPU. Steam and the games rebuild it.",
        "Empty the folder; the first launch of each game may stutter briefly while it rebuilds.").contents().anywhere(),
    r(ALL, Tail(&["steamapps", "downloading"]), Review, "Unfinished Steam downloads",
        "Partly downloaded games or updates.",
        "Cancel or finish the downloads in Steam.").hands_off().anywhere(),
    r(ALL, Tail(&["steamapps"]), Review, "Steam library",
        "Games, downloads and data Steam manages.",
        "Manage games from inside Steam.").sticky().hands_off().anywhere(),
    r(ALL, Tail(&[".git"]), Review, "Git history",
        "The full history of a project. Deleting it keeps the current files but loses every earlier version.",
        "If the history is also on GitHub or another server, `git gc` can shrink it. Don't delete it unless you're sure.").dir().sticky().hands_off(),
    r(ALL, Tail(&["lib", "node_modules"]), Keep, "Globally installed npm tools",
        "Command-line tools installed with `npm install -g`. Deleting files here breaks those tools.",
        "Remove a tool with `npm uninstall -g name`.").dir().sticky(),
    r(ALL, Tail(&["node_modules"]), Safe, "Node.js packages",
        "Packages downloaded for a JavaScript project. Nothing is lost: `npm install` downloads them again.",
        "Delete it from projects you aren't working on right now.").next_to("package.json"),
    r(ALL, Tail(&["target"]), Safe, "Rust build output",
        "Everything Cargo built for this project. It's made again on the next build.",
        "`cargo clean` in the project, or delete the folder.").next_to("cargo.toml"),
    r(ALL, Tail(&["build"]), Safe, "Gradle build output",
        "What Gradle built for this project. It's made again on the next build.",
        "`./gradlew clean`, or delete the folder.").next_to("build.gradle"),
    r(ALL, Tail(&["build"]), Safe, "Gradle build output",
        "What Gradle built for this project. It's made again on the next build.",
        "`./gradlew clean`, or delete the folder.").next_to("build.gradle.kts"),
    r(ALL, Tail(&[".gradle"]), Safe, "Gradle project cache",
        "Gradle's working files for this project. Made again on the next build.",
        "Delete it while no build is running.").next_to("settings.gradle"),
    r(ALL, Tail(&[".gradle"]), Safe, "Gradle project cache",
        "Gradle's working files for this project. Made again on the next build.",
        "Delete it while no build is running.").next_to("settings.gradle.kts"),
    r(ALL, Tail(&["__pycache__"]), Safe, "Python bytecode cache",
        "Compiled copies of Python files. Python makes them again when it runs.",
        "Delete it.").dir().ok_in_app_data(),
    r(ALL, Tail(&["site-packages"]), Keep, "Installed Python packages",
        "Packages a Python installation or environment needs to run. Deleting folders here breaks it.",
        "Remove a package with `pip uninstall name`, or delete the whole environment if you no longer use it.").dir().sticky(),
    r(LINUX, Tail(&["dist-packages"]), Keep, "Installed Python packages",
        "Packages a Python installation needs to run. Deleting folders here breaks it.",
        "Remove a package with your package manager or `pip uninstall name`.").dir().sticky(),
    r(ALL, Tail(&[".venv"]), Review, "Python virtual environment",
        "Packages installed for one Python project. It can be rebuilt from the project's requirements.",
        "Delete it from projects you aren't using; recreate it with `python -m venv .venv` and reinstall the requirements.").dir(),
    r(ALL, Tail(&[".next"]), Safe, "Next.js build output", "Build output for a web project, made again on the next build.", "Delete it.").next_to("package.json"),
    r(ALL, Tail(&["code cache"]), Safe, "Browser or app code cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["gpucache"]), Safe, "Graphics cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["shadercache"]), Safe, "Shader cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["grshadercache"]), Safe, "Shader cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["dawncache"]), Safe, "Graphics cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["dxcache"]), Safe, "Shader cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["glcache"]), Safe, "Shader cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["cache_data"]), Safe, "Browser cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["cache2"]), Safe, "Browser cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["cache"]), Safe, "Cache", CACHE_WHY, CACHE_HOW).app_cache(),
    r(ALL, Tail(&["caches"]), Safe, "Caches", CACHE_WHY, CACHE_HOW).app_cache(),
    r(WIN, Tail(&["ext4.vhdx"]), Review, "WSL Linux disk",
        "A whole Linux system for WSL lives in this one file. Deleting it deletes that Linux install and everything in it.",
        "Remove a distro you don't use with `wsl --unregister name`. The file doesn't shrink when you delete files inside Linux; `wsl --manage name --set-sparse true` lets it give space back.").file().hands_off(),
    r(ALL, Ext(&["vdi", "vmdk", "vhd", "vhdx", "qcow2", "hdd"]), Review, "Virtual machine disk",
        "A whole virtual computer is stored in this file. Deleting it deletes that virtual machine.",
        "Remove the virtual machine in its own program (VirtualBox, VMware, Hyper-V, virt-manager) if you don't need it.").file().hands_off(),
    r(ALL, Ext(&["iso", "img", "dmg"]), Review, "Disc image",
        "A copy of a CD, DVD or installer. Usually needed only once, to install something.",
        "If you've already installed what's on it (or can download it again), you can delete it.").file(),
    r(ALL, Ext(&["exe", "msi", "msix", "pkg", "deb", "rpm", "appimage"]), Review, "Program or installer",
        "Either a program or an installer for one. Installers aren't needed once the program is installed.",
        "If it's an installer you already ran (often in Downloads), it can go. If unsure, leave it.").file(),
    r(ALL, Ext(&["zip", "7z", "rar", "tar", "gz", "tgz", "xz", "zst", "bz2"]), Review, "Archive",
        "A compressed bundle of files.",
        "If you've already unpacked it and don't need a copy to send on, the archive can go.").file(),
    r(ALL, Ext(&["mp4", "mkv", "mov", "avi", "wmv", "m4v", "webm"]), Review, "Video",
        "Videos are often the biggest files on a computer.",
        "Keep the ones you want, maybe on an external drive or cloud storage, and delete the rest.").file(),
    r(WIN, Ext(&["pst"]), Keep, "Outlook data file",
        "An Outlook mailbox or archive: your email. It may be the only copy.",
        "Clean it up in Outlook (delete old mail, then File > Tools > Mailbox Cleanup). Don't delete the file.").file(),
    r(WIN, Ext(&["ost"]), Tool, "Outlook offline cache",
        "Outlook's local copy of a mailbox that lives on a server. It downloads again if removed.",
        "In Outlook, lower Account Settings > \"Download email for the past\" to keep less offline.").file(),
    r(ALL, Ext(&["dmp", "mdmp", "hdmp"]), Safe, "Crash dump",
        "Saved when a program crashed, for troubleshooting. Not needed to run anything.",
        "Delete it unless you're investigating that crash.").file().ok_in_app_data(),
    r(ALL, Ext(&["tmp", "temp"]), Safe, "Temporary file",
        "A short-lived working file a program forgot to clean up.",
        "Delete it if no program has it open.").file(),
    r(ALL, Ext(&["log"]), Safe, "Log file",
        "A record of what a program did. Rarely needed unless you're troubleshooting.",
        "Delete it if the program isn't running; it starts a new one.").file(),
    r(ALL, Ext(&["bak", "old"]), Review, "Backup copy",
        "An older copy kept by a program or by hand.",
        "Check you have the current version, then it can usually go.").file(),
];

pub fn rule(id: RuleId) -> &'static Rule {
    &RULES[id as usize]
}

pub const UNKNOWN_WHY: &str = "DiskSage doesn't recognise this. If you don't know what it is, don't delete it: search the web for its name first.";
pub const UNKNOWN_HOW: &str = "If it belongs to a program, uninstalling that program is the clean way to remove it.";

pub fn current_os() -> u8 {
    if cfg!(windows) {
        WIN
    } else if cfg!(target_os = "macos") {
        MAC
    } else {
        LINUX
    }
}

/// The lowercase names in `path`, without the drive or root.
pub fn components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            Component::ParentDir => Some("..".into()),
            _ => None,
        })
        .collect()
}

/// Like [`components`], but a Windows path is understood on any system (for the demo).
pub fn components_os(path: &Path, os: u8) -> Vec<String> {
    let s = path.to_string_lossy();
    if os == WIN && !cfg!(windows) {
        return s.split(['\\', '/']).filter(|c| !c.is_empty() && !c.ends_with(':')).map(str::to_lowercase).collect();
    }
    components(path)
}

/// `*` alone matches any name; `*.app` and `onedrive*` match a suffix or prefix.
fn glob(pat: &str, s: &str) -> bool {
    if pat == "*" {
        true
    } else if let Some(suffix) = pat.strip_prefix('*') {
        s.ends_with(suffix)
    } else if let Some(prefix) = pat.strip_suffix('*') {
        s.starts_with(prefix)
    } else {
        pat == s
    }
}

fn ends_with(comps: &[String], pat: &[&str]) -> bool {
    comps.len() >= pat.len() && comps[comps.len() - pat.len()..].iter().zip(pat).all(|(c, p)| glob(p, c))
}

/// What the folders above an item say about it.
#[derive(Clone, Copy, Default)]
pub struct Above {
    /// The rule it would inherit.
    pub rule: Option<RuleId>,
    /// One of them has a sticky rule, which switches off the generic rules.
    pub sticky: bool,
}

impl Above {
    /// What applies to things inside a folder whose own rule is `own`.
    pub fn enter(self, own: Option<RuleId>) -> Above {
        Above { rule: own.or(self.rule), sticky: self.sticky || own.is_some_and(|id| rule(id).sticky) }
    }
}

/// Fedora's atomic desktops (Silverblue, Bazzite) keep `/home` at `/var/home`.
fn usual_place(comps: &[String], os: u8) -> &[String] {
    if os == LINUX && comps.len() > 1 && comps[0] == "var" && comps[1] == "home" { &comps[1..] } else { comps }
}

/// The top of another drive, mounted below a system folder. What's on it has nothing to do with
/// that folder: a USB disk under `/run/media` isn't "runtime files".
fn is_drive_top(comps: &[String], os: u8) -> bool {
    os == LINUX && matches!(comps, [a, b, _, _] if a == "run" && b == "media")
        || os == LINUX && matches!(comps, [a, b, _] if a == "var" && b == "mnt")
}

/// The folder directly inside a home folder that holds this item, such as `.config` or `appdata`.
fn home_child(comps: &[String]) -> Option<&str> {
    let i = match comps.first()?.as_str() {
        "users" | "home" => 2,
        "root" => 1,
        _ => return None,
    };
    // The item itself doesn't count.
    (i + 1 < comps.len()).then(|| comps[i].as_str())
}

/// Whether a rule that goes by name or file type may apply here.
fn generic_applies(r: &Rule, comps: &[String], above: Above) -> bool {
    let level = above.rule.map(|id| rule(id).level);
    if r.anywhere {
        // Not in the Trash, though: a library in there is just something thrown away.
        return !matches!(level, Some(Safe | Tool));
    }
    if above.sticky && (r.level != Keep || matches!(r.pat, Ext(_))) {
        return false;
    }
    let hidden = home_child(comps).is_some_and(|c| c.starts_with('.'));
    if r.needs_app_data {
        // Not every hidden folder: tools like rbenv and people's dotfiles keep code in theirs.
        const APP_DATA: [&str; 10] =
            ["appdata", "library", ".config", ".local", ".var", ".mozilla", ".thunderbird", ".librewolf", ".steam", ".minecraft"];
        // Add-ons and packages are programs: a folder called "cache" in one can be its code.
        const CODE: [&str; 5] = ["extensions", "node_modules", "gems", "vendor", "src"];
        if !home_child(comps).is_some_and(|c| APP_DATA.contains(&c)) || comps.iter().any(|c| CODE.contains(&c.as_str())) {
            return false;
        }
    }
    // Project folders with build output don't live in hidden folders; installed add-ons do.
    if r.sibling.is_some() && hidden {
        return false;
    }
    match level {
        // Inside a temporary or cache folder everything is safe: a zip in Temp is still temp.
        Some(Safe) => false,
        // A file type alone never makes a program's data deletable.
        Some(Keep | Tool) => r.act == Act::None || r.ok_in_app_data,
        _ => true,
    }
}

/// LevelDB, inside most browsers and Electron apps, keeps its newest data in files like
/// `000003.log`. Those are a database, not a log.
fn is_database_log(stem: &str, ext: &str) -> bool {
    ext == "log" && stem.bytes().all(|b| b.is_ascii_digit())
}

/// The rule for the item at `comps` (lowercase, its own name last), if one matches it directly.
pub fn match_node_os(comps: &[String], is_dir: bool, above: Above, has_sibling: &dyn Fn(&str) -> bool, os: u8) -> Option<RuleId> {
    let comps = usual_place(comps, os);
    let name = comps.last()?;
    let ext = if is_dir { None } else { name.rsplit_once('.').filter(|(stem, e)| !stem.is_empty() && !is_database_log(stem, e)).map(|(_, e)| e) };
    RULES
        .iter()
        .position(|r| {
            if r.os & os == 0 {
                return false;
            }
            match r.target {
                Target::Dir if !is_dir => return false,
                Target::File if is_dir => return false,
                _ => {}
            }
            let hit = match r.pat {
                Abs(p) => p.len() == comps.len() && ends_with(comps, p),
                Tail(p) => ends_with(comps, p),
                Ext(exts) => ext.is_some_and(|e| exts.contains(&e)),
            };
            hit && (!r.is_generic() || generic_applies(r, comps, above)) && r.sibling.is_none_or(has_sibling)
        })
        .map(|i| i as RuleId)
}

/// Goes one step down, to the item at `comps`: what applies there, and whether a rule of its own did.
pub fn step(comps: &[String], is_dir: bool, above: Above, has_sibling: &dyn Fn(&str) -> bool, os: u8) -> (Above, bool) {
    let above = if is_drive_top(comps, os) { Above::default() } else { above };
    let own = match_node_os(comps, is_dir, above, has_sibling, os);
    (above.enter(own), own.is_some())
}

/// Advice for a whole path, as if every folder on the way had been scanned: what applies to it and
/// to things inside it, and whether a rule matched the last name itself.
pub fn match_path_os(comps: &[String], is_dir: bool, os: u8) -> (Above, bool) {
    let mut above = Above::default();
    let mut own = false;
    for depth in 1..=comps.len() {
        (above, own) = step(&comps[..depth], depth < comps.len() || is_dir, above, &|_| false, os);
    }
    (above, own)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comps(p: &str) -> Vec<String> {
        p.split(['/', '\\']).filter(|s| !s.is_empty() && !s.ends_with(':')).map(str::to_lowercase).collect()
    }

    fn title(p: &str, dir: bool, os: u8) -> Option<&'static str> {
        match_path_os(&comps(p), dir, os).0.rule.map(|id| rule(id).title)
    }

    fn level(p: &str, dir: bool, os: u8) -> Level {
        match_path_os(&comps(p), dir, os).0.rule.map_or(Unknown, |id| rule(id).level)
    }

    #[test]
    fn windows_system_folders() {
        assert_eq!(level(r"C:\Windows", true, WIN), Keep);
        assert_eq!(level(r"C:\Windows\System32\drivers", true, WIN), Keep);
        assert_eq!(title(r"C:\Windows\Temp", true, WIN), Some("Windows temporary files"));
        assert_eq!(level(r"C:\Windows\Temp\setup.log", false, WIN), Safe);
        assert_eq!(level(r"C:\Windows\WinSxS", true, WIN), Tool);
        assert_eq!(level(r"C:\Windows\Installer\abc.msi", false, WIN), Keep, "the installer cache must never look deletable");
        assert_eq!(level(r"D:\pagefile.sys", false, WIN), Keep);
        assert_eq!(level(r"C:\hiberfil.sys", false, WIN), Tool);
        assert_eq!(level(r"C:\$Recycle.Bin", true, WIN), Tool);
    }

    #[test]
    fn sticky_folders_block_generic_rules() {
        // node_modules inside an installed program is part of that program.
        let has_pkg = |s: &str| s == "package.json";
        let c = comps(r"C:\Program Files\Some App\resources\node_modules");
        let (above, _) = match_path_os(&c[..c.len() - 1], true, WIN);
        assert_eq!(rule(above.rule.unwrap()).level, Keep);
        assert!(above.sticky);
        assert_eq!(match_node_os(&c, true, above, &has_pkg, WIN), None);
        assert_eq!(level(r"C:\Program Files\App\big.iso", false, WIN), Keep);
        assert_eq!(level(r"C:\Program Files\App\Cache", true, WIN), Keep);
        // Outside, the same names are fine.
        let c = comps("/home/ann/code/site/node_modules");
        assert_eq!(match_node_os(&c, true, Above::default(), &has_pkg, LINUX).map(|id| rule(id).level), Some(Safe));
        assert_eq!(match_node_os(&c, true, Above::default(), &|_| false, LINUX), None, "needs package.json beside it");
        // A globally installed npm tool is a program, even with package.json beside it.
        assert_eq!(level("/usr/local/lib/node_modules/cf/node_modules", true, LINUX), Keep);
        assert_eq!(level("/home/a/.local/opt/node/lib/node_modules/cf/node_modules", true, LINUX), Keep);
        let c = comps("/home/a/.nvm/versions/node/v24/lib/node_modules/cf/node_modules");
        let (above, _) = match_path_os(&c[..c.len() - 1], true, LINUX);
        assert_eq!(rule(above.rule.unwrap()).level, Keep);
        assert_eq!(match_node_os(&c, true, above, &has_pkg, LINUX), None);
        // So are an editor add-on's packages and an app unpacked into app data.
        for (p, os) in
            [(r"C:\Users\a\AppData\Local\slack\app-4\resources\app\node_modules", WIN), ("/home/a/.vscode/extensions/x/node_modules", LINUX)]
        {
            let c = comps(p);
            let (above, _) = match_path_os(&c[..c.len() - 1], true, os);
            assert_eq!(match_node_os(&c, true, above, &has_pkg, os), None, "{p}");
        }
    }

    #[test]
    fn app_data_is_not_deletable_by_file_type() {
        // LevelDB's live data, as used by Chrome, Discord, Slack and VS Code.
        assert_eq!(level(r"C:\Users\a\AppData\Roaming\discord\Local Storage\leveldb\000003.log", false, WIN), Keep);
        assert_eq!(level("/home/a/projects/db/000003.log", false, LINUX), Review);
        assert_eq!(level("/home/a/projects/build.log", false, LINUX), Safe);
        // Windows' own databases log like this.
        assert_eq!(level(r"C:\Users\a\AppData\Local\Microsoft\Windows\WebCache\V01.log", false, WIN), Keep);
        assert_eq!(level("/var/lib/mysql/redo.log", false, LINUX), Keep);
        assert_eq!(level("/home/a/.local/share/game/data.zip", false, LINUX), Keep);
        // Advice that offers no deletion still gets through, and so do crash dumps.
        assert_eq!(title("/home/a/.local/share/gnome-boxes/images/win.qcow2", false, LINUX), Some("Virtual machine disk"));
        assert_eq!(level(r"C:\Users\a\AppData\Local\Game\crash.dmp", false, WIN), Safe);
    }

    #[test]
    fn a_folder_called_cache_is_only_safe_in_app_data() {
        assert_eq!(level("/home/a/.config/Code/Cache", true, LINUX), Safe);
        assert_eq!(level("/home/a/.mozilla/firefox/x.default/cache2", true, LINUX), Safe);
        assert_eq!(level("/Users/a/Library/Application Support/Slack/Cache", true, MAC), Safe);
        assert_eq!(level("/home/a/src/linux/drivers/cache", true, LINUX), Review, "source code");
        assert_eq!(level(r"D:\work\shop\src\cache", true, WIN), Unknown);
        assert_eq!(level("/var/cache", true, LINUX), Keep);
        assert_eq!(level("/home/a/.vscode/extensions/x/out/cache", true, LINUX), Review, "an add-on's code");
        assert_eq!(level("/home/a/.rbenv/versions/3/lib/ruby/gems/3/gems/activesupport-7/lib/active_support/cache", true, LINUX), Review);
        assert_eq!(level("/home/a/.dotfiles/src/cache", true, LINUX), Review);
        assert_eq!(level("/home/a/.pyenv/versions/3/lib/python3/site-packages/pip/_vendor/cachecontrol/caches", true, LINUX), Keep);
    }

    #[test]
    fn steam_games_are_recognised_everywhere() {
        for (p, os) in
            [(r"C:\Program Files (x86)\Steam\steamapps", WIN), (r"D:\SteamLibrary\steamapps", WIN), ("/home/a/.local/share/Steam/steamapps", LINUX)]
        {
            assert_eq!(title(p, true, os), Some("Steam library"), "{p}");
            assert_eq!(title(&format!("{p}/common/Game/data.zip"), false, os), Some("Installed Steam games"), "{p}");
            assert_eq!(title(&format!("{p}/shadercache"), true, os), Some("Steam shader cache"), "{p}");
        }
    }

    #[test]
    fn steam_games_in_the_trash_are_just_trash() {
        assert_eq!(title("/home/a/.local/share/Trash/files/SteamLibrary/steamapps/shadercache", true, LINUX), Some("Trash"));
    }

    #[test]
    fn a_usb_disk_is_not_part_of_the_system() {
        assert_eq!(level("/run/media/sam/USB", true, LINUX), Unknown);
        assert_eq!(title("/run/media/sam/USB/film.mkv", false, LINUX), Some("Video"));
        assert_eq!(level("/var/mnt/data/stuff", true, LINUX), Unknown);
        assert_eq!(level("/run/user/1000", true, LINUX), Keep);
        assert_eq!(level("/run/media", true, LINUX), Keep);
    }

    #[test]
    fn home_folders_are_protected_as_a_whole() {
        assert_eq!(level(r"C:\Users", true, WIN), Keep);
        assert_eq!(level("/home", true, LINUX), Keep);
        assert_eq!(title("/home/a", true, LINUX), Some("A user's home folder"));
        // Bazzite and Silverblue.
        assert_eq!(title("/var/home/a/Downloads", true, LINUX), Some("Downloads"));
        assert_eq!(level("/var/home/a/.cache/x", true, LINUX), Safe);
        assert_eq!(level("/var/home", true, LINUX), Keep);
    }

    #[test]
    fn scanning_inside_a_cache_agrees_with_scanning_above_it() {
        assert_eq!(level("/home/a/.cache/pkg/thing.zip", false, LINUX), Safe);
    }

    #[test]
    fn user_folders_any_name() {
        assert_eq!(title(r"C:\Users\Sam\AppData\Local\Temp", true, WIN), Some("Your temporary files"));
        assert_eq!(level(r"C:\Users\Sam\AppData\Roaming\Thing", true, WIN), Keep);
        assert_eq!(level(r"C:\Users\Sam\AppData\Local\Google\Chrome\User Data\Default\Cache", true, WIN), Safe);
        assert_eq!(title(r"C:\Users\Sam\Downloads", true, WIN), Some("Downloads"));
        assert_eq!(title(r"C:\Users\Sam\OneDrive - Contoso", true, WIN), Some("OneDrive"));
        assert_eq!(title("/Users/sam/Library/Caches", true, MAC), Some("App caches"));
        assert_eq!(title("/home/sam/.cache", true, LINUX), Some("App caches"));
        assert_eq!(level("/home/sam/.cache/thumbnails/x.png", false, LINUX), Safe);
        assert_eq!(level("/home/sam/Documents/report.odt", false, LINUX), Review);
    }

    #[test]
    fn rules_only_apply_on_their_own_system() {
        assert_eq!(level("/usr/lib", true, LINUX), Keep);
        assert_eq!(level("/usr/lib", true, WIN), Unknown);
        assert_eq!(level(r"C:\Windows", true, LINUX), Unknown);
        assert_eq!(level("/Applications/Foo.app/Contents", true, MAC), Keep);
    }

    #[test]
    fn package_caches_need_their_tool() {
        assert_eq!(title("/var/cache/pacman/pkg", true, LINUX), Some("Pacman package cache"));
        assert_eq!(level("/var/cache/pacman/pkg/foo.pkg.tar.zst", false, LINUX), Tool, "sticky: not 'Archive'");
        assert_eq!(level("/var/lib/docker/overlay2", true, LINUX), Tool);
    }

    #[test]
    fn file_types() {
        assert_eq!(title("/home/a/Downloads/ubuntu.iso", false, LINUX), Some("Disc image"));
        assert_eq!(title("/home/a/vm/win.qcow2", false, LINUX), Some("Virtual machine disk"));
        assert_eq!(title("/swap.img", false, LINUX), Some("Swap file"), "the swap file is not a disc image");
        assert_eq!(title(r"C:\Users\a\Documents\Outlook Files\archive.pst", false, WIN), Some("Outlook data file"));
        // A folder named like a file type is still a folder.
        assert_eq!(title("/home/a/stuff.zip", true, LINUX), Some("A user's home folder"));
    }

    #[test]
    fn every_rule_is_lowercase_and_written() {
        for r in RULES {
            let pats: &[&str] = match r.pat {
                Abs(p) | Tail(p) | Ext(p) => p,
            };
            for p in pats {
                assert_eq!(*p, p.to_lowercase(), "{}", r.title);
            }
            assert!(!r.why.is_empty() && !r.how.is_empty(), "{}", r.title);
            if let Some(s) = r.sibling {
                assert_eq!(s, s.to_lowercase());
            }
        }
        assert!(RULES.len() < RuleId::MAX as usize);
    }
}
