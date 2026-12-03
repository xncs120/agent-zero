use crate::ClickMethod;
use crate::admin::is_elevated;
use crate::list::{client_size, handle, window_info};
use std::mem::size_of;
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC,
    MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, MapVirtualKeyW, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetForegroundWindow, IsIconic, PostMessageW, SetCursorPos, SetForegroundWindow, WA_ACTIVE, WM_ACTIVATE, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WindowFromPoint,
};

const MK_LBUTTON: usize = 1;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// The window, when input can reach it.
fn ready(id: i64) -> Result<HWND, String> {
    let hwnd = handle(id)?;
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return Err("The game is minimised.".into());
    }
    // Windows drops input sent to a program with more rights than the sender, without any error.
    if window_info(id)?.elevated == Some(true) && !is_elevated() {
        return Err("The game runs as administrator, so Agent Zero must too. Use \"Restart as administrator\".".into());
    }
    Ok(hwnd)
}

fn inside(hwnd: HWND, x: i32, y: i32) -> Result<(), String> {
    let (w, h) = client_size(hwnd);
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { Err("The spot is outside the game window.".into()) } else { Ok(()) }
}

/// Presses a spot in the window's client area for a while.
pub fn click(id: i64, x: i32, y: i32, hold: Duration, method: ClickMethod) -> Result<(), String> {
    let hwnd = ready(id)?;
    inside(hwnd, x, y)?;
    match method {
        ClickMethod::Normal => {
            aim(hwnd, x, y)?;
            button(MOUSEEVENTF_LEFTDOWN)?;
            sleep(hold.max(ms(40)));
            button(MOUSEEVENTF_LEFTUP)
        }
        ClickMethod::Background => {
            mouse_message(hwnd, WM_ACTIVATE, x, y)?;
            mouse_message(hwnd, WM_MOUSEMOVE, x, y)?;
            sleep(ms(40));
            mouse_message(hwnd, WM_LBUTTONDOWN, x, y)?;
            sleep(hold.max(ms(40)));
            mouse_message(hwnd, WM_LBUTTONUP, x, y)
        }
    }
}

/// Drags from one spot to another.
pub fn drag(id: i64, from: (i32, i32), to: (i32, i32), time: Duration, method: ClickMethod) -> Result<(), String> {
    let hwnd = ready(id)?;
    inside(hwnd, from.0, from.1)?;
    inside(hwnd, to.0, to.1)?;
    let parts = (time.as_millis() / 12).clamp(4, 400) as i32;
    let at = |i: i32| (from.0 + (to.0 - from.0) * i / parts, from.1 + (to.1 - from.1) * i / parts);
    let pause = time / parts as u32;
    match method {
        ClickMethod::Normal => {
            aim(hwnd, from.0, from.1)?;
            button(MOUSEEVENTF_LEFTDOWN)?;
            sleep(ms(60));
            // Whatever happens, the button must come up again.
            let mut res = Ok(());
            for i in 1..=parts {
                let mut p = POINT { x: at(i).0, y: at(i).1 };
                unsafe {
                    let _ = ClientToScreen(hwnd, &mut p);
                    res = SetCursorPos(p.x, p.y).map_err(|e| format!("Windows refused to move the mouse: {}", e.message()));
                }
                if res.is_err() {
                    break;
                }
                sleep(pause);
            }
            sleep(ms(120)); // stand still at the end, or lists keep rolling
            button(MOUSEEVENTF_LEFTUP).and(res)
        }
        ClickMethod::Background => {
            mouse_message(hwnd, WM_ACTIVATE, from.0, from.1)?;
            mouse_message(hwnd, WM_MOUSEMOVE, from.0, from.1)?;
            mouse_message(hwnd, WM_LBUTTONDOWN, from.0, from.1)?;
            for i in 1..=parts {
                mouse_message(hwnd, WM_MOUSEMOVE, at(i).0, at(i).1)?;
                sleep(pause);
            }
            sleep(ms(120));
            mouse_message(hwnd, WM_LBUTTONUP, to.0, to.1)
        }
    }
}

/// Moves the mouse to a spot in the game and makes sure a click would land there.
fn aim(hwnd: HWND, x: i32, y: i32) -> Result<(), String> {
    bring_to_front(hwnd)?;
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut p);
        // Never click something else that happens to lie on top of the game.
        if GetAncestor(WindowFromPoint(p), GA_ROOT) != hwnd {
            return Err("Another window covers that spot, so nothing was clicked.".into());
        }
        SetCursorPos(p.x, p.y).map_err(|e| format!("Windows refused to move the mouse: {}", e.message()))?;
        sleep(ms(80)); // games need a moment to notice the new position
        let mut now = POINT::default();
        let _ = GetCursorPos(&mut now);
        if (now.x - p.x).abs() > 2 || (now.y - p.y).abs() > 2 || GetForegroundWindow() != hwnd {
            return Err("The mouse or the active window changed just before the click, so nothing was clicked.".into());
        }
    }
    Ok(())
}

