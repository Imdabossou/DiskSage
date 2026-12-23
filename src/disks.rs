//! The drives on this computer, and which mount points belong to the same drive.

use std::path::{Path, PathBuf};

pub struct DiskInfo {
    pub name: String,
    pub mount: PathBuf,
    /// Further mount points of the same device (btrfs subvolumes).
    pub also: Vec<PathBuf>,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

/// System mounts nobody would pick as "a drive". USB disks under `/run/media` are real ones.
fn hidden(mount: &Path) -> bool {
    const HIDDEN: [&str; 10] = ["/boot", "/efi", "/snap", "/run", "/var/lib/docker", "/System/Volumes", "/private/var/vm", "/dev", "/proc", "/sys"];
    !mount.starts_with("/run/media") && HIDDEN.iter().any(|h| mount.starts_with(h))
}

pub fn list() -> Vec<DiskInfo> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else { return vec![] };
    let mut found: Vec<DiskInfo> = vec![];
    for d in disks.iter() {
        let mount = d.mount_point().to_path_buf();
        let fs = d.file_system().to_string_lossy().to_lowercase();
        let virtual_fs = ["squashfs", "overlay", "tmpfs", "devtmpfs", "efivarfs", "ramfs"].contains(&fs.as_str());
        if d.total_space() < 1 << 30 || virtual_fs || found.iter().any(|o| o.mount == mount) {
            continue;
        }
        let name = d.name().to_string_lossy().into_owned();
        let name = if cfg!(target_os = "macos") && mount == Path::new("/") && name.is_empty() { "Macintosh HD".into() } else { name };
        found.push(DiskInfo { name, mount, also: vec![], total: d.total_space(), free: d.available_space(), removable: d.is_removable() });
    }
    found.sort_by(|a, b| a.mount.cmp(&b.mount));
    if cfg!(target_os = "linux") {
        found = merge(found);
    }
    found.retain(|d| !hidden(&d.mount));
    found
}

/// One device mounted in several places (btrfs subvolumes) is one drive. Keeps the shortest mount
/// point that isn't hidden and remembers the others, so a scan counts them too.
fn merge(disks: Vec<DiskInfo>) -> Vec<DiskInfo> {
    let mut merged: Vec<DiskInfo> = vec![];
    for d in disks {
        match merged.iter_mut().find(|m| !m.name.is_empty() && m.name == d.name && m.total == d.total) {
            Some(m) if hidden(&m.mount) && !hidden(&d.mount) => {
                let old = std::mem::replace(&mut m.mount, d.mount);
                m.also.push(old);
            }
            Some(m) => m.also.push(d.mount),
            None => merged.push(d),
        }
    }
    merged
}

/// `C:` alone as `C:\`. Windows would otherwise take it for the current folder on that drive.
pub fn drive_root(path: PathBuf) -> PathBuf {
    match path.to_str() {
        Some(s) if cfg!(windows) && s.len() == 2 && s.ends_with(':') => PathBuf::from(format!("{s}\\")),
        _ => path,
    }
}

/// Every mount point of the drive that holds `path`: the one with the longest mount point above it.
pub fn same_drive(path: &Path, disks: &[DiskInfo]) -> Vec<PathBuf> {
    disks
        .iter()
        .flat_map(|d| std::iter::once(&d.mount).chain(&d.also).map(move |m| (m, d)))
        .filter(|(m, _)| path.starts_with(m))
        .max_by_key(|(m, _)| m.as_os_str().len())
        .map(|(_, d)| std::iter::once(d.mount.clone()).chain(d.also.iter().cloned()).collect())
        .unwrap_or_default()
}

/// Everything mounted right now, whatever its type or size.
#[cfg(target_os = "linux")]
pub fn mount_points() -> std::io::Result<Vec<PathBuf>> {
    Ok(parse_mounts(&std::fs::read("/proc/self/mounts")?))
}

/// Not through sysinfo: that leaves out volumes hidden from Finder, as many network shares are.
#[cfg(target_os = "macos")]
pub fn mount_points() -> std::io::Result<Vec<PathBuf>> {
    use std::os::unix::ffi::OsStrExt;
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // A little room for one that is mounted in between.
    let mut buf: Vec<libc::statfs> = Vec::with_capacity(count as usize + 16);
    let bytes = buf.capacity() * std::mem::size_of::<libc::statfs>();
    let got = unsafe { libc::getfsstat(buf.as_mut_ptr(), bytes as libc::c_int, libc::MNT_NOWAIT) };
    if got < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // Sound: the call filled in the first `got` entries, never more than fit.
    unsafe { buf.set_len((got as usize).min(buf.capacity())) };
    let name = |fs: &libc::statfs| {
        let bytes: Vec<u8> = fs.f_mntonname.iter().map(|&c| c as u8).take_while(|&b| b != 0).collect();
        PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
    };
    Ok(buf.iter().map(name).collect())
}

