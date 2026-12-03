use std::sync::mpsc;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

/// Calls `pressed` whenever the given function key is pressed, whatever window is in front.
/// Fails when another program already uses that key.
pub fn watch_function_key(number: u32, pressed: impl Fn() + Send + 'static) -> Result<(), String> {
    let (tell, told) = mpsc::channel();
    std::thread::spawn(move || {
        // Hotkeys belong to the thread that registers them, so it stays and listens.
        let ok = unsafe { RegisterHotKey(None, 1, MOD_NOREPEAT, 0x6f + number) };
        let _ = tell.send(ok.map_err(|e| e.message().to_string()));
        let mut m = MSG::default();
        while unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
            if m.message == WM_HOTKEY {
                pressed();
            }
        }
    });
    told.recv().map_err(|e| e.to_string())?.map_err(|e| format!("F{number} is used by another program: {}", e.trim()))
}
