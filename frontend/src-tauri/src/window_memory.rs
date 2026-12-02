use std::sync::atomic::{AtomicBool, Ordering};

use std::{
    path::PathBuf,
    sync::{atomic::AtomicUsize, Mutex},
    time::Duration,
};
use tauri::Manager;
use windows::core::BOOL;
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetClientRect, GetWindow, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, GW_OWNER,
    },
};
use ylmcl_contract::LaunchStage;

pub(crate) struct GameWindows {
    active: AtomicUsize,
    parked: AtomicBool,
    profile: Option<PathBuf>,
    restore_route: Mutex<Option<String>>,
}

impl GameWindows {
    pub fn new(profile: Option<PathBuf>) -> Self {
        Self {
            active: AtomicUsize::new(0),
            parked: AtomicBool::new(false),
            profile,
            restore_route: Mutex::new(None),
        }
    }
    pub fn parked(&self) -> bool {
        self.parked.load(Ordering::Acquire)
    }
}

fn game_window_visible(pid: u32) -> bool {
    struct Search {
        pid: u32,
        found: bool,
    }
    unsafe extern "system" fn visit(window: HWND, context: LPARAM) -> BOOL {
        // EnumWindows calls this synchronously with our live search state.
        let search = unsafe { &mut *(context.0 as *mut Search) };
        let mut owner_pid = 0;
        let mut class = [0; 32];
        let mut rect = RECT::default();
        let mut cloaked = 0u32;
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner_pid));
            if owner_pid != search.pid
                || !IsWindowVisible(window).as_bool()
                || IsIconic(window).as_bool()
                || GetWindow(window, GW_OWNER).is_ok()
            {
                return BOOL(1);
            }
            let length = GetClassNameW(window, &mut class).max(0) as usize;
            if !["GLFW30", "LWJGL", "SDL_app", "SunAwtFrame"]
                .iter()
                .any(|name| class[..length].iter().copied().eq(name.encode_utf16()))
                || GetWindowTextLengthW(window) == 0
                || GetClientRect(window, &mut rect).is_err()
                || rect.right - rect.left < 160
                || rect.bottom - rect.top < 120
                || DwmGetWindowAttribute(
                    window,
                    DWMWA_CLOAKED,
                    (&mut cloaked as *mut u32).cast(),
                    4,
                )
                .is_err()
                || cloaked != 0
            {
                return BOOL(1);
            }
        }
        search.found = true;
        BOOL(0)
    }
    let mut search = Search { pid, found: false };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&mut search as *mut Search) as isize)) };
    search.found
}

