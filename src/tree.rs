//! The scanned folder tree. Every folder keeps its children sorted biggest first, and a node is
//! addressed by the list of child indices that leads to it from the root.

use crate::advice::{self, Level, RuleId};
use std::path::{Path, PathBuf};

pub struct Node {
    pub name: Box<str>,
    /// Bytes this item takes on disk, including everything inside a folder.
    pub size: u64,
    /// Files inside (1 for a file).
    pub files: u64,
    /// Last modified, in seconds since 1970 (0 if unknown). For folders, the newest file inside.
    pub modified: u64,
    pub children: Vec<Node>,
    pub kind: Kind,
    /// The advice rule that applies here, either its own or one inherited from a parent folder.
    pub rule: Option<RuleId>,
    /// True when `rule` matched this item itself rather than a folder above it.
    pub own_rule: bool,
    /// Something inside must stay or needs its own tool, so this can't be deleted as a whole.
    pub holds_protected: bool,
    /// The scan was stopped before it got through this folder.
    pub incomplete: bool,
    pub expanded: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    File,
    Dir,
    /// A folder that could not be opened (permissions); its size is unknown.
    Unreadable,
    /// A link or a different drive mounted here; not followed, so it counts as nothing.
    Skipped,
}

impl Node {
    pub fn is_dir(&self) -> bool {
        self.kind != Kind::File
    }

    pub fn get(&self, path: &[u32]) -> Option<&Node> {
        let mut n = self;
        for &i in path {
            n = n.children.get(i as usize)?;
        }
        Some(n)
    }

    pub fn get_mut(&mut self, path: &[u32]) -> Option<&mut Node> {
        let mut n = self;
        for &i in path {
            n = n.children.get_mut(i as usize)?;
        }
        Some(n)
    }

    pub fn level(&self) -> Level {
        self.rule.map_or(Level::Unknown, |r| advice::rule(r).level)
    }

    fn sort_children(&mut self) {
        self.children.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    }

    /// Sorts every folder's children biggest first.
    pub fn sort(&mut self) {
        use rayon::prelude::*;
        self.sort_children();
        self.children.par_iter_mut().filter(|c| !c.children.is_empty()).for_each(Node::sort);
    }
}

/// The names from the root down to `path`, joined onto the scanned folder's own path.
pub fn full_path(root_path: &Path, root: &Node, path: &[u32]) -> PathBuf {
    let base = root_path.to_string_lossy();
    // A Windows-style root keeps its backslashes on any system (the demo).
    if !cfg!(windows) && base.contains('\\') && !base.contains('/') {
        let mut s = base.trim_end_matches('\\').to_string();
        let mut n = root;
        for &i in path {
            n = &n.children[i as usize];
            s.push('\\');
            s.push_str(&n.name);
        }
        return PathBuf::from(s);
    }
    let mut out = root_path.to_path_buf();
    let mut n = root;
    for &i in path {
        n = &n.children[i as usize];
        out.push(&*n.name);
    }
    out
}

/// Removes the node at `path` (not the root) and takes its size off every folder above it.
pub fn remove(root: &mut Node, path: &[u32]) -> Option<Node> {
    let (&last, parents) = path.split_last()?;
    let target = root.get(path)?;
    let (size, files) = (target.size, target.files);
    let mut n = root;
    for &i in parents {
        n.size -= size;
        n.files -= files;
        n = &mut n.children[i as usize];
    }
    n.size -= size;
    n.files -= files;
    Some(n.children.remove(last as usize))
}

/// Sorts the folder at `path` and every folder above it again, after something in it was removed.
/// Deepest first, so `path` stays valid on the way up.
pub fn resort(root: &mut Node, path: &[u32]) {
    for depth in (0..=path.len()).rev() {
        if let Some(n) = root.get_mut(&path[..depth]) {
            n.sort_children();
        }
    }
}

/// The names that lead from the root to `path`. Unlike the path itself they survive a re-sort.
pub fn names(root: &Node, path: &[u32]) -> Vec<Box<str>> {
    let mut n = root;
    path.iter()
        .map_while(|&i| {
            n = n.children.get(i as usize)?;
            Some(n.name.clone())
        })
        .collect()
}

/// The path to the item with these names, or to the deepest folder on the way that still exists.
pub fn find(root: &Node, names: &[Box<str>]) -> Vec<u32> {
    let mut n = root;
    names
        .iter()
        .map_while(|name| {
            let i = n.children.iter().position(|c| c.name == *name)?;
            n = &n.children[i];
            Some(i as u32)
        })
        .collect()
}

