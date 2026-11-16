//! Windows only: some folders (other users, System Volume Information, parts of Windows) can only
//! be measured by an administrator, so DiskSage offers to restart itself elevated.

#[cfg(windows)]
pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let mut el: TOKEN_ELEVATION = std::mem::zeroed();
        let mut ret = 0u32;
        let ok = GetTokenInformation(tok, TokenElevation, (&raw mut el).cast(), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut ret);
        CloseHandle(tok);
        ok != 0 && el.TokenIsElevated != 0
    }
}

/// Starts an elevated copy that scans `path`. The caller closes this one when it returns Ok.
#[cfg(windows)]
pub fn relaunch(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // A trailing backslash would escape the closing quote ("C:\" -> C:" ), so drop it.
    let arg = format!("\"{}\"", path.display().to_string().trim_end_matches('\\'));
    let (exe, arg, verb) = (wide(exe.as_os_str()), wide(arg.as_ref()), wide("runas".as_ref()));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), exe.as_ptr(), arg.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    if r as isize > 32 { Ok(()) } else { Err("Windows didn't start the administrator copy (was the prompt cancelled?)".into()) }
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    true
}

#[cfg(not(windows))]
pub fn relaunch(_path: &std::path::Path) -> Result<(), String> {
    Err("Only needed on Windows".into())
}
