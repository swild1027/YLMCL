// Embedded desktop builds are opened directly, including local acceptance builds.
#![cfg_attr(
    all(windows, any(feature = "custom-protocol", not(debug_assertions))),
    windows_subsystem = "windows"
)]

mod host_compatibility;
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    match ylmcl_desktop::launch_from_args(std::env::args().collect()) {
        Ok(Some(code)) => std::process::exit(code),
        Ok(None) => {}
        Err(error) => {
            let action = error
                .downcast_ref::<ylmcl_contract::CommandError>()
                .map(|error| match error.code {
                    ylmcl_contract::ErrorCode::JavaNotFound => {
                        "找不到此游戏需要的 Java。请在「Java 环境」检查或安装后重试。"
                    }
                    ylmcl_contract::ErrorCode::NetworkFailed => {
                        "启动准备时无法完成网络请求。请检查网络后重试。"
                    }
                    _ => "请在启动器中检查实例的运行设置和最近的运行日志，再重试。",
                })
                .unwrap_or("请从启动器打开对应实例，检查运行设置后重试。");
            report_error(
                "YLMCL · 游戏启动失败",
                &format!("{action}\n\n技术详情\n{error}"),
            );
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
    let lower = error.to_ascii_lowercase();
    let action = if lower.contains("access is denied") || error.contains("拒绝访问") {
        "启动器无法访问所需文件。请检查数据目录是否可访问，再重新打开启动器。"
    } else if lower.contains("launcher state ")
        && (lower.contains("has an invalid shape")
            || lower.contains("uses unsupported schema_version"))
    {
        "启动器配置格式无效。请备份下方路径中的 launcher.json，检查其配置内容后重试。"
    } else if lower.contains("webview2") {
        "Windows 界面组件未能启动。请修复或安装 Microsoft Edge WebView2 Runtime 后重试。\nhttps://developer.microsoft.com/microsoft-edge/webview2/"
    } else {
        "启动器未能打开。请重新打开启动器，若仍失败，请保留下方的技术详情。"
    };
    report_error(
        "YLMCL · 启动失败",
        &format!("{action}\n\n技术详情\n{error}"),
    );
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
