use std::{
    fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    sync::Arc,
    thread,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0},
    System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE},
};

pub struct ProfileWake(Arc<OwnedHandle>);

impl ProfileWake {
    pub fn open(profile: &Path) -> io::Result<Self> {
        // The profile file lease is the exclusion authority; this is just a
        // wake-up address, not authorization or a channel for commands.
        let canonical = fs::canonicalize(profile)?;
        let mut hash = 0xcbf29ce484222325_u64;
        for byte in canonical.to_string_lossy().to_lowercase().bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
        let name: Vec<u16> = format!(r"Local\YLMCL.Workbench.{hash:016x}")
            .encode_utf16()
            .chain([0])
            .collect();
        create(name.as_ptr()).map(|handle| Self(Arc::new(handle)))
    }

    pub fn request(&self) -> io::Result<()> {
        signal(&self.0)
    }

    pub fn listen(&self, mut notify: impl FnMut() + Send + 'static) -> io::Result<WakeListener> {
        let stop = Arc::new(create(std::ptr::null())?);
        let stop_in_thread = stop.clone();
        let wake = self.0.clone();
        thread::Builder::new()
            .name("workbench-wake".into())
            .spawn(move || {
                let handles = [stop_in_thread.as_raw_handle(), wake.as_raw_handle()];
                while unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) }
                    == WAIT_OBJECT_0 + 1
                {
                    notify();
                }
            })?;
        Ok(WakeListener(stop))
    }
}

pub struct WakeListener(Arc<OwnedHandle>);
impl Drop for WakeListener {
    fn drop(&mut self) {
        let _ = signal(&self.0);
    }
}

fn create(name: *const u16) -> io::Result<OwnedHandle> {
    let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, name) };
    if raw.is_null() {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: CreateEventW returned a fresh owned kernel handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }
}

fn signal(handle: &OwnedHandle) -> io::Result<()> {
    if unsafe { SetEvent(handle.as_raw_handle() as HANDLE) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
