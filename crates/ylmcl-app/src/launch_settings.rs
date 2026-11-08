use ylmcl_contract::{CommandError, ErrorCode, MemorySetting};

pub(crate) fn memory_mb(
    requested: Option<i32>,
    saved: Option<MemorySetting>,
    instance_default: Option<i32>,
) -> Result<i32, CommandError> {
    if let Some(megabytes) = requested {
        return Ok(megabytes);
    }
    match saved {
        Some(MemorySetting::Fixed { megabytes }) => Ok(megabytes),
        Some(MemorySetting::Auto) => total_memory_mb()
            .map(|total| (total / 2).clamp(512, 8192) as i32)
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    "cannot determine system memory for automatic allocation",
                )
            }),
        Some(MemorySetting::FollowGlobal) | None => Ok(instance_default.unwrap_or(4096)),
    }
}

#[cfg(windows)]
fn total_memory_mb() -> Option<u64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetPhysicallyInstalledSystemMemory(total_kb: *mut u64) -> i32;
    }
    let mut total_kb = 0;
    // The API writes one ULONGLONG to the supplied pointer on success.
    let success = unsafe { GetPhysicallyInstalledSystemMemory(&mut total_kb) } != 0;
    success.then_some(total_kb / 1024)
}

#[cfg(target_os = "linux")]
fn total_memory_mb() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = info
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let total_kb: u64 = total.split_whitespace().next()?.parse().ok()?;
    Some(total_kb / 1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn total_memory_mb() -> Option<u64> {
    None
}
