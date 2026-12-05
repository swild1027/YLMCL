//! Shared native desktop facilities. Neither the WebView host nor GPUI owns the
//! signed suite's trust decision or server process.
pub mod suite_install;

#[cfg(windows)]
mod game_window;
#[cfg(windows)]
pub use game_window::game_window_visible;
pub mod suite;

#[cfg(windows)]
pub mod pointer;
