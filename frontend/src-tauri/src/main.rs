// Embedded desktop builds are opened directly, including local acceptance builds.
#![cfg_attr(
    all(windows, any(feature = "custom-protocol", not(debug_assertions))),
    windows_subsystem = "windows"
)]

mod host_compatibility;

fn main() {
    match ylmcl_desktop::launch_from_args(std::env::args().collect()) {
        Ok(Some(code)) => std::process::exit(code),
        Ok(None) => {}
        Err(error) => {
            report_error("YLMCL · 游戏启动失败", &error.to_string());
            std::process::exit(1);
        }
    }
    if let Err(error) = host_compatibility::configure(std::env::args()) {
        report_startup_error(&format!("宿主兼容模式初始化失败：{error}"));
        std::process::exit(1);
    }
    if let Err(error) = ylmcl_desktop::run() {
        report_startup_error(&error.to_string());
        std::process::exit(1);
    }
}

fn report_startup_error(error: &str) {
    report_error("YLMCL · 启动失败", &format!(
        "YLMCL 无法启动。\n\n{error}\n\n如果提示缺少 WebView2，请安装 Microsoft Edge WebView2 Runtime 后重试。\n官方下载：https://developer.microsoft.com/microsoft-edge/webview2/"
    ));
}

#[cfg(windows)]
fn report_error(title: &str, message: &str) {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(window: *mut c_void, text: *const u16, title: *const u16, flags: u32)
            -> i32;
    }

    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: both UTF-16 strings are NUL-terminated and live for the call.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), 0x10);
    }
}

#[cfg(not(windows))]
fn report_error(title: &str, message: &str) {
    eprintln!("{title}: {message}");
}
