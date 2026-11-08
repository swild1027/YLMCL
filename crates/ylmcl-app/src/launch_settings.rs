use ylmcl_contract::{CommandError, ErrorCode, MemorySetting, VersionMemoryPreview};

pub(crate) fn memory_mb(
    requested: Option<i32>,
    saved: Option<MemorySetting>,
    instance_default: Option<i32>,
) -> Result<i32, CommandError> {
    if let Some(megabytes) = requested {
        return Ok(megabytes);
    }
    let system_total = if saved == Some(MemorySetting::Auto) {
        system_memory().map(|(total, _)| total)
    } else {
        None
    };
    allocation(saved, instance_default, system_total)
}

fn allocation(
    saved: Option<MemorySetting>,
    instance_default: Option<i32>,
    system_total: Option<u64>,
) -> Result<i32, CommandError> {
    match saved {
        Some(MemorySetting::Fixed { megabytes }) => Ok(megabytes),
        Some(MemorySetting::Auto) => system_total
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

pub(crate) fn memory_preview(
    saved: Option<MemorySetting>,
    instance_default: Option<i32>,
) -> Result<VersionMemoryPreview, CommandError> {
    let (total_mb, available_mb) = system_memory()
        .ok_or_else(|| CommandError::new(ErrorCode::InstallFailed, "cannot read system memory"))?;
    Ok(VersionMemoryPreview {
        total_mb,
        available_mb,
        allocated_mb: allocation(saved, instance_default, Some(total_mb))?,
    })
}

#[cfg(windows)]
fn system_memory() -> Option<(u64, u64)> {
    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_physical: u64,
        available_physical: u64,
        other: [u64; 5],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        load: 0,
        total_physical: 0,
        available_physical: 0,
        other: [0; 5],
    };
    let success = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    success.then_some((
        status.total_physical / 1048576,
        status.available_physical / 1048576,
    ))
}

#[cfg(target_os = "linux")]
fn system_memory() -> Option<(u64, u64)> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let read_kb = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    };
    Some((
        read_kb("MemTotal:")? / 1024,
        read_kb("MemAvailable:")? / 1024,
    ))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_memory() -> Option<(u64, u64)> {
    None
}
