use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{IsIconic, IsWindowVisible},
};
fn owns_foreground(hwnd: HWND) -> Result<bool, String> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: these functions only query the Win32 window manager.
    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return Ok(false);
        }
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return Err("前台窗口正在切换".into());
        }
        Ok(foreground == hwnd)
    }
}

/// A change marker sampled by a worker, not a position to paint. The window
/// thread owns client-coordinate and scale conversion; worker DPI context
/// must not be used to position the portrait. A moved window also invalidates
/// the marker when the desktop pointer itself stays in place.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PointerActivity {
    screen: (i32, i32),
    rect: (i32, i32, i32, i32),
}
pub fn pointer_activity(raw_hwnd: isize) -> Result<Option<PointerActivity>, String> {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        UI::WindowsAndMessaging::{GetPhysicalCursorPos, GetWindowRect},
    };
    let hwnd = HWND(raw_hwnd as *mut _);
    if !owns_foreground(hwnd)? {
        return Ok(None);
    }
    let mut screen = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: both outputs are caller-owned, and only the owned foreground
    // client window may produce an observable marker.
    unsafe {
        GetPhysicalCursorPos(&mut screen).map_err(|e| e.to_string())?;
        GetWindowRect(hwnd, &mut rect).map_err(|e| e.to_string())?;
    }
    Ok(owns_foreground(hwnd)?.then_some(PointerActivity {
        screen: (screen.x, screen.y),
        rect: (rect.left, rect.top, rect.right, rect.bottom),
    }))
}

/// Observe only our foreground client area; never hook desktop-wide input.
pub fn cursor_if_foreground(raw_hwnd: isize) -> Result<Option<(i32, i32)>, String> {
    use windows::Win32::{
        Foundation::POINT, Graphics::Gdi::ScreenToClient, UI::WindowsAndMessaging::GetCursorPos,
    };
    let hwnd = HWND(raw_hwnd as *mut _);
    if !owns_foreground(hwnd)? {
        return Ok(None);
    }
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point).map_err(|e| e.to_string())?;
        if !ScreenToClient(hwnd, &mut point).as_bool() {
            return Err("无法读取窗口内的鼠标位置".into());
        }
    }
    Ok(owns_foreground(hwnd)?.then_some((point.x, point.y)))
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
