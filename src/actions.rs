//! What DiskSage lets you do with an item, and doing it. Nothing is ever deleted outright: items
//! go to the Recycle Bin / Trash, so a mistake can be undone.

use crate::advice::{self, Act, Level};
use crate::disks;
use crate::tree::{Kind, Node};
use std::path::{Path, PathBuf};

/// "Recycle Bin" on Windows, "Bin" on macOS, "Trash" elsewhere.
pub fn bin_name(os: u8) -> &'static str {
    match os {
        advice::WIN => "Recycle Bin",
        advice::MAC => "Bin",
        _ => "Trash",
    }
}

pub enum Allowed {
    /// Allowed. `check` asks the user to tick "I've checked" first (their own or unknown files).
    Yes {
        act: Act,
        check: bool,
    },
    No(&'static str),
}

/// What the app offers for `node`. `is_root` is the scanned folder itself, which can be emptied
/// but not removed (the view would have nothing left to show).
pub fn allowed(node: &Node, is_root: bool) -> Allowed {
    match node.kind {
        Kind::Skipped => return Allowed::No("This is a link or another drive; DiskSage didn't look inside it."),
        Kind::Unreadable => return Allowed::No("DiskSage couldn't open this folder, so it doesn't know what's inside."),
        _ => {}
    }
    if node.holds_protected && !is_root {
        return Allowed::No(
            "Something inside is needed by your system or a program, or needs its own tool. Open this folder and remove what you don't need instead.",
        );
    }
    // In a cache nothing needs protecting; anywhere else there's no telling what wasn't seen.
    if node.incomplete && !is_root && node.level() != Level::Safe {
        return Allowed::No(
            "The scan was stopped before it got through this folder, so DiskSage doesn't know everything that's inside. Scan again to delete it.",
        );
    }
    let Some(id) = node.rule else {
        if is_root {
            return Allowed::No("This is the folder you scanned. Open it and remove what's inside instead.");
        }
        return Allowed::Yes { act: Act::Trash, check: true };
    };
    let rule = advice::rule(id);
    if is_root && rule.level != Level::Safe {
        // Emptying a whole scanned folder is only offered for temporary and cache folders.
        return Allowed::No("This is the folder you scanned. Open it and remove what's inside instead.");
    }
    let act = if node.own_rule {
        rule.act
    } else if rule.children_ok {
        Act::Trash
    } else {
        Act::None
    };
    let act = match act {
        Act::Trash if is_root => Act::Contents,
        Act::Contents if !node.is_dir() => Act::Trash,
        a => a,
    };
    match act {
        Act::None => Allowed::No(match rule.level {
            Level::Keep => "DiskSage won't delete this: your system or a program needs it.",
            Level::Tool => "Deleting this by hand can cause problems. Use the way described above instead.",
            _ => "This folder itself should stay. You can remove things inside it.",
        }),
        _ if is_root && node.children.is_empty() => Allowed::No("This folder is already empty."),
        act => Allowed::Yes { act, check: rule.level != Level::Safe },
    }
}

/// Advanced mode: what "Delete anyway" does for an item that `allowed` refuses, or `None` when even
/// that isn't offered. Links and other drives stay out: DiskSage never looked inside them, and moving
/// a mount point to the bin could take a whole drive with it. The scanned folder itself can only be
/// emptied, as the view needs something to show.
pub fn forced(node: &Node, is_root: bool) -> Option<Act> {
    match node.kind {
        Kind::Skipped => None,
        _ if is_root => (node.is_dir() && !node.children.is_empty()).then_some(Act::Contents),
        _ => Some(Act::Trash),
    }
}

/// Result of moving one item to the bin.
pub struct Outcome {
    pub tree_path: Vec<u32>,
    pub bytes: u64,
    /// It no longer existed, so nothing was moved.
    pub gone: bool,
    pub error: Option<String>,
}

/// Moves each `(tree path, file path, size)` to the bin, one at a time so that one locked file
/// doesn't stop the rest. Runs on its own thread; poll the returned slot.
pub fn trash_items(items: Vec<(Vec<u32>, PathBuf, u64)>) -> std::sync::Arc<std::sync::Mutex<Option<Vec<Outcome>>>> {
    let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let s = slot.clone();
    std::thread::Builder::new()
        .name("trash".into())
        .spawn(move || {
            let mounts = disks::mount_points();
            let out = items
                .into_iter()
                .map(|(tree_path, path, bytes)| match trash_one(&path, &mounts) {
                    Ok(true) => Outcome { tree_path, bytes, gone: false, error: None },
                    // As temporary files often are.
                    Ok(false) => Outcome { tree_path, bytes: 0, gone: true, error: None },
                    Err(e) => Outcome { tree_path, bytes, gone: false, error: Some(e) },
                })
                .collect();
            *s.lock().unwrap() = Some(out);
        })
        .expect("trash thread");
    slot
}

/// Moves one item to the bin. `Ok(false)` means it was already gone.
fn trash_one(path: &Path, mounts: &std::io::Result<Vec<PathBuf>>) -> Result<bool, String> {
    let path = real_name(path)?;
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
        Ok(_) => {}
    }
    // Checked now rather than during the scan: a drive may have been mounted since. Moving the
    // folder would take the drive's files along, and emptying the bin would then delete them.
    let mounts = mounts.as_ref().map_err(|e| format!("couldn't check for drives mounted inside: {e}"))?;
    if let Some(m) = mount_inside(&path, mounts) {
        return Err(format!("another drive is mounted at {}", m.display()));
    }
    #[cfg(windows)]
    if let Some(m) = disks::volume_inside(&path) {
        return Err(format!("another drive is mounted at {}", m.display()));
    }
    trash::delete(&path).map(|()| true).map_err(|e| plain(&e))
}

