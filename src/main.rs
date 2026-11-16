#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod advice;
mod app;
mod demo;
mod elevate;
mod report;
mod scan;
mod system_accent;
mod theme;
mod tree;
mod treemap;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
    if let Some(i) = args.iter().position(|a| a == "--report") {
        attach_console();
        let path = args.get(i + 1).map_or_else(|| PathBuf::from("."), PathBuf::from);
        std::process::exit(report::run(&path, stay_on_drive));
    }
    app::run(args);
}

/// A windowed Windows program has no console; borrow the one it was started from for text output.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}
