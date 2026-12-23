#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod advice;
mod app;
mod demo;
mod disks;
mod elevate;
mod report;
mod scan;
mod system_accent;
mod theme;
mod tree;
mod treemap;

use std::ffi::OsString;
use std::path::PathBuf;

fn main() {
    // Not `args()`: that panics when a folder's name isn't valid Unicode.
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        attach_console();
        println!(
            "DiskSage {}: finds what fills your disk and tells you what is safe to delete.\n\n\
             Usage:\n  DiskSage [folder]            open the window (and scan the folder)\n  \
             DiskSage --report <folder>   print a text report instead\n\n\
             Options:\n  --all-drives   also count other drives mounted inside the folder\n  \
             --demo, --theme light|dark, --size WxH, --tab folders|map|suggestions|files|types, --select a/b/c",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }
    let stay_on_drive = !args.iter().any(|a| a == "--all-drives");
    if args.iter().any(|a| a == "--report") {
        attach_console();
        let path = folder_arg(&args).unwrap_or_else(|| PathBuf::from("."));
        std::process::exit(report::run(&path, stay_on_drive));
    }
    app::run(args);
}

/// The folder given on the command line: the first argument that is neither an option nor the value
/// of one.
fn folder_arg(args: &[OsString]) -> Option<PathBuf> {
    let takes_value = |a: &OsString| ["--theme", "--size", "--tab", "--select"].iter().any(|f| a == f);
    let is_option = |a: &OsString| a.to_string_lossy().starts_with("--");
    let i = (0..args.len()).find(|&i| !is_option(&args[i]) && (i == 0 || !takes_value(&args[i - 1])))?;
    Some(disks::drive_root(PathBuf::from(&args[i])))
}

/// A windowed Windows program has no console; borrow the one it was started from for text output.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_found_between_options() {
        let find = |a: &[&str]| folder_arg(&a.iter().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(find(&["--report", "--all-drives", "/data"]), Some("/data".into()));
        assert_eq!(find(&["--report", "/data", "--all-drives"]), Some("/data".into()));
        assert_eq!(find(&["--theme", "dark"]), None);
        assert_eq!(find(&["--theme", "dark", "/data"]), Some("/data".into()));
    }

    /// What Windows shows under the exe's Properties.
    #[test]
    fn the_windows_details_have_the_current_version() {
        let rc = include_str!("../assets/DiskSage.rc");
        let v = env!("CARGO_PKG_VERSION");
        assert_eq!(rc.matches(&format!("\"{v}\"")).count(), 2);
        assert_eq!(rc.matches(&format!("VERSION {},0", v.replace('.', ","))).count(), 2);
    }
}
