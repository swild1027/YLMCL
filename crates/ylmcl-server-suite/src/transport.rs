use crate::service::Service;
use serde_json::json;

use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    System::{JobObjects::*, Threading::GetCurrentProcess},
};

// A manager crash must release the servers it owns before another manager can
// open their worlds. Children inherit membership in this unnamed job.
struct ProcessJob(HANDLE);
impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn own_children() -> io::Result<ProcessJob> {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let guard = ProcessJob(job);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const _ as *const std::ffi::c_void).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(guard)
    }
}
fn listen(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    // Owner Rights restricts local clients. Explicitly reject network logons.
    let sddl: Vec<u16> = "D:P(A;;GA;;;OW)(A;;GA;;;SY)\0".encode_utf16().collect();
    unsafe {
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let result = ServerOptions::new()
            .reject_remote_clients(true)
            .first_pipe_instance(first)
            .create_with_security_attributes_raw(
                name,
                (&mut sa as *mut SECURITY_ATTRIBUTES).cast(),
            );
        LocalFree(descriptor);
        result
    }
}

pub async fn serve(data: PathBuf) -> Result<(), String> {
    let name = ylmcl_suite_ipc::pipe_name(&data).map_err(|e| e.to_string())?;
    let mut pipe = listen(&name, true).map_err(|e| e.to_string())?;
    let _job = own_children().map_err(|e| e.to_string())?;
    let service = Arc::new(Service::new(data));
    let active = Arc::new(AtomicUsize::new(0));
    let scheduled = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let clock = service.clone();
    let flag = scheduled.clone();
    tokio::spawn(async move {
        loop {
            let svc = clock.clone();
            let pending = tokio::task::spawn_blocking(move || svc.poll_plans()).await;
            flag.store(!matches!(pending, Ok(Ok(false))), Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    loop {
        match tokio::time::timeout(Duration::from_secs(60), pipe.connect()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => {
                if active.load(Ordering::SeqCst) == 0
                    && !scheduled.load(Ordering::SeqCst)
                    && service.idle()
                {
                    return Ok(());
                }
                continue;
            }
        }
        let next = listen(&name, false).map_err(|e| e.to_string())?;
        let connected = std::mem::replace(&mut pipe, next);
        let svc = service.clone();
        let count = active.clone();
        count.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(connected);
            let mut bytes = Vec::new();
            let msg = tokio::time::timeout(
                Duration::from_secs(5),
                BufReader::new(read.take(65537)).read_until(b'\n', &mut bytes),
            )
            .await;
            if let Ok(Ok(_)) = msg {
                let result = async {
                    if bytes.len() > 65536 {
                        return Err("请求过长".to_owned());
                    }
                    let req = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    svc.call(req).await
                }
                .await;
                let response = match result {
                    Ok(v) => json!({"value":v}),
                    Err(e) => json!({"error":e}),
                };
                let _ = write.write_all(response.to_string().as_bytes()).await;
            }
            let _ = write.shutdown().await;
            count.fetch_sub(1, Ordering::SeqCst);
        });
    }
}