/// Fixes up a stored node path after the node at `removed` was taken out of the tree: a path
/// inside it moves to its parent, and later siblings move up by one.
pub fn adjust_after_remove(path: &mut Vec<u32>, removed: &[u32]) {
    let Some((&last, parent)) = removed.split_last() else { return };
    if path.starts_with(removed) {
        path.truncate(parent.len());
    } else if path.len() > parent.len() && path.starts_with(parent) && path[parent.len()] > last {
        path[parent.len()] -= 1;
    }
}

/// Human-readable size: 1023 B, 4.2 KB, 13.0 GB. Uses 1024 steps like the file managers do.
pub fn fmt_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64;
    let mut u = 0;
    // From 1023.5 on it would round up to "1024 MB", so move to the next unit already.
    while v >= 1023.5 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if v >= 100.0 { format!("{v:.0} {}", UNITS[u]) } else { format!("{v:.1} {}", UNITS[u]) }
}

pub fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "3 days ago", "5 months ago", "2 years ago"; empty when unknown.
pub fn fmt_age(modified: u64, now: u64) -> String {
    if modified == 0 {
        return String::new();
    }
    let days = now.saturating_sub(modified) / 86_400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        2..=59 => format!("{days} days ago"),
        60..=729 => format!("{} months ago", days / 30),
        _ => format!("{} years ago", days / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(name: &str, size: u64) -> Node {
        Node {
            name: name.into(),
            size,
            files: 1,
            modified: 0,
            children: vec![],
            kind: Kind::File,
            rule: None,
            own_rule: false,
            holds_protected: false,
            incomplete: false,
            expanded: false,
        }
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(fmt_size(0), "0 B");
        assert_eq!(fmt_size(1023), "1023 B");
        assert_eq!(fmt_size(1536), "1.5 KB");
        assert_eq!(fmt_size(150 * 1024 * 1024), "150 MB");
        assert_eq!(fmt_size(13 * 1024 * 1024 * 1024), "13.0 GB");
        assert_eq!(fmt_size(1024 * 1024 * 1024 - 1), "1.0 GB");
        assert_eq!(fmt_count(1234567), "1,234,567");
        assert_eq!(fmt_count(12), "12");
    }

    #[test]
    fn removing_updates_every_parent() {
        let mut inner = leaf("inner", 0);
        inner.kind = Kind::Dir;
        inner.children = vec![leaf("a", 10), leaf("b", 5)];
        inner.size = 15;
        inner.files = 2;
        let mut root = leaf("root", 0);
        root.kind = Kind::Dir;
        root.children = vec![inner, leaf("c", 1)];
        root.size = 16;
        root.files = 3;
        let gone = remove(&mut root, &[0, 0]).unwrap();
        assert_eq!(&*gone.name, "a");
        assert_eq!((root.size, root.files), (6, 2));
        assert_eq!(root.children[0].size, 5);
        assert!(remove(&mut root, &[]).is_none());
    }

    #[test]
    fn items_are_found_again_after_a_sort() {
        let mut root = leaf("root", 3);
        root.kind = Kind::Dir;
        root.children = vec![leaf("a", 1), leaf("b", 2)];
        let b = names(&root, &[1]);
        resort(&mut root, &[]);
        assert_eq!(find(&root, &b), vec![0]);
        assert_eq!(find(&root, &["b".into(), "gone".into()]), vec![0], "falls back to the folder that's left");
    }

    #[test]
    fn paths_follow_a_removal() {
        let fix = |p: &[u32], removed: &[u32]| {
            let mut p = p.to_vec();
            adjust_after_remove(&mut p, removed);
            p
        };
        assert_eq!(fix(&[0, 1], &[0, 1]), vec![0], "the removed item goes to its parent");
        assert_eq!(fix(&[0, 1, 4], &[0, 1]), vec![0], "so does anything inside it");
        assert_eq!(fix(&[0, 2, 3], &[0, 1]), vec![0, 1, 3], "later siblings move up");
        assert_eq!(fix(&[0, 0], &[0, 1]), vec![0, 0], "earlier ones stay");
        assert_eq!(fix(&[1, 5], &[0, 1]), vec![1, 5], "other branches stay");
    }
}