/// Windows has no list of drives mounted in folders; `volume_inside` looks for them instead.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn mount_points() -> std::io::Result<Vec<PathBuf>> {
    Ok(vec![])
}

/// The first folder at `path` or below it that is really another drive mounted there.
#[cfg(windows)]
pub fn volume_inside(path: &Path) -> Option<PathBuf> {
    let mut todo = vec![path.to_path_buf()];
    while let Some(p) = todo.pop() {
        let Ok(kind) = std::fs::symlink_metadata(&p).map(|m| m.file_type()) else { continue };
        if kind.is_symlink() {
            // Ordinary links and junctions lead to a folder, a mounted drive to a bare volume.
            if std::fs::read_link(&p).is_ok_and(|to| is_volume(&to.to_string_lossy())) {
                return Some(p);
            }
        } else if kind.is_dir() {
            let entries = std::fs::read_dir(&p).into_iter().flatten().flatten();
            todo.extend(entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink())).map(|e| e.path()));
        }
    }
    None
}

/// Whether a link target is a whole volume, like `\\?\Volume{1b3b1146-…}\`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn is_volume(target: &str) -> bool {
    let t = target.trim_start_matches(['\\', '?', '.']).trim_end_matches('\\');
    t.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("volume{")) && t.ends_with('}')
}

/// The second field of each line, with the kernel's `\040`-style escapes undone.
#[cfg(target_os = "linux")]
fn parse_mounts(text: &[u8]) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let field = |line: &[u8]| {
        let raw = line.split(|b| *b == b' ').nth(1)?;
        let mut out = Vec::with_capacity(raw.len());
        let mut i = 0;
        while i < raw.len() {
            let code = (raw[i] == b'\\').then(|| raw.get(i + 1..i + 4)).flatten();
            match code.and_then(|c| std::str::from_utf8(c).ok()).and_then(|c| u8::from_str_radix(c, 8).ok()) {
                Some(b) => {
                    out.push(b);
                    i += 4;
                }
                None => {
                    out.push(raw[i]);
                    i += 1;
                }
            }
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    };
    text.split(|b| *b == b'\n').filter_map(field).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(name: &str, mount: &str) -> DiskInfo {
        DiskInfo { name: name.into(), mount: mount.into(), also: vec![], total: 100, free: 1, removable: false }
    }

    #[test]
    fn usb_disks_show_but_system_mounts_dont() {
        assert!(!hidden(Path::new("/run/media/sam/USB")), "where most desktops mount USB disks");
        assert!(!hidden(Path::new("/snapraid")), "only whole names count");
        assert!(!hidden(Path::new("/")));
        assert!(hidden(Path::new("/run/user/1000")));
        assert!(hidden(Path::new("/boot/efi")));
    }

    #[test]
    fn subvolumes_are_one_drive() {
        let m = merge(vec![disk("/dev/a", "/"), disk("/dev/b", "/data"), disk("/dev/a", "/home"), disk("/dev/a", "/var/lib/docker")]);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].also, [PathBuf::from("/home"), PathBuf::from("/var/lib/docker")]);
        assert_eq!(same_drive(Path::new("/home/sam"), &m).len(), 3);
        assert_eq!(same_drive(Path::new("/data/x"), &m), [PathBuf::from("/data")]);
        let m = merge(vec![disk("/dev/a", "/boot"), disk("/dev/a", "/data")]);
        assert_eq!(m[0].mount, Path::new("/data"), "a hidden mount doesn't hide the drive");
    }

    #[test]
    fn mounted_volumes_differ_from_links() {
        assert!(is_volume(r"\\?\Volume{1b3b1146-4076-11e1-84aa-806e6f6e6963}\"));
        assert!(!is_volume(r"C:\Users\sam\stuff"));
        assert!(!is_volume(r"\\?\Volume{1b3b1146-4076-11e1-84aa-806e6f6e6963}\folder"));
    }

    #[cfg(unix)]
    #[test]
    fn mount_points_are_listed() {
        assert!(mount_points().unwrap().contains(&PathBuf::from("/")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mount_names_are_unescaped() {
        let got = parse_mounts(b"/dev/sda1 / ext4 rw 0 0\nnas:/x /mnt/my\\040nas nfs rw 0 0\n");
        assert_eq!(got, [PathBuf::from("/"), PathBuf::from("/mnt/my nas")]);
    }
}
