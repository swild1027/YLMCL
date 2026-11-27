use std::sync::atomic::{AtomicBool, Ordering};

use std::{path::PathBuf, sync::atomic::AtomicUsize};
use tauri::Manager;

pub(crate) struct GameWindows {
    active: AtomicUsize,
    parked: AtomicBool,
    profile: Option<PathBuf>,
}

impl GameWindows {
    pub fn new(profile: Option<PathBuf>) -> Self {
        Self {
            active: AtomicUsize::new(0),
            parked: AtomicBool::new(false),
            profile,
        }
    }
    pub fn parked(&self) -> bool {
        self.parked.load(Ordering::Acquire)
    }
}

pub(crate) fn watch_game(app: tauri::AppHandle, mut settled: tokio::sync::oneshot::Receiver<()>) {
    if settled.try_recv().is_ok() {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = handle.state::<GameWindows>();
        if handle.state::<super::Closing>().0.load(Ordering::Acquire) != 0 {
            return;
        }
        state.active.fetch_add(1, Ordering::AcqRel);
        if let Some(window) = handle
            .get_webview_window("main")
            .filter(|_| !state.parked())
        {
            state.parked.store(true, Ordering::Release);
            if let Err(error) = window.destroy() {
                state.parked.store(false, Ordering::Release);
                eprintln!("destroy game launcher window: {error}");
            }
        }
        let app = handle;
        tauri::async_runtime::spawn(async move {
            let _ = settled.await;
            let state = app.state::<GameWindows>();
            if state.active.fetch_sub(1, Ordering::AcqRel) != 1 || !state.parked() {
                return;
            }
            // WM_DESTROY removes the old main label before it can be used again.
            while app.get_webview_window("main").is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                if !state.parked() || state.active.load(Ordering::Acquire) != 0 {
                    return;
                }
            }
            let config = &app.config().app.windows[0];
            let result =
                tauri::WebviewWindowBuilder::from_config(&app, config).and_then(|mut builder| {
                    if let Some(dir) = state.profile.clone() {
                        builder = builder.data_directory(dir);
                    }
                    builder.build()
                });
            state.parked.store(false, Ordering::Release);
            if let Err(error) = result {
                eprintln!("restore launcher window: {error}");
                app.exit(1);
            }
        });
    });
}

pub(crate) fn reclaim() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32EmptyWorkingSet(process: *mut std::ffi::c_void) -> i32;
    }
    // SAFETY: both calls act on the current process, after WebView teardown.
    unsafe {
        libmimalloc_sys::mi_collect(true);
        K32EmptyWorkingSet(GetCurrentProcess());
    }
}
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
