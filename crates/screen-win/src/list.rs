use crate::WindowInfo;
use crate::admin::process_elevated;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetClientRect, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

pub(crate) fn handle(id: i64) -> Result<HWND, String> {
    let hwnd = HWND(id as isize as *mut _);
    if unsafe { IsWindow(Some(hwnd)) }.as_bool() { Ok(hwnd) } else { Err("That window is closed. Refresh the list.".into()) }
}

pub(crate) fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    ((r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32)
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn exe_name(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        match res {
            Ok(()) => String::from_utf16_lossy(&buf[..len as usize]).rsplit('\\').next().unwrap_or_default().to_string(),
            Err(_) => String::new(),
        }
    }
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn info(hwnd: HWND) -> WindowInfo {
    let pid = pid_of(hwnd);
    let (width, height) = client_size(hwnd);
    WindowInfo {
        id: hwnd.0 as isize as i64,
        title: title(hwnd),
        exe: exe_name(pid),
        width,
        height,
        minimized: unsafe { IsIconic(hwnd) }.as_bool(),
        elevated: process_elevated(pid),
    }
}

pub fn window_info(id: i64) -> Result<WindowInfo, String> {
    handle(id).map(info)
}

/// Normal app windows, biggest first. Leaves out this app's own windows.
pub fn list_windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        BOOL(1)
    }
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize)) };
    let me = unsafe { GetCurrentProcessId() };
    let mut out: Vec<WindowInfo> = all
        .into_iter()
        .filter(|h| unsafe {
            if !IsWindowVisible(*h).as_bool() || GetWindowLongW(*h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
                return false;
            }
            let mut cloaked = 0u32; // hidden store apps and other virtual desktops
            let _ = DwmGetWindowAttribute(*h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, size_of::<u32>() as u32);
            cloaked == 0 && pid_of(*h) != me
        })
        .map(info)
        .filter(|w| !w.title.is_empty() && (w.minimized || (w.width >= 320 && w.height >= 200)))
        .collect();
    out.sort_by_key(|w| std::cmp::Reverse(w.width as u64 * w.height as u64));
    out
}

/// The biggest window of a program, if it is running. `title` narrows it down to titles that contain it.
pub fn find_window(exe: &str, title: Option<&str>) -> Option<WindowInfo> {
    list_windows().into_iter().find(|w| w.exe.eq_ignore_ascii_case(exe) && title.is_none_or(|t| w.title.to_lowercase().contains(&t.to_lowercase())))
}
