//! Walks a folder on many threads and builds the size tree. Links are never followed, and by
//! default the scan stays on the drive it started on, so a mounted drive or network share inside
//! the folder doesn't get counted twice.

use crate::advice::{self, Above};
use crate::tree::{Kind, Node};
use rayon::prelude::*;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    pub current: Mutex<String>,
    pub cancel: AtomicBool,
}

#[derive(Clone)]
pub struct Options {
    pub stay_on_drive: bool,
    /// Other mount points of the same drive (btrfs subvolumes such as /home), counted as part of it.
    pub same_drive: Vec<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options { stay_on_drive: true, same_drive: vec![] }
    }
}

pub struct ScanResult {
    pub root_path: PathBuf,
    /// Where `root_path` really is once links are followed. The advice goes by this, so a link to a
    /// system folder is still a system folder.
    pub real_path: PathBuf,
    /// Which system's advice rules apply (the demo pretends to be Windows anywhere).
    pub os: u8,
    /// Made-up data for screenshots: nothing on disk may be touched.
    pub demo: bool,
    pub root: Node,
    pub elapsed: Duration,
    /// Folders that could not be read.
    pub errors: u64,
    pub cancelled: bool,
    pub suggestions: Vec<Suggestion>,
    /// The biggest files, biggest first.
    pub largest: Vec<(Vec<u32>, u64)>,
    /// Bytes and file count per file extension, biggest first.
    pub types: Vec<TypeStat>,
}

/// Something worth cleaning: a folder or file whose own advice says it can go.
pub struct Suggestion {
    pub path: Vec<u32>,
    pub size: u64,
    pub rule: advice::RuleId,
}

pub struct TypeStat {
    pub ext: String,
    pub bytes: u64,
    pub files: u64,
}

struct Ctx<'a> {
    progress: &'a Progress,
    /// The devices the scan may enter (Unix), to stay on one drive. Empty means any.
    devices: Vec<u64>,
    /// Folders never entered (macOS: the second view of the data volume).
    skip: Vec<PathBuf>,
    /// Hard-linked files already counted, so a file with three names counts once.
    #[cfg_attr(not(unix), allow(dead_code))]
    seen_links: Mutex<HashSet<(u64, u64)>>,
}

pub fn scan(path: &Path, opts: &Options, progress: &Progress) -> ScanResult {
    let start = Instant::now();
    let root_path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let meta = fs::metadata(&root_path).ok();
    let mut devices: Vec<u64> = if opts.stay_on_drive { meta.as_ref().and_then(device).into_iter().collect() } else { vec![] };
    if !devices.is_empty() {
        devices.extend(opts.same_drive.iter().filter_map(|p| fs::metadata(p).ok().as_ref().and_then(device)));
    }
    let mut skip = vec![];
    // On macOS "/" is a read-only system volume and the user's files live on the data volume,
    // which also shows up under /System/Volumes/Data. Count it once, at its usual paths.
    if cfg!(target_os = "macos") && root_path == Path::new("/") {
        if !devices.is_empty() {
            devices.extend(fs::metadata("/System/Volumes/Data").ok().as_ref().and_then(device));
        }
        skip.push(PathBuf::from("/System/Volumes"));
    }
    let ctx = Ctx { progress, devices, skip, seen_links: Mutex::default() };

    let pool = rayon::ThreadPoolBuilder::new()
        // Mostly waiting on the disk, so more threads than cores helps, especially on SSDs.
        .num_threads(std::thread::available_parallelism().map_or(8, |n| (n.get() * 2).clamp(8, 32)))
        .stack_size(16 << 20)
        .build()
        .expect("thread pool");

    let mut root = pool.install(|| match &meta {
        Some(m) if m.is_dir() => scan_dir(&root_path, display_name(&root_path), &ctx),
        Some(m) => file_node(display_name(&root_path), || root_path.clone(), m, &ctx),
        None => Node { kind: Kind::Unreadable, ..empty_dir(display_name(&root_path)) },
    });
    pool.install(|| root.sort());

    let mut result = ScanResult {
        real_path: fs::canonicalize(&root_path).unwrap_or_else(|_| root_path.clone()),
        root_path,
        os: advice::current_os(),
        demo: false,
        root,
        elapsed: Duration::ZERO,
        errors: progress.errors.load(Ordering::Relaxed),
        cancelled: progress.cancel.load(Ordering::Relaxed),
        suggestions: vec![],
        largest: vec![],
        types: vec![],
    };
    analyse(&mut result);
    result.elapsed = start.elapsed();
    result
}

/// Runs `f` on a thread that can go through very deep folder trees. The main thread's stack is too
/// small for that, on Windows most of all.
pub fn with_deep_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(s, f).expect("scan thread");
        t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

