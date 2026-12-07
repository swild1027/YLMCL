//! Size only the known owned hidden replay window. There is deliberately no
//! show, activate, or alternate host-window path.
use gpui_kit::Result;
use std::io;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetForegroundWindow() -> isize;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn GetClientRect(hwnd: isize, rect: *mut Rect) -> i32;
    fn SetWindowPos(
        hwnd: isize,
        insert_after: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> i32;
}

pub(super) fn resize_hidden(hwnd: isize, scale: f32, width: u32, height: u32) -> Result<()> {
    let mut pid = 0;
    // HWND came from our live GPUI window. Revalidate outside the model borrow
    // because SetWindowPos synchronously delivers window messages.
    if unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0
        || pid != std::process::id()
        || unsafe { IsWindowVisible(hwnd) } != 0
        || unsafe { GetForegroundWindow() } == hwnd
    {
        return Err(io::Error::other("Refused resize: not our inactive hidden window").into());
    }
    let mut outer = Rect::default();
    let mut client = Rect::default();
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0
        || unsafe { GetClientRect(hwnd, &mut client) } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    let width = (width as f32 * scale).round() as i32 + (outer.right - outer.left)
        - (client.right - client.left);
    let height = (height as f32 * scale).round() as i32 + (outer.bottom - outer.top)
        - (client.bottom - client.top);
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    if unsafe {
        SetWindowPos(
            hwnd,
            0,
            0,
            0,
            width,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