/// The reason without the wrapping meant for programmers.
fn plain(e: &trash::Error) -> String {
    match e {
        trash::Error::Os { description, .. } | trash::Error::Unknown { description } => {
            description.strip_prefix("windows error: ").unwrap_or(description).to_string()
        }
        _ => e.to_string(),
    }
}

/// The first mount point at `path` or anywhere below it. A link is never followed.
fn mount_inside<'a>(path: &Path, mounts: &'a [PathBuf]) -> Option<&'a Path> {
    let real = match (path.parent().and_then(|p| p.canonicalize().ok()), path.file_name()) {
        (Some(parent), Some(name)) => parent.join(name),
        _ => path.to_path_buf(),
    };
    mounts.iter().map(PathBuf::as_path).find(|m| m.starts_with(&real))
}

/// Names that aren't valid Unicode are shown with a replacement character. Finds the file such a
/// name stands for, and refuses when it could be more than one.
fn real_name(path: &Path) -> Result<PathBuf, String> {
    const REPLACED: char = char::REPLACEMENT_CHARACTER;
    if !path.to_string_lossy().contains(REPLACED) {
        return Ok(path.to_path_buf());
    }
    let mut out = PathBuf::new();
    for c in path.components() {
        let shown = c.as_os_str().to_string_lossy();
        if !shown.contains(REPLACED) {
            out.push(c);
            continue;
        }
        let entries = std::fs::read_dir(&out).map_err(|e| e.to_string())?;
        let mut matching = entries.flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy() == shown);
        match (matching.next(), matching.next()) {
            (Some(name), None) => out.push(name),
            _ => return Err(format!("the name \u{201c}{shown}\u{201d} has unusual characters, so DiskSage can't tell which item it is")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: Kind, rule: Option<&str>, own: bool) -> Node {
        let rule = rule.map(|t| advice::RULES.iter().position(|r| r.title == t).unwrap() as advice::RuleId);
        Node {
            name: "x".into(),
            size: 1,
            files: 1,
            modified: 0,
            children: vec![],
            kind,
            rule,
            own_rule: own,
            holds_protected: false,
            incomplete: false,
            expanded: false,
        }
    }

    fn act(n: &Node, root: bool) -> Option<(Act, bool)> {
        match allowed(n, root) {
            Allowed::Yes { act, check } => Some((act, check)),
            Allowed::No(_) => None,
        }
    }

    #[test]
    fn system_items_are_never_offered() {
        assert!(act(&node(Kind::Dir, Some("Windows itself"), true), false).is_none());
        assert!(act(&node(Kind::File, Some("Windows itself"), false), false).is_none());
        assert!(act(&node(Kind::Dir, Some("Recycle Bin"), false), false).is_none());
        assert!(act(&node(Kind::Dir, Some("Pacman package cache"), true), false).is_none());
        assert!(act(&node(Kind::Skipped, None, false), false).is_none());
    }

    #[test]
    fn safe_items_need_no_extra_tick() {
        assert_eq!(act(&node(Kind::Dir, Some("Node.js packages"), true), false), Some((Act::Trash, false)));
        let mut temp = node(Kind::Dir, Some("Your temporary files"), true);
        temp.children.push(node(Kind::File, None, false));
        assert_eq!(act(&temp, false), Some((Act::Contents, false)));
        assert_eq!(act(&temp, true), Some((Act::Contents, false)));
        assert_eq!(act(&node(Kind::File, Some("Your temporary files"), false), false), Some((Act::Trash, false)));
    }

    #[test]
    fn personal_and_unknown_items_ask_first() {
        assert!(act(&node(Kind::Dir, Some("Downloads"), true), false).is_none(), "the folder itself stays");
        assert_eq!(act(&node(Kind::File, Some("Downloads"), false), false), Some((Act::Trash, true)));
        assert_eq!(act(&node(Kind::File, None, false), false), Some((Act::Trash, true)));
        assert!(act(&node(Kind::Dir, None, false), true).is_none(), "the scanned folder can't remove itself");
        let mut home = node(Kind::Dir, Some("A user's home folder"), false);
        home.children.push(node(Kind::File, None, false));
        assert!(act(&home, true).is_none(), "never offer to empty a scanned home folder");
    }

    #[test]
    fn a_folder_holding_something_protected_stays() {
        let mut local = node(Kind::Dir, Some("A user's home folder"), false);
        assert!(act(&local, false).is_some());
        local.holds_protected = true;
        assert!(act(&local, false).is_none(), "~/.local holds ~/.local/share");
        assert_eq!(forced(&local, false), Some(Act::Trash), "advanced mode still can");
        let mut unseen = node(Kind::Dir, None, false);
        unseen.incomplete = true;
        assert!(act(&unseen, false).is_none(), "a stopped scan may have missed something protected");
    }

    #[test]
    fn mounted_drives_are_found_at_and_below_a_folder() {
        let mounts: Vec<PathBuf> = ["/", "/home", "/nowhere/mnt/nas"].iter().map(PathBuf::from).collect();
        assert_eq!(mount_inside(Path::new("/nowhere/mnt"), &mounts), Some(Path::new("/nowhere/mnt/nas")));
        assert_eq!(mount_inside(Path::new("/nowhere/mnt/nas"), &mounts), Some(Path::new("/nowhere/mnt/nas")));
        assert_eq!(mount_inside(Path::new("/nowhere/mnt/na"), &mounts), None);
        assert_eq!(mount_inside(Path::new("/nowhere/mnt/nas/film.mkv"), &mounts), None, "files on the drive are fine");
    }

    #[test]
    fn a_missing_item_counts_as_gone_and_a_mounted_one_is_refused() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(base).unwrap();
        let inner = dir.path().canonicalize().unwrap().join("inner");
        std::fs::create_dir(&inner).unwrap();
        assert_eq!(trash_one(&inner.join("gone"), &Ok(vec![])), Ok(false));
        assert!(trash_one(&inner, &Ok(vec![inner.join("nas")])).unwrap_err().contains("another drive"));
        assert!(trash_one(&inner, &Err(std::io::Error::other("no"))).is_err(), "when in doubt, leave it");
        assert!(inner.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_that_arent_unicode_find_their_file() {
        use std::os::unix::ffi::OsStrExt;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&base).unwrap();
        let dir = tempfile::tempdir_in(base).unwrap();
        let odd = dir.path().join(std::ffi::OsStr::from_bytes(b"caf\xe9.txt"));
        std::fs::write(&odd, "x").unwrap();
        let shown = dir.path().join("caf\u{fffd}.txt");
        assert_eq!(real_name(&shown), Ok(odd));
        std::fs::write(dir.path().join(std::ffi::OsStr::from_bytes(b"caf\xe8.txt")), "x").unwrap();
        assert!(real_name(&shown).is_err(), "two files look the same");
    }

    #[test]
    fn bin_errors_read_plainly() {
        let e = trash::Error::Os { code: 1, description: "windows error: the item is too large for the Recycle Bin".into() };
        assert_eq!(plain(&e), "the item is too large for the Recycle Bin");
    }

    #[test]
    fn advanced_mode_overrides_everything_but_links_and_drives() {
        assert_eq!(forced(&node(Kind::Dir, Some("Windows itself"), true), false), Some(Act::Trash));
        assert_eq!(forced(&node(Kind::Dir, Some("Downloads"), true), false), Some(Act::Trash));
        assert_eq!(forced(&node(Kind::Unreadable, None, false), false), Some(Act::Trash));
        assert_eq!(forced(&node(Kind::Skipped, None, false), false), None);
        let mut home = node(Kind::Dir, Some("A user's home folder"), false);
        assert_eq!(forced(&home, true), None, "an empty scanned folder has nothing to remove");
        home.children.push(node(Kind::File, None, false));
        assert_eq!(forced(&home, true), Some(Act::Contents), "the scanned folder is emptied, never removed");
    }
}

/// Tests that change the real system (the bin, mounted drives), so they only run when asked:
/// `cargo test -- --ignored --test-threads 1`. CI runs them on Windows and macOS.
#[cfg(all(test, any(windows, target_os = "macos")))]
mod real_system {
    use super::*;
    use std::process::Command;

    fn workdir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    fn sh(program: &str, args: &[&str]) -> String {
        let out = Command::new(program).args(args).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        assert!(out.status.success(), "{program} {args:?}: {text} {}", String::from_utf8_lossy(&out.stderr));
        text
    }

    #[cfg(windows)]
    fn in_bin(name: &str) -> bool {
        trash::os_limited::list().unwrap().iter().any(|i| i.name.to_string_lossy() == name)
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "uses the real Recycle Bin"]
    fn a_file_goes_to_the_recycle_bin() {
        let dir = workdir();
        let file = dir.path().join("disksage-test-small.txt");
        std::fs::write(&file, "hello").unwrap();
        assert_eq!(trash_one(&file, &disks::mount_points()), Ok(true));
        assert!(!file.exists());
        assert!(in_bin("disksage-test-small.txt"));
    }

    /// A network share has no Recycle Bin.
    #[cfg(windows)]
    #[test]
    #[ignore = "uses a network share"]
    fn a_file_the_bin_cannot_take_stays() {
        let dir = workdir();
        let file = dir.path().join("disksage-test-share.txt");
        std::fs::write(&file, "hello").unwrap();
        let share = PathBuf::from(format!(r"\\localhost\{}", file.display().to_string().replacen(':', "$", 1)));
        assert!(share.exists(), "{} can't be reached", share.display());
        let result = trash_one(&share, &disks::mount_points());
        println!("share: {result:?}");
        assert!(result.is_err());
        assert!(file.exists(), "deleted for good");
    }

    /// Limits every Recycle Bin to 1 MB for the length of the test.
    #[cfg(windows)]
    #[test]
    #[ignore = "changes the Recycle Bin settings"]
    fn a_file_too_big_for_the_bin_is_never_lost() {
        const LIMIT: &str = r"Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume' | ForEach-Object { Set-ItemProperty $_.PSPath MaxCapacity 1; $_.PSChildName }";
        println!("limited: {}", sh("powershell", &["-NoProfile", "-Command", LIMIT]));
        let dir = workdir();
        let file = dir.path().join("disksage-test-big.bin");
        std::fs::write(&file, vec![7u8; 40 << 20]).unwrap();
        let result = trash_one(&file, &disks::mount_points());
        println!("too big: {result:?}, still there: {}, in the bin: {}", file.exists(), in_bin("disksage-test-big.bin"));
        assert_eq!(result.is_err(), file.exists());
        assert!(file.exists() || in_bin("disksage-test-big.bin"), "deleted for good");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "mounts a drive in a folder"]
    fn a_folder_with_a_drive_mounted_inside_stays() {
        let dir = workdir();
        let outer = dir.path().join("outer");
        let mount = outer.join("deep").join("disk");
        std::fs::create_dir_all(&mount).unwrap();
        let at = mount.display().to_string();
        let volume = sh("mountvol", &[r"C:\", "/L"]);
        sh("mountvol", &[&at, &volume]);
        let visible = mount.join("Windows").exists();
        let result = trash_one(&outer, &disks::mount_points());
        let scanned = crate::scan::scan(&outer, &Default::default(), &Default::default());
        sh("mountvol", &[&at, "/D"]);
        println!("mounted: {result:?}, scanned {} files", scanned.root.files);
        assert!(visible, "the drive wasn't mounted");
        assert!(result.unwrap_err().contains("another drive"));
        assert_eq!(scanned.root.files, 0, "the scan stays on its own drive");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "mounts a disk image"]
    fn a_folder_with_a_hidden_volume_mounted_inside_stays() {
        let dir = workdir();
        let outer = dir.path().canonicalize().unwrap().join("outer");
        let mount = outer.join("nas");
        std::fs::create_dir_all(&mount).unwrap();
        let (image, at) = (dir.path().join("disk.dmg").display().to_string(), mount.display().to_string());
        sh("hdiutil", &["create", "-size", "10m", "-fs", "HFS+", "-volname", "DiskSageTest", &image]);
        sh("hdiutil", &["attach", "-nobrowse", "-mountpoint", &at, &image]);
        std::fs::write(mount.join("precious.txt"), "x").unwrap();
        let result = trash_one(&outer, &disks::mount_points());
        let survived = mount.join("precious.txt").exists();
        sh("hdiutil", &["detach", "-force", &at]);
        println!("mounted: {result:?}");
        assert!(result.unwrap_err().contains("another drive"));
        assert!(survived);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "uses the real Bin"]
    fn a_file_goes_to_the_bin() {
        let dir = workdir();
        let file = dir.path().join("disksage-test-small.txt");
        std::fs::write(&file, "hello").unwrap();
        let result = trash_one(&file, &disks::mount_points());
        println!("bin: {result:?}");
        assert_eq!(result.is_err(), file.exists(), "moved or left alone, never in between");
    }
}
