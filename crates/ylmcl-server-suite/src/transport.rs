use crate::service::Service;
use serde_json::json;

use std::{
    io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::{Notify, RwLock};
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

#[derive(Default)]
struct Lifecycle {
    work: RwLock<()>,
    stopping: AtomicBool,
    stopped: Notify,
}

impl Lifecycle {
    async fn retire(&self, service: &Service) -> Result<(), String> {
        let _exclusive = tokio::time::timeout(Duration::from_millis(250), self.work.write())
            .await
            .map_err(|_| "有套件操作正在执行，请完成后再试。")?;
        if self.stopping.load(Ordering::SeqCst) {
            return Err("管理器正在退出，请重试。".into());
        }
        service.can_retire()?;
        self.stopping.store(true, Ordering::SeqCst);
        Ok(())
    }
}

pub async fn serve(data: PathBuf) -> Result<(), String> {
    let name = ylmcl_suite_ipc::pipe_name(&data).map_err(|e| e.to_string())?;
    let mut pipe = listen(&name, true).map_err(|e| e.to_string())?;
    let _job = own_children().map_err(|e| e.to_string())?;
    let service = Arc::new(Service::new(data));
    let lifecycle = Arc::new(Lifecycle::default());
    let clock = service.clone();
    let plans = lifecycle.clone();
    tokio::spawn(async move {
        loop {
            let deadline = {
                let _work = plans.work.read().await;
                if plans.stopping.load(Ordering::SeqCst) {
                    return;
                }
                let svc = clock.clone();
                match tokio::task::spawn_blocking(move || svc.poll_plans()).await {
                    Ok(Ok(at)) => at,
                    _ => Some(crate::service::now().saturating_add(5)),
                }
            };
            if let Some(at) = deadline {
                // Recheck wall time after sleep/resume, but never scan without a plan.
                let delay = Duration::from_secs(at.saturating_sub(crate::service::now()).min(60));
                tokio::select! {
                    _ = clock.plan_changed.notified() => {}
                    _ = tokio::time::sleep(delay) => {}
                }
            } else {
                clock.plan_changed.notified().await;
            }
        }
    });
    loop {
        let incoming = tokio::select! {
            _ = lifecycle.stopped.notified() => return Ok(()),
            incoming = tokio::time::timeout(Duration::from_secs(60), pipe.connect()) => incoming,
        };
        match incoming {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => {
                if lifecycle.retire(&service).await.is_ok() {
                    return Ok(());
                }
                continue;
            }
        }
        let next = listen(&name, false).map_err(|e| e.to_string())?;
        let connected = std::mem::replace(&mut pipe, next);
        let Ok(peer_pid) = ylmcl_suite_ipc::verified_client_pid(&connected) else {
            continue;
        };
        let svc = service.clone();
        let lifecycle = lifecycle.clone();
        tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(connected);
            let mut reader = BufReader::new(read);
            let mut bytes = Vec::new();
            let msg = tokio::time::timeout(
                Duration::from_secs(5),
                (&mut reader).take(65537).read_until(b'\n', &mut bytes),
            )
            .await;
            let mut retired = false;
            if let Ok(Ok(size)) = msg {
                if size == 0 {
                    return;
                }
                // Read the request once. Pairing tickets are never routed
                // through ordinary operations, logs, or durable receipts.
                let parsed = serde_json::from_slice::<serde_json::Value>(&bytes);
                if let Ok(req) = &parsed {
                    if req["op"] == "mcdrAttach" {
                        let subscription = {
                            let _work = lifecycle.work.read().await;
                            if bytes.len() > 65536
                                || req["protocol"] != 1
                                || lifecycle.stopping.load(Ordering::SeqCst)
                            {
                                return;
                            }
                            let hello = req.clone();
                            tokio::task::spawn_blocking(move || svc.attach_mcdr(&hello, peer_pid))
                                .await
                        };
                        if let Ok(Ok(channel)) = subscription {
                            drop(parsed);
                            drop(bytes);
                            channel.serve(reader, write).await;
                        }
                        return;
                    }
                }
                let result = async {
                    if bytes.len() > 65536 {
                        return Err("请求过长".to_owned());
                    }
                    let req = parsed.map_err(|e| e.to_string())?;
                    if req["protocol"] == 1 && req["op"] == "retireManager" {
                        lifecycle.retire(&svc).await?;
                        retired = true;
                        return Ok(json!({"retiring":true}));
                    }
                    let _work = lifecycle.work.read().await;
                    if lifecycle.stopping.load(Ordering::SeqCst) {
                        return Err("管理器正在退出，请重试。".into());
                    }
                    svc.call(req).await
                }
                .await;
                // Move the value into the envelope. json! would serialize
                // the entire log tree to another Value before writing it.
                let (key, payload) = match result {
                    Ok(v) => ("value", v),
                    Err(e) => ("error", serde_json::Value::String(e)),
                };
                let mut response = json!({});
                response[key] = payload;
                bytes.clear();
                if serde_json::to_writer(&mut bytes, &response).is_ok() {
                    drop(response);
                    let _ = write.write_all(&bytes).await;
                }
            }
            let _ = write.shutdown().await;
            if retired {
                drop(write);
                lifecycle.stopped.notify_one();
            }
        });
    }
}