/// Starts a scan on its own thread. The result arrives in the returned slot.
pub fn start(path: PathBuf, opts: Options) -> (Arc<Progress>, Arc<Mutex<Option<ScanResult>>>) {
    let progress = Arc::new(Progress::default());
    let slot = Arc::new(Mutex::new(None));
    let (p, s) = (progress.clone(), slot.clone());
    std::thread::Builder::new()
        .name("scan".into())
        // Going through a very deep folder tree uses a lot of stack.
        .stack_size(16 << 20)
        .spawn(move || {
            let r = scan(&path, &opts, &p);
            *s.lock().unwrap() = Some(r);
        })
        .expect("scan thread");
    (progress, slot)
}

fn display_name(p: &Path) -> Box<str> {
    p.to_string_lossy().into()
}

fn empty_dir(name: Box<str>) -> Node {
    Node {
        name,
        size: 0,
        files: 0,
        modified: 0,
        children: vec![],
        kind: Kind::Dir,
        rule: None,
        own_rule: false,
        holds_protected: false,
        incomplete: false,
        expanded: false,
    }
}

fn mtime(m: &fs::Metadata) -> u64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(unix)]
fn device(m: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(m.dev())
}

#[cfg(not(unix))]
fn device(_: &fs::Metadata) -> Option<u64> {
    None
}

/// Bytes the file really takes on the drive.
#[cfg(unix)]
fn disk_size(_path: impl Fn() -> PathBuf, m: &fs::Metadata, ctx: &Ctx) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if m.nlink() > 1 && !ctx.seen_links.lock().unwrap().insert((m.dev(), m.ino())) {
        return 0;
    }
    // Sparse files and small files on compressing filesystems use fewer blocks than their length.
    m.blocks() * 512
}

#[cfg(windows)]
fn disk_size(path: impl Fn() -> PathBuf, m: &fs::Metadata, _ctx: &Ctx) -> u64 {
    use std::os::windows::fs::MetadataExt;
    const SPARSE: u32 = 0x200;
    const COMPRESSED: u32 = 0x800;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    // OneDrive and other cloud files that are "online only" take no space until opened.
    if m.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
        return 0;
    }
    if m.file_attributes() & (SPARSE | COMPRESSED) != 0 {
        return allocated_size(&path()).unwrap_or(m.len());
    }
    m.len()
}

/// What a compressed or sparse file takes on disk, such as a WSL disk that gives space back.
#[cfg(windows)]
fn allocated_size(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, NO_ERROR, SetLastError};
    use windows_sys::Win32::Storage::FileSystem::{GetCompressedFileSizeW, INVALID_FILE_SIZE};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut high = 0u32;
    let low = unsafe {
        SetLastError(NO_ERROR);
        GetCompressedFileSizeW(wide.as_ptr(), &mut high)
    };
    if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != NO_ERROR {
        return None;
    }
    Some(u64::from(high) << 32 | u64::from(low))
}

#[cfg(not(any(unix, windows)))]
fn disk_size(_path: impl Fn() -> PathBuf, m: &fs::Metadata, _ctx: &Ctx) -> u64 {
    m.len()
}

/// `path` is only asked for when the size needs a second look at the file.
fn file_node(name: Box<str>, path: impl Fn() -> PathBuf, m: &fs::Metadata, ctx: &Ctx) -> Node {
    let size = disk_size(path, m, ctx);
    ctx.progress.files.fetch_add(1, Ordering::Relaxed);
    ctx.progress.bytes.fetch_add(size, Ordering::Relaxed);
    Node { size, files: 1, modified: mtime(m), kind: Kind::File, ..empty_dir(name) }
}

fn scan_dir(path: &Path, name: Box<str>, ctx: &Ctx) -> Node {
    let mut node = empty_dir(name);
    if ctx.progress.cancel.load(Ordering::Relaxed) {
        node.incomplete = true;
        return node;
    }
    let n = ctx.progress.dirs.fetch_add(1, Ordering::Relaxed);
    if n.is_multiple_of(256)
        && let Ok(mut cur) = ctx.progress.current.try_lock()
    {
        *cur = path.to_string_lossy().into_owned();
    }
    let Ok(entries) = fs::read_dir(path) else {
        ctx.progress.errors.fetch_add(1, Ordering::Relaxed);
        node.kind = Kind::Unreadable;
        return node;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let name: Box<str> = entry.file_name().to_string_lossy().into();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            // Covers symbolic links and Windows junctions: what they point to is counted where it lives.
            node.children.push(Node { kind: Kind::Skipped, ..empty_dir(name) });
        } else if ft.is_dir() {
            subdirs.push((entry.path(), name));
        } else if let Ok(m) = entry.metadata() {
            node.children.push(file_node(name, || entry.path(), &m, ctx));
        }
    }
    let dirs: Vec<Node> = subdirs
        .into_par_iter()
        .map(|(p, name)| {
            let other_drive =
                !ctx.devices.is_empty() && !fs::symlink_metadata(&p).ok().and_then(|m| device(&m)).is_some_and(|d| ctx.devices.contains(&d));
            if other_drive || ctx.skip.contains(&p) {
                return Node { kind: Kind::Skipped, ..empty_dir(name) };
            }
            scan_dir(&p, name, ctx)
        })
        .collect();
    node.children.extend(dirs);
    for c in &node.children {
        node.size += c.size;
        node.files += c.files;
        node.incomplete |= c.incomplete;
        node.modified = node.modified.max(c.modified);
    }
    node
}

