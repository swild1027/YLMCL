use windows::core::BOOL;
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetClientRect, GetWindow, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, GW_OWNER,
    },
};
pub fn game_window_visible(pid: u32) -> bool {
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
