//! What DiskSage lets you do with an item, and doing it. Nothing is ever deleted outright: items
//! go to the Recycle Bin / Trash, so a mistake can be undone.

use crate::advice::{self, Act, Level};
use crate::tree::{Kind, Node};
use std::path::PathBuf;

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
            let out = items
                .into_iter()
                .map(|(tree_path, path, bytes)| Outcome { tree_path, bytes, error: trash::delete(&path).err().map(|e| e.to_string()) })
                .collect();
            *s.lock().unwrap() = Some(out);
        })
        .expect("trash thread");
    slot
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: Kind, rule: Option<&str>, own: bool) -> Node {
        let rule = rule.map(|t| advice::RULES.iter().position(|r| r.title == t).unwrap() as advice::RuleId);
        Node { name: "x".into(), size: 1, files: 1, modified: 0, children: vec![], kind, rule, own_rule: own, expanded: false }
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
