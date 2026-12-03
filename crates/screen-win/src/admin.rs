use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

fn token_elevated(process: HANDLE) -> windows::core::Result<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0;
        let res = GetTokenInformation(token, TokenElevation, Some(&mut info as *mut _ as *mut _), size_of::<TOKEN_ELEVATION>() as u32, &mut len);
        let _ = CloseHandle(token);
        res?;
        Ok(info.TokenIsElevated != 0)
    }
}

/// Whether this app runs as administrator.
pub fn is_elevated() -> bool {
    token_elevated(unsafe { GetCurrentProcess() }).unwrap_or(false)
}

pub(crate) fn process_elevated(pid: u32) -> Option<bool> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let res = token_elevated(process);
        let _ = CloseHandle(process);
        match res {
            Ok(v) => Some(v),
            // A normal app may not look at an administrator's process.
            Err(e) if e.code() == E_ACCESSDENIED && !is_elevated() => Some(true),
            Err(_) => None,
        }
    }
}

const AFTER: &str = "--after";

/// Call this first. A copy started by [`restart_as_admin`] waits until the old one is gone, because
/// the two would fight over the web view's files.
pub fn wait_for_previous() {
    let args: Vec<String> = std::env::args().collect();
    let Some(pid) = args.iter().position(|a| a == AFTER).and_then(|i| args.get(i + 1)?.parse().ok()) else {
        return;
    };
    unsafe {
        if let Ok(old) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(old, 8000);
            let _ = CloseHandle(old);
        }
    }
    // The web view's own processes end a moment after the app.
    std::thread::sleep(std::time::Duration::from_millis(1200));
}

/// Starts a second copy of this app as administrator. The caller should close this copy on success.
pub fn restart_as_admin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = HSTRING::from(exe.as_os_str());
    let args = HSTRING::from(format!("{AFTER} {}", std::process::id()));
    let res = unsafe { ShellExecuteW(None, w!("runas"), &exe, &args, PCWSTR::null(), SW_SHOWNORMAL) };
    // ShellExecute reports success as any value above 32.
    if res.0 as isize > 32 { Ok(()) } else { Err("Windows did not start the app as administrator.".into()) }
}
