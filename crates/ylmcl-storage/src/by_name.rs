//! Optional Windows 11 metadata lookup for read-only reviews. The fast
//! query returns live file information, unlike cached directory entries
//! which can be stale after a write through a different hard link.
//! Unsupported systems and file systems keep using the handle path.
use std::{os::windows::ffi::OsStrExt, path::Path, sync::OnceLock};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT},
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
};

// FILE_STAT_BASIC_INFORMATION (ntifs.h). windows-sys 0.61 does not
// expose GetFileInformationByName or this class in Win32_Storage.
#[repr(C)]
#[derive(Default)]
struct Basic {
    id: u64,
    creation: i64,
    access: i64,
    written: i64,
    changed: i64,
    allocated: i64,
    size: i64,
    attributes: u32,
    tag: u32,
    links: u32,
    device: u32,
    characteristics: u32,
    reserved: u32,
    volume: u64,
    id128: [u8; 16],
}

type Query = unsafe extern "system" fn(*const u16, i32, *mut Basic, u32) -> i32;
fn query(path: &Path) -> Option<Basic> {
    static API: OnceLock<Option<Query>> = OnceLock::new();
    // SAFETY: the process always holds kernel32. Only use the documented
    // system entry point with its WINAPI ABI. Never search for or load a DLL.
    let get = (*API.get_or_init(|| unsafe {
        let module = GetModuleHandleW(windows_sys::core::w!("kernel32.dll"));
        if module.is_null() {
            return None;
        }
        let entry = GetProcAddress(module, c"GetFileInformationByName".as_ptr().cast())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Query,
        >(entry))
    }))?;
    if !path.is_absolute() {
        return None;
    }
    let mut wide = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if wide.contains(&0) {
        return None;
    }
    // Win32's ordinary DOS spelling can fail at MAX_PATH. Only extend
    // an already-normal, absolute drive path. Keep UNC and device paths
    // on the original spelling (or the handle fallback).
    if wide.len() >= 248
        && wide.get(1) == Some(&(b':' as u16))
        && wide.get(2) == Some(&(b'\\' as u16))
    {
        let components = path.components().skip(2);
        if !components.clone().all(|p| {
            matches!(p,std::path::Component::Normal(s)
            if !s.as_encoded_bytes().ends_with(b".") && !s.as_encoded_bytes().ends_with(b" "))
        }) || path
            .as_os_str()
            .as_encoded_bytes()
            .windows(3)
            .any(|b| b == b"\\.\\")
            || wide.contains(&(b'/' as u16))
        {
            return None;
        }
        wide.splice(0..0, r"\\?\".encode_utf16());
    }
    wide.push(0);
    const FILE_STAT_BASIC_BY_NAME_INFO: i32 = 3;
    let mut info = Basic::default();
    // SAFETY: the NUL-terminated name and the full aligned output structure
    // both live through this synchronous call. Discard any partial result.
    let ok = unsafe {
        get(
            wide.as_ptr(),
            FILE_STAT_BASIC_BY_NAME_INFO,
            &mut info,
            size_of::<Basic>() as u32,
        )
    };
    if ok == 0
        || info.tag != 0
        || info.attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.size < 0
        || info.id == 0
        || info.changed == 0
    {
        return None;
    }
    Some(info)
}

pub(crate) fn stamp(path: &Path) -> Option<crate::jar_index::JarObservation> {
    let f = query(path)?;
    if f.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return None;
    }
    // Match the existing BY_HANDLE_FILE_INFORMATION field widths exactly.
    Some(crate::jar_index::JarObservation::new(
        f.size as u64,
        format!(
            "{}:{}:{}:{}:{}:{}:{}",
            f.volume as u32,
            f.id >> 32,
            f.id as u32,
            f.size >> 32,
            f.size as u32,
            f.changed,
            f.written
        ),
        f.changed,
    ))
}

/// Read-only space accounting. Shared files still need the handle-based
/// identity path so two hard links cannot inflate the physical total.
pub fn single_file_usage(path: &Path) -> Option<(u64, u64)> {
    let f = query(path)?;
    if f.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 || f.links != 1 {
        return None;
    }
    Some((f.size as u64, u64::try_from(f.allocated).ok()?))
}

/// A live observation for read-only catalogues, never a write authorization.
/// Any missing, redirected or unrecognized object goes to the handle path.
pub fn review_metadata(path: &Path) -> Option<(bool, u64, std::time::SystemTime)> {
    use std::time::{Duration, UNIX_EPOCH};
    let f = query(path)?;
    let offset = f.written.checked_sub(116_444_736_000_000_000)?;
    let ticks = offset.unsigned_abs();
    let delta = Duration::new(ticks / 10_000_000, ((ticks % 10_000_000) * 100) as u32);
    let modified = if offset < 0 {
        UNIX_EPOCH.checked_sub(delta)?
    } else {
        UNIX_EPOCH.checked_add(delta)?
    };
    Some((
        f.attributes & FILE_ATTRIBUTE_DIRECTORY != 0,
        f.size as u64,
        modified,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usage_is_only_fast_for_individual_files_and_matches_handle_accounting() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("占用.bin");
        assert!(single_file_usage(root.path()).is_none());
        for size in [0, 17, 8193] {
            std::fs::write(&path, vec![7u8; size]).unwrap();
            let via_handle = crate::deployment::observe_usage(&path).unwrap();
            if let Some((len, allocated)) = single_file_usage(&path) {
                assert_eq!(len, via_handle.len);
                assert_eq!(Some(allocated), via_handle.allocated);
            }
        }
        let alias = root.path().join("second");
        std::fs::hard_link(&path, &alias).unwrap();
        assert!(single_file_usage(&alias).is_none());
        assert!(single_file_usage(&path).is_none());
    }
    #[test]
    fn available_fast_path_matches_handle_witness_and_export_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("this is a test 资料.txt");
        std::fs::write(&file, b"original").unwrap();
        let other = dir.path().join("second");
        std::fs::hard_link(&file, &other).unwrap();
        for contents in [b"replaced".as_slice(), b"longer sample"] {
            std::fs::write(&other, contents).unwrap();
            let handle = crate::jar_index::file_stamp(&file).unwrap();
            if let Some(fast) = stamp(&file) {
                assert_eq!(handle, fast.key());
                assert_eq!(fast.size_bytes(), contents.len() as u64);
            }
            assert_eq!(
                crate::jar_index::removal_stamp(&file, false),
                Some(handle.clone())
            );
            assert_eq!(crate::jar_index::removal_stamp(&file, true), Some(handle));
            if let Some((dir, len, t)) = review_metadata(&file) {
                assert!(!dir);
                let meta = std::fs::metadata(&file).unwrap();
                assert_eq!(meta.len(), len);
                assert_eq!(meta.modified().unwrap(), t);
            }
        }
        assert!(stamp(dir.path()).is_none());
    }
}
