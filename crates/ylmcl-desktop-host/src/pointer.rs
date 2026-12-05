use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{IsIconic, IsWindowVisible},
};
/// Observe only our foreground client area; never hook desktop-wide input.
pub fn cursor_if_foreground(raw_hwnd: isize) -> Result<Option<(i32, i32)>, String> {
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
/// Respect the Windows client-area animation preference. On query failure,
/// avoid unsolicited motion rather than guessing the preference is enabled.
pub fn reduced_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };
    let mut enabled = 0i32;
    // This SPI operation writes a four-byte BOOL into caller-owned memory.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast()),
            Default::default(),
        )
    }
    .is_err()
        || enabled == 0
}

pub fn is_minimized(raw_hwnd: isize) -> bool {
    // The calling window owns this handle; IsIconic is a read-only state query.
    unsafe { IsIconic(HWND(raw_hwnd as *mut _)).as_bool() }
}
