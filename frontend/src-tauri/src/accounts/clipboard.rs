use windows::{
    core::{w, Error, Result},
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::CF_UNICODETEXT,
        },
    },
};

struct ClipboardGuard;
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // This guard is only constructed after a successful OpenClipboard
        // and stays on the same thread.
        let _ = unsafe { CloseClipboard() };
    }
}

struct ClipboardData(HGLOBAL);
impl ClipboardData {
    fn new(data: &[u16]) -> Result<Self> {
        let owned = Self(unsafe { GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data)) }?);
        let dst = unsafe { GlobalLock(owned.0) }.cast::<u16>();
        if dst.is_null() {
            return Err(Error::from_thread());
        }
        // The movable block was allocated to exactly this slice's size.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), dst, data.len());
            // GlobalUnlock returns zero when its last lock is released.
            let _ = GlobalUnlock(owned.0);
        }
        Ok(owned)
    }

    fn publish(self, format: u32) -> Result<()> {
        let HGLOBAL(ptr) = self.0;
        unsafe { SetClipboardData(format, Some(HANDLE(ptr))) }?;
        // A successful call transfers ownership to Windows.
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for ClipboardData {
    fn drop(&mut self) {
        let _ = unsafe { GlobalFree(Some(self.0)) };
    }
}

pub(super) fn write_code(hwnd: isize, code: &str) -> Result<()> {
    // Do not add the short-lived code to Windows clipboard history or sync.
    let exclude =
        unsafe { RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")) };
    if exclude == 0 {
        return Err(Error::from_thread());
    }
    let marker = ClipboardData::new(&[0])?;
    let text = ClipboardData::new(&code.encode_utf16().chain([0]).collect::<Vec<_>>())?;
    unsafe { OpenClipboard(Some(HWND(hwnd as _))) }?;
    let _clipboard = ClipboardGuard;
    unsafe { EmptyClipboard() }?;
    marker.publish(exclude)?;
    text.publish(u32::from(CF_UNICODETEXT.0))
}
