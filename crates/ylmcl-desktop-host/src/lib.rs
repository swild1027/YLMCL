//! Shared native desktop facilities. The GPUI view does not own the
//! signed suite's trust decision or server process.
pub mod distribution;
pub mod launch_script;
pub mod suite_creation;
pub mod suite_install;
pub mod suite_resources;

#[cfg(windows)]
mod game_window;
#[cfg(windows)]
pub use game_window::game_window_visible;
pub mod suite;

#[cfg(windows)]
pub mod pointer;

// Keep the desktop entry point stable. The same policy guards the CLI output
// and is rechecked before a native browser or clipboard handoff.
pub use ylmcl_app::is_microsoft_device_page;
#[cfg(windows)]
pub mod device_clipboard;