/// Applies the advice rules to every node, then collects the suggestions, biggest files and file types.
pub fn analyse(r: &mut ScanResult) {
    let comps = advice::components_os(&r.real_path, r.os);
    let mut state = Walk { comps, os: r.os, path: vec![], suggestions: vec![], largest: BinaryHeap::new(), types: HashMap::new(), in_suggestion: 0 };
    walk(&mut r.root, Above::default(), &|_| false, &mut state);
    state.suggestions.sort_unstable_by_key(|s| std::cmp::Reverse(s.size));
    r.suggestions = state.suggestions;
    let mut largest: Vec<_> = state.largest.into_iter().map(|std::cmp::Reverse((size, path))| (path, size)).collect();
    largest.sort_unstable_by_key(|l| std::cmp::Reverse(l.1));
    r.largest = largest;
    let mut types: Vec<_> = state.types.into_iter().map(|(ext, (bytes, files))| TypeStat { ext, bytes, files }).collect();
    types.sort_unstable_by_key(|t| std::cmp::Reverse(t.bytes));
    r.types = types;
}

const LARGEST_KEPT: usize = 200;
/// Smaller finds aren't worth a beginner's attention.
pub const MIN_SUGGESTION: u64 = 20 * 1024 * 1024;

struct Walk {
    comps: Vec<String>,
    os: u8,
    path: Vec<u32>,
    suggestions: Vec<Suggestion>,
    largest: BinaryHeap<std::cmp::Reverse<(u64, Vec<u32>)>>,
    types: HashMap<String, (u64, u64)>,
    /// How many folders above the current node are already suggestions (nothing below is added twice).
    in_suggestion: u32,
}

