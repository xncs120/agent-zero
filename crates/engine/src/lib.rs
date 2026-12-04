//! Reads a game's screen, checks scripts and runs them. No platform code, and no knowledge of any
//! game: that lives in the game's folder.
//!
//! Screens come in many sizes, so everything is compared at one size: the "work size", where the
//! shorter side of the screen is 720 pixels. Images are stored at that size, and results are
//! converted back to real screen pixels.

mod find;
mod frame;
pub mod library;
mod matcher;
pub mod place;
mod rename;
pub mod run;
mod scale;
pub mod script;
pub mod spec;
pub mod yaml;

pub use find::{Found, Look, MIN_COLOUR, MIN_SCORE, PictureError, Target, changed_fraction, load_rgba, save_crop, save_rgba};
pub use frame::{Frame, Gray, Layout, Rect};
pub use library::Library;
pub use matcher::{Hit, Matcher, Needle, NeedleError};
pub use scale::{WORK, WorkSize};