fn button(flags: MOUSE_EVENT_FLAGS) -> Result<(), String> {
    send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } })
}

fn send(input: INPUT) -> Result<(), String> {
    let sent = unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    if sent == 1 { Ok(()) } else { Err("Windows blocked the input.".into()) }
}

fn mouse_message(hwnd: HWND, msg: u32, x: i32, y: i32) -> Result<(), String> {
    let at = LPARAM(((y as isize) << 16) | (x as isize & 0xffff));
    let (w, l) = match msg {
        WM_ACTIVATE => (WA_ACTIVE as usize, LPARAM(0)),
        WM_LBUTTONDOWN => (MK_LBUTTON, at),
        _ => (0, at),
    };
    post(hwnd, msg, w, l)
}

fn post(hwnd: HWND, msg: u32, w: usize, l: LPARAM) -> Result<(), String> {
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(w), l) }.map_err(|e| format!("Windows blocked the background input: {}", e.message()))
}

/// The key's number, and whether it is one of the "extended" keys.
fn key_code(name: &str) -> Option<(u16, bool)> {
    let code = match name {
        "esc" => (0x1b, false),
        "enter" => (0x0d, false),
        "space" => (0x20, false),
        "tab" => (0x09, false),
        "backspace" => (0x08, false),
        "shift" => (0x10, false),
        "ctrl" => (0x11, false),
        "alt" => (0x12, false),
        "pageup" => (0x21, true),
        "pagedown" => (0x22, true),
        "end" => (0x23, true),
        "home" => (0x24, true),
        "left" => (0x25, true),
        "up" => (0x26, true),
        "right" => (0x27, true),
        "down" => (0x28, true),
        "insert" => (0x2d, true),
        "delete" => (0x2e, true),
        _ => {
            let b = name.as_bytes();
            match b {
                [c] if c.is_ascii_alphanumeric() => (c.to_ascii_uppercase() as u16, false),
                [b'f', rest @ ..] => {
                    let n: u16 = std::str::from_utf8(rest).ok()?.parse().ok()?;
                    if !(1..=24).contains(&n) {
                        return None;
                    }
                    (0x6f + n, false)
                }
                _ => return None,
            }
        }
    };
    Some(code)
}

/// Presses a key, named in small letters.
pub fn press_key(id: i64, key: &str, hold: Duration, method: ClickMethod) -> Result<(), String> {
    let (vk, extended) = key_code(key).ok_or_else(|| format!("The key '{key}' does not exist on a PC."))?;
    let hwnd = ready(id)?;
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
    let hold = hold.max(ms(30));
    match method {
        ClickMethod::Normal => {
            bring_to_front(hwnd)?;
            let event = |up: bool| {
                let mut flags = KEYEVENTF_SCANCODE;
                if extended {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                if up {
                    flags |= KEYEVENTF_KEYUP;
                }
                let ki = KEYBDINPUT { wScan: scan as u16, dwFlags: KEYBD_EVENT_FLAGS(flags.0), ..Default::default() };
                send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } })
            };
            event(false)?;
            sleep(hold);
            event(true)
        }
        ClickMethod::Background => {
            let l = 1 | (scan as isize) << 16 | (extended as isize) << 24;
            mouse_message(hwnd, WM_ACTIVATE, 0, 0)?;
            post(hwnd, WM_KEYDOWN, vk as usize, LPARAM(l))?;
            sleep(hold);
            post(hwnd, WM_KEYUP, vk as usize, LPARAM(l | 1 << 30 | 1 << 31))
        }
    }
}

fn bring_to_front(hwnd: HWND) -> Result<(), String> {
    let start = Instant::now();
    while unsafe { GetForegroundWindow() } != hwnd {
        if start.elapsed() > ms(1500) {
            return Err("Windows did not let the game come to the front. Click the game once, then try again.".into());
        }
        let _ = unsafe { SetForegroundWindow(hwnd) };
        sleep(ms(100));
    }
    sleep(ms(200)); // let the game take the focus
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::key_code;

    #[test]
    fn keys_have_codes() {
        for (name, code) in [("v", 0x56), ("1", 0x31), ("f1", 0x70), ("f10", 0x79), ("f24", 0x87), ("esc", 0x1b), ("up", 0x26)] {
            assert_eq!(key_code(name).map(|k| k.0), Some(code), "{name}");
        }
        for name in ["", "f0", "f25", "fx", "back", "ab"] {
            assert_eq!(key_code(name), None, "{name}");
        }
    }
}