/// Returns whether this item, or anything inside it, must not be deleted along with its parent.
fn walk(node: &mut Node, above: Above, has_sibling: &dyn Fn(&str) -> bool, st: &mut Walk) -> bool {
    let lower = node.name.to_lowercase();
    let is_root = st.path.is_empty();
    let here = if is_root {
        // The scanned folder itself: work out what applies from the folders above it.
        let (here, own) = advice::match_path_os(&st.comps, node.is_dir(), st.os);
        node.own_rule = own;
        here
    } else {
        st.comps.push(lower.clone());
        let (here, own) = advice::step(&st.comps, node.is_dir(), above, has_sibling, st.os);
        node.own_rule = own;
        here
    };
    node.rule = here.rule;
    node.holds_protected = false;
    let rule = node.rule.map(advice::rule);

    let suggested = node.own_rule && st.in_suggestion == 0 && node.size >= MIN_SUGGESTION && rule.is_some_and(|r| r.suggest());
    if suggested {
        st.suggestions.push(Suggestion { path: st.path.clone(), size: node.size, rule: node.rule.unwrap() });
        st.in_suggestion += 1;
    }

    if node.kind == Kind::File {
        let ext = match lower.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && ext.len() <= 12 && !ext.contains(' ') => ext.to_string(),
            _ => String::new(),
        };
        let e = st.types.entry(ext).or_default();
        e.0 += node.size;
        e.1 += 1;
        if st.largest.len() < LARGEST_KEPT {
            st.largest.push(std::cmp::Reverse((node.size, st.path.clone())));
        } else if st.largest.peek().is_some_and(|m| node.size > m.0.0) {
            st.largest.pop();
            st.largest.push(std::cmp::Reverse((node.size, st.path.clone())));
        }
    } else {
        let mut children = std::mem::take(&mut node.children);
        let names: Vec<String> = children.iter().map(|c| c.name.to_lowercase()).collect();
        let has = |want: &str| names.iter().any(|n| n == want);
        for (i, child) in children.iter_mut().enumerate() {
            st.path.push(i as u32);
            node.holds_protected |= walk(child, here, &has, st);
            st.path.pop();
        }
        node.children = children;
    }
    if suggested {
        st.in_suggestion -= 1;
    }
    if !is_root {
        st.comps.pop();
    }
    node.holds_protected || node.own_rule && rule.is_some_and(advice::Rule::protects_parents)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path).unwrap().write_all(&vec![7u8; bytes]).unwrap();
    }

    /// Not under /tmp: that is itself a temporary folder, which would make everything "safe".
    fn workdir() -> tempfile::TempDir {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&base).unwrap();
        tempfile::tempdir_in(base).unwrap()
    }

    #[test]
    fn scans_sizes_suggestions_and_files() {
        let dir = workdir();
        let root = dir.path();
        write(&root.join("site/package.json"), 10);
        write(&root.join("site/node_modules/big/a.bin"), MIN_SUGGESTION as usize + 4096);
        write(&root.join("site/node_modules/small/b.js"), 100);
        write(&root.join("photos/holiday.jpg"), 300_000);
        write(&root.join("disk.iso"), 50_000);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("photos"), root.join("link-to-photos")).unwrap();
            fs::hard_link(root.join("photos/holiday.jpg"), root.join("holiday-again.jpg")).unwrap();
        }

        let progress = Progress::default();
        let r = scan(root, &Options::default(), &progress);
        assert!(!r.cancelled);
        let total: u64 = r.root.children.iter().map(|c| c.size).sum();
        assert_eq!(r.root.size, total);
        // Biggest first.
        assert!(r.root.children.windows(2).all(|w| w[0].size >= w[1].size));
        assert_eq!(&*r.root.children[0].name, "site");

        let nm = r.root.get(&[0]).unwrap().children.iter().position(|c| &*c.name == "node_modules").unwrap() as u32;
        assert_eq!(r.suggestions.len(), 1, "only node_modules, once");
        assert_eq!(r.suggestions[0].path, vec![0, nm]);
        assert_eq!(advice::rule(r.suggestions[0].rule).title, "Node.js packages");

        #[cfg(unix)]
        {
            let link = r.root.children.iter().find(|c| &*c.name == "link-to-photos").unwrap();
            assert_eq!((link.kind, link.size), (Kind::Skipped, 0));
            // The hard link counts once in total, whichever name was seen first.
            let photos = r.root.children.iter().find(|c| &*c.name == "photos").unwrap().size;
            let again = r.root.children.iter().find(|c| &*c.name == "holiday-again.jpg").unwrap().size;
            assert_eq!(photos.min(again), 0);
            assert!(photos.max(again) >= 300_000);
        }

        assert!(r.largest.windows(2).all(|w| w[0].1 >= w[1].1));
        assert_eq!(&*r.root.get(&r.largest[0].0).unwrap().name, "a.bin");
        assert!(r.types.iter().any(|t| t.ext == "iso" && t.files == 1));
        let nm_node = r.root.get(&[0, nm]).unwrap();
        let small = nm_node.children.iter().find(|c| &*c.name == "small").unwrap();
        assert_eq!(small.level(), advice::Level::Safe);
        let iso = r.root.children.iter().find(|c| &*c.name == "disk.iso").unwrap();
        assert_eq!(advice::rule(iso.rule.unwrap()).title, "Disc image");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_system_folder_is_still_a_system_folder() {
        let dir = workdir();
        let link = dir.path().join("my-stuff");
        std::os::unix::fs::symlink("/etc", &link).unwrap();
        let r = scan(&link, &Options::default(), &Progress::default());
        assert_eq!(r.root_path, link);
        assert_eq!(r.root.level(), if cfg!(target_os = "linux") { advice::Level::Keep } else { r.root.level() });
    }

    #[test]
    fn very_deep_folders_dont_overflow_the_stack() {
        let mut root = empty_dir("f".into());
        for _ in 0..2000 {
            root = Node { children: vec![root], ..empty_dir("d".into()) };
        }
        let p = PathBuf::from("/x");
        let mut r = ScanResult { real_path: p.clone(), root_path: p, root, ..crate::demo::build() };
        with_deep_stack(|| analyse(&mut r));
    }

    #[test]
    fn a_missing_folder_is_reported_not_fatal() {
        let r = scan(Path::new("/definitely/not/here"), &Options::default(), &Progress::default());
        assert_eq!(r.root.kind, Kind::Unreadable);
    }

    #[test]
    fn cancelling_stops_early() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a/b/c.txt"), 10);
        let p = Progress::default();
        p.cancel.store(true, Ordering::Relaxed);
        let r = scan(dir.path(), &Options::default(), &p);
        assert!(r.cancelled);
        assert!(r.root.incomplete);
    }
}
