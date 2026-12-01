//! Windows CurrentUser DPAPI, shared by the account and server-panel stores.
use std::ffi::c_void;

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        description: *const u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        description: *mut *mut u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
}

fn blob(data: &[u8]) -> DataBlob {
    DataBlob {
        cb_data: data.len() as u32,
        pb_data: data.as_ptr() as *mut u8,
    }
}

fn take_output(out: DataBlob) -> Vec<u8> {
    if out.pb_data.is_null() || out.cb_data == 0 {
        return Vec::new();
    }
    let bytes = unsafe { std::slice::from_raw_parts(out.pb_data, out.cb_data as usize).to_vec() };
    unsafe {
        LocalFree(out.pb_data as *mut c_void);
    }
    bytes
}

pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(plaintext);
    let mut out = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(format!(
            "CryptProtectData failed with os error {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(take_output(out))
}

pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(ciphertext);
    let mut out = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(format!(
            "CryptUnprotectData failed with os error {}; the blob may belong to another user",
            std::io::Error::last_os_error()
        ));
    }
    Ok(take_output(out))
}
