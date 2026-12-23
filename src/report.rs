//! `DiskSage --report <folder>`: scans without a window and prints what it found as plain text.

use crate::advice::{self, Level};
use crate::disks;
use crate::scan::{self, ScanResult};
use crate::tree::{self, fmt_count, fmt_size};
use std::fmt::Write;
use std::io::Write as _;
use std::path::Path;

pub fn run(path: &Path, stay_on_drive: bool) -> i32 {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if let Err(e) = std::fs::metadata(&path) {
        eprintln!("DiskSage can't open {}: {e}", path.display());
        return 1;
    }
    let same_drive = disks::same_drive(&path, &disks::list());
    let r = scan::with_deep_stack(|| scan::scan(&path, &scan::Options { stay_on_drive, same_drive }, &scan::Progress::default()));
    // Not `print!`: that panics when the reader stops early, as in `| head`.
    let mut out = std::io::stdout();
    match out.write_all(text(&r).as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            eprintln!("DiskSage couldn't write the report: {e}");
            1
        }
        _ => 0,
    }
}

pub fn text(r: &ScanResult) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "DiskSage report for {}", r.root_path.display());
    let _ = writeln!(
        s,
        "{} in {} files, scanned in {:.1} s{}",
        fmt_size(r.root.size),
        fmt_count(r.root.files),
        r.elapsed.as_secs_f64(),
        if r.errors > 0 { format!(" ({} folders couldn't be read)", fmt_count(r.errors)) } else { String::new() }
    );

    let _ = writeln!(s, "\nBiggest items here:");
    for c in r.root.children.iter().take(15) {
        let level = c.level();
        let title = c.rule.map_or("", |id| advice::rule(id).title);
        let _ = writeln!(s, "  {:>9}  {:<40} {:<17} {}", fmt_size(c.size), clip(&c.name, 40), level.label(), title);
    }

    let (safe, tool) = totals(r);
    let _ = writeln!(s, "\nSuggestions: about {} safe to delete, up to {} more with the right tool", fmt_size(safe), fmt_size(tool));
    for sg in r.suggestions.iter().take(25) {
        let rule = advice::rule(sg.rule);
        let p = tree::full_path(&r.root_path, &r.root, &sg.path);
        let _ = writeln!(s, "  {:>9}  {:<17} {:<32} {}", fmt_size(sg.size), rule.level.label(), rule.title, p.display());
    }

    let _ = writeln!(s, "\nBiggest files:");
    for (p, size) in r.largest.iter().take(15) {
        let n = r.root.get(p).unwrap();
        let _ = writeln!(s, "  {:>9}  {:<17} {}", fmt_size(*size), n.level().label(), tree::full_path(&r.root_path, &r.root, p).display());
    }

    let _ = writeln!(s, "\nFile types:");
    for t in r.types.iter().take(10) {
        let ext = if t.ext.is_empty() { "(none)".to_string() } else { format!(".{}", t.ext) };
        let _ = writeln!(s, "  {:>9}  {:<12} {} files", fmt_size(t.bytes), ext, fmt_count(t.files));
    }
    s
}

/// Bytes the suggestions could free: (safe to delete, needs a tool).
pub fn totals(r: &ScanResult) -> (u64, u64) {
    r.suggestions.iter().fold((0, 0), |(safe, tool), sg| match advice::rule(sg.rule).level {
        Level::Safe => (safe + sg.size, tool),
        _ => (safe, tool + sg.size),
    })
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).chain(['…']).collect() }
}
