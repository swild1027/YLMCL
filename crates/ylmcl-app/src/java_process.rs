//! Detect a surviving Java process after its launcher has lost its lease.
#![cfg(windows)]
use std::{
    mem::size_of,
    path::{Path, PathBuf},
};
type Handle = *mut std::ffi::c_void;
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(
        process: Handle,
        flags: u32,
        buffer: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}
struct Owned(Handle);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(crate) fn runtime_in_use(executable: &Path) -> Result<bool, String> {
    let target = crate::java::key(executable);
    let handle = unsafe { CreateToolhelp32Snapshot(2, 0) };
    if handle == -1isize as Handle {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let snapshot = Owned(handle);
    let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
    entry.size = size_of::<ProcessEntry>() as u32;
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    loop {
        if more == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() == Some(18) {
                return Ok(false);
            } // ERROR_NO_MORE_FILES
            return Err(error.to_string());
        }
        let end = entry
            .name
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.name.len());
        let name = String::from_utf16_lossy(&entry.name[..end]);
        if name.eq_ignore_ascii_case("java.exe") || name.eq_ignore_ascii_case("javaw.exe") {
            let process = unsafe { OpenProcess(0x1000, 0, entry.pid) };
            if process.is_null() {
                let error = std::io::Error::last_os_error();
                // A process that disappeared between enumeration and opening is harmless.
                if error.raw_os_error() != Some(87) {
                    return Err(format!("无法确认 Java 进程 {} 的占用：{error}", entry.pid));
                }
            } else {
                let process = Owned(process);
                let mut buffer = vec![0u16; 32768];
                let mut len = buffer.len() as u32;
                if unsafe {
                    QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut len)
                } == 0
                {
                    let error = std::io::Error::last_os_error();
                    let mut code = 0;
                    // The opened process can exit between enumeration and querying its image.
                    if unsafe { GetExitCodeProcess(process.0, &mut code) } == 0 || code == 259 {
                        return Err(error.to_string());
                    }
                } else {
                    let image = PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]));
                    if crate::java::key(&image).starts_with(&target) {
                        return Ok(true);
                    }
                }
            }
        }
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resident_child() {
        if std::env::var_os("YLMCL_JAVA_PROCESS_FIXTURE").is_some() {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    }
    #[test]
    fn finds_a_live_image_without_a_launcher_lease() {
        let tmp = tempfile::tempdir().unwrap();
        let executable = tmp.path().join("java.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let child = std::process::Command::new(&executable)
            .args([
                "--exact",
                "java_process::tests::resident_child",
                "--nocapture",
            ])
            .env("YLMCL_JAVA_PROCESS_FIXTURE", "1")
            .spawn()
            .unwrap();
        struct Child(std::process::Child);
        impl Drop for Child {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut child = Child(child);
        assert!(runtime_in_use(tmp.path()).unwrap());
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        assert!(!runtime_in_use(&executable).unwrap());
    }
}
