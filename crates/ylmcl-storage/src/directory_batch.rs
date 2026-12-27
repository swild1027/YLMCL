//! Enumerate on the same non-following directory handle that protects a
//! removal walk. Never trust the directory's cached file sizes or timestamps.
use std::{
    ffi::OsString,
    fs::File,
    io,
    mem::offset_of,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_NO_MORE_FILES,
    },
    Storage::FileSystem::{
        FileFullDirectoryInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FULL_DIR_INFO,
    },
};

#[derive(Default)]
pub struct DirectoryBatch {
    buffer: Vec<u64>,
}

impl DirectoryBatch {
    /// False means this file system needs ordinary read_dir. Fall back only
    /// before the first record; a partially successful walk must never pass.
    pub fn read(
        &mut self,
        file: &File,
        mut entry: impl FnMut(OsString, bool, bool) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.buffer.resize(4096, 0);
        let mut first = true;
        loop {
            // SAFETY: the file is open, the buffer is 8-byte aligned and
            // remains exclusively borrowed until this synchronous call returns.
            let ok = unsafe {
                GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileFullDirectoryInfo,
                    self.buffer.as_mut_ptr().cast(),
                    size_of_val(&self.buffer[..]) as u32,
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                return match error.raw_os_error().map(|n| n as u32) {
                    Some(ERROR_NO_MORE_FILES) => Ok(true),
                    Some(
                        ERROR_INVALID_FUNCTION | ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED,
                    ) if first => Ok(false),
                    _ => Err(error),
                };
            }
            first = false;
            // SAFETY: all u64s are initialized, and this view never outlives
            // a batch or aliases the next buffer write.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    self.buffer.as_ptr().cast::<u8>(),
                    size_of_val(&self.buffer[..]),
                )
            };
            entries(bytes, &mut entry)?;
        }
    }
}

fn entries(
    mut row: &[u8],
    entry: &mut impl FnMut(OsString, bool, bool) -> io::Result<()>,
) -> io::Result<()> {
    const START: usize = offset_of!(FILE_FULL_DIR_INFO, FileName);
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    loop {
        let field = |at: usize| -> io::Result<u32> {
            let b = row.get(at..at + 4).ok_or_else(invalid)?;
            Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let next = field(offset_of!(FILE_FULL_DIR_INFO, NextEntryOffset))? as usize;
        let attr = field(offset_of!(FILE_FULL_DIR_INFO, FileAttributes))?;
        let len = field(offset_of!(FILE_FULL_DIR_INFO, FileNameLength))? as usize;
        let end = START.checked_add(len).ok_or_else(invalid)?;
        if len == 0
            || !len.is_multiple_of(2)
            || (next != 0 && (next < end || !next.is_multiple_of(8)))
        {
            return Err(invalid());
        }
        let bytes = row.get(START..end).ok_or_else(invalid)?;
        // SAFETY: all u16 values are valid UTF-16 code units for OsString.
        // The aligned batch, offset and stride keep the name u16-aligned.
        if !bytes.as_ptr().cast::<u16>().is_aligned() {
            return Err(invalid());
        }
        let name = unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<u16>(), len / 2) };
        if name != [46] && name != [46, 46] {
            if name.iter().any(|u| matches!(*u, 0 | 47 | 58 | 92)) {
                return Err(invalid());
            }
            entry(
                OsString::from_wide(name),
                attr & FILE_ATTRIBUTE_DIRECTORY != 0,
                attr & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            )?;
        }
        if next == 0 {
            return Ok(());
        }
        row = row.get(next..).ok_or_else(invalid)?;
    }
}
