use std::sync::atomic::{AtomicBool, Ordering};

use tauri::Manager;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::Interface;

pub(super) fn on_resize(window: &tauri::Window, previous: &AtomicBool) {
    let Ok(minimized) = window.is_minimized() else {
        return;
    };
    if minimized == previous.swap(minimized, Ordering::Relaxed) {
        return;
    }
    let Some(webview) = window.get_webview_window(window.label()) else {
        return;
    };
    let _ = webview.with_webview(move |platform| {
        // SAFETY: Tauri runs this callback on the WebView's owning UI thread.
        // The hint is optional on older installed WebView2 runtimes.
        unsafe {
            let Ok(core) = platform
                .controller()
                .CoreWebView2()
                .and_then(|core| core.cast::<ICoreWebView2_19>())
            else {
                return;
            };
            let level = if minimized {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    });
}