pub(crate) fn watch_game(
    app: tauri::AppHandle,
    pid: u32,
    close_after_window: bool,
    minimize_after_window: bool,
    mut settled: tokio::sync::oneshot::Receiver<()>,
    observe: impl Fn(LaunchStage) + Send + 'static,
) {
    app.state::<GameWindows>()
        .active
        .fetch_add(1, Ordering::AcqRel);
    tauri::async_runtime::spawn(async move {
        let started = tokio::time::Instant::now();
        let mut slow = false;
        let mut previously_visible = false;
        let ready = loop {
            let interval = if slow {
                Duration::from_secs(1)
            } else {
                Duration::from_millis(250)
            };
            tokio::select! {
                biased;
                _ = &mut settled => break false,
                _ = tokio::time::sleep(interval) => {
                    let visible = game_window_visible(pid);
                    if visible && previously_visible { break true; }
                    previously_visible = visible;
                    if !slow && started.elapsed() >= Duration::from_secs(20) {
                        slow = true;
                        observe(LaunchStage::WindowSlow);
                    }
                }
            }
        };
        observe(if ready {
            LaunchStage::WindowReady
        } else {
            LaunchStage::ExitedBeforeWindow
        });
        drop(observe);
        if ready {
            if close_after_window {
                let (done, parked) = tokio::sync::oneshot::channel();
                let handle = app.clone();
                if app
                    .run_on_main_thread(move || {
                        let state = handle.state::<GameWindows>();
                        if state.active.load(Ordering::Acquire) == 1
                            && !state.parked()
                            && handle.state::<super::Closing>().0.load(Ordering::Acquire) == 0
                            && game_window_visible(pid)
                        {
                            if let Some(window) = handle.get_webview_window("main") {
                                let route = window
                                    .url()
                                    .ok()
                                    .and_then(|url| url.fragment().map(str::to_owned));
                                *state.restore_route.lock().unwrap() = route;
                                state.parked.store(true, Ordering::Release);
                                if let Err(error) = window.destroy() {
                                    state.parked.store(false, Ordering::Release);
                                    state.restore_route.lock().unwrap().take();
                                    eprintln!("destroy game launcher window: {error}");
                                }
                            }
                        }
                        let _ = done.send(());
                    })
                    .is_ok()
                {
                    let _ = parked.await;
                }
            } else if minimize_after_window {
                let window = app.get_webview_window("main");
                let minimized_here = window
                    .as_ref()
                    .is_some_and(|w| matches!(w.is_minimized(), Ok(false)) && w.minimize().is_ok());
                let _ = (&mut settled).await;
                if minimized_here {
                    if let Some(w) = window.filter(|w| w.is_minimized().unwrap_or(false)) {
                        let _ = w.unminimize();
                    }
                }
            }
            if close_after_window || !minimize_after_window {
                let _ = settled.await;
            }
        }
        let state = app.state::<GameWindows>();
        if state.active.fetch_sub(1, Ordering::AcqRel) != 1 || !state.parked() {
            return;
        }
        while app.get_webview_window("main").is_some() {
            tokio::time::sleep(Duration::from_millis(25)).await;
            if !state.parked() || state.active.load(Ordering::Acquire) != 0 {
                return;
            }
        }
        let config = &app.config().app.windows[0];
        let route = state.restore_route.lock().unwrap().take();
        let result =
            tauri::WebviewWindowBuilder::from_config(&app, config).and_then(|mut builder| {
                if let Some(dir) = state.profile.clone() {
                    builder = builder.data_directory(dir);
                }
                if let Some(route) = route {
                    let route = serde_json::Value::String(route);
                    builder = builder.initialization_script(format!(
                        "if (window === window.top) location.hash = {route};"
                    ));
                }
                builder.build()
            });
        state.parked.store(false, Ordering::Release);
        if let Err(error) = result {
            eprintln!("restore launcher window: {error}");
            app.exit(1);
        }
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
/// Observe only our foreground client area; never hook desktop-wide input.
#[cfg(windows)]
fn cursor_if_foreground(raw_hwnd: isize) -> Result<Option<(i32, i32)>, String> {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::ScreenToClient,
        UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow},
    };
    let hwnd = HWND(raw_hwnd as *mut _);
    let mut point = POINT::default();
    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return Ok(None);
        }
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return Err("前台窗口正在切换".into());
        }
        if foreground != hwnd {
            return Ok(None);
        }
        GetCursorPos(&mut point).map_err(|e| e.to_string())?;
        if !ScreenToClient(hwnd, &mut point).as_bool() {
            return Err("无法读取窗口内的鼠标位置".into());
        }
        if GetForegroundWindow() != hwnd {
            return Ok(None);
        }
    }
    Ok(Some((point.x, point.y)))
}

#[tauri::command]
pub async fn foreground_cursor(
    window: tauri::WebviewWindow,
    previous: Option<(i32, i32)>,
) -> Result<Option<(i32, i32)>, String> {
    #[cfg(windows)]
    {
        if window.label() != "main" {
            return Ok(None);
        }
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        let started = std::time::Instant::now();
        loop {
            let point = cursor_if_foreground(hwnd)?;
            let elapsed = started.elapsed();
            if point.is_none() || point != previous || elapsed >= Duration::from_millis(160) {
                return Ok(point);
            }
            // This wait yields to the runtime. No thread, listener or timer survives
            // the bounded request, even if its originating WebView is destroyed.
            let delay = if elapsed < Duration::from_millis(48) {
                8
            } else {
                20
            };
            let remaining = Duration::from_millis(160).saturating_sub(elapsed);
            tokio::time::sleep(Duration::from_millis(delay).min(remaining)).await;
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, previous);
        Ok(None)
    }
}
