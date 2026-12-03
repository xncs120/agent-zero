//! Lists, captures and clicks windows on Windows.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    /// The window handle. Fits in a JavaScript number.
    pub id: i64,
    pub title: String,
    pub exe: String,
    /// Size of the area the game draws in, without title bar and borders.
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
    /// Whether the game runs as administrator. None when Windows won't say.
    pub elevated: Option<bool>,
}

/// A screenshot of a window's client area.
pub struct Shot {
    pub width: u32,
    pub height: u32,
    /// Packed BGRA, no padding.
    pub bgra: Vec<u8>,
    pub ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClickMethod {
    /// Brings the game to the front and moves the real mouse.
    Normal,
    /// Sends messages to the window and leaves the mouse alone. Many games ignore these.
    Background,
}

#[cfg(windows)]
mod admin;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod hotkey;
#[cfg(windows)]
mod input;
#[cfg(windows)]
mod list;

#[cfg(windows)]
pub use {
    admin::{is_elevated, restart_as_admin, wait_for_previous},
    capture::{Capturer, capture_once},
    hotkey::watch_function_key,
    input::{click, drag, press_key},
    list::{find_window, list_windows, window_info},
};
