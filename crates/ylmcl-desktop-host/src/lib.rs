//! Shared native desktop facilities. Neither the WebView host nor GPUI owns the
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

/// Device-login handoff is shell-owned but shares a single allowlist. Never
/// dispatch an arbitrary URL supplied by an auth response to the OS.
pub fn is_microsoft_device_page(uri: &str) -> bool {
    matches!(
        uri,
        "https://www.microsoft.com/link"
            | "https://microsoft.com/link"
            | "https://www.microsoft.com/devicelogin"
            | "https://microsoft.com/devicelogin"
    )
}
#[cfg(windows)]
pub mod device_clipboard;
