use ylmcl_contract::{
    CommandError, ErrorCode, HostMemoryCapacity, MemorySetting, VersionMemoryPreview,
};

use crate::instances::LoadedInstance;

fn auto_allocation(total: u64, available: u64, mod_count: u64, smart: bool) -> i32 {
    // Keep breathing room for the OS; additional mods raise the target, not the budget.
    // A ceiling is not a reservation. Smart mode keeps headroom for world
    // growth even when the mod count is small, within the same host budget.
    let target = (2048 + mod_count.min(384) * 16).max(if smart { 4096 } else { 2048 });
    let budget = (total / 2).min(available.saturating_sub(1024));
    ((target.min(budget).clamp(512, 8192) / 256) * 256) as i32
}

fn allocation(
    saved: Option<MemorySetting>,
    machine: Option<(u64, u64)>,
    instance: Option<&LoadedInstance>,
    smart: bool,
) -> Result<i32, CommandError> {
    match saved {
        Some(MemorySetting::Fixed { megabytes }) => {
            ylmcl_contract::validate_memory_mb(megabytes)?;
            Ok(megabytes)
        }
        Some(MemorySetting::Auto) => {
            let (total, available) = machine.ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    "cannot determine available system memory",
                )
            })?;
            let mut mods = 0;
            if let Some(instance) = instance {
                let dir = instance
                    .writable_game_dir(&instance.runtime_version()?, instance.isolation_override()?)
                    .join("mods");
                // This is a workload estimate, not Mod discovery. Only count enabled jars.
                if let Ok(entries) = std::fs::read_dir(dir) {
                    mods = entries
                        .flatten()
                        .filter(|e| {
                            e.path()
                                .extension()
                                .is_some_and(|v| v.eq_ignore_ascii_case("jar"))
                        })
                        .take(384)
                        .count() as u64;
                }
            }
            Ok(auto_allocation(total, available, mods, smart))
        }
        Some(MemorySetting::FollowGlobal) | None => {
            Ok(machine.map_or(4096, |(total, _)| total.min(4096) as i32))
        }
    }
}

fn capacity(total_mb: u64, available_mb: u64) -> HostMemoryCapacity {
    HostMemoryCapacity {
        total_mb,
        available_mb,
        max_fixed_mb: total_mb.min(ylmcl_contract::MEMORY_MAX_MB as u64) as i32,
    }
}

pub(crate) fn host_capacity() -> Result<HostMemoryCapacity, CommandError> {
    system_memory()
        .filter(|(total, _)| *total > 0)
        .map(|(total, available)| capacity(total, available))
        .ok_or_else(|| {
            CommandError::new(ErrorCode::InstallFailed, "无法读取系统物理内存，请重试。")
        })
}

fn check_fixed(megabytes: i32, cap: &HostMemoryCapacity) -> Result<(), CommandError> {
    ylmcl_contract::validate_memory_mb(megabytes)?;
    if megabytes > cap.max_fixed_mb {
        return Err(CommandError::invalid_argument(format!(
            "固定额度 {megabytes} MiB 超过本机上限 {} MiB。请降低额度或改用自动估算。",
            cap.max_fixed_mb
        )));
    }
    Ok(())
}

pub(crate) fn validate_fixed_setting(setting: Option<MemorySetting>) -> Result<(), CommandError> {
    if let Some(MemorySetting::Fixed { megabytes }) = setting {
        #[cfg(any(windows, target_os = "linux"))]
        check_fixed(megabytes, &host_capacity()?)?;
        #[cfg(not(any(windows, target_os = "linux")))]
        ylmcl_contract::validate_memory_mb(megabytes)?;
    }
    Ok(())
}

pub(crate) fn instance_budget(
    settings: &ylmcl_contract::VersionSettingsOverrides,
    fallback: i32,
) -> Result<i32, CommandError> {
    use ylmcl_core::jvm::{heap_bytes, lower_bound, max_heap};
    let Some(args) = settings
        .jvm_arguments
        .as_ref()
        .filter(|_| settings.memory.is_none())
    else {
        return Ok(fallback);
    };
    let min = lower_bound(args.iter().map(String::as_str))
        .map_err(CommandError::invalid_argument)?
        .unwrap_or_default();
    let max = args
        .iter()
        .rev()
        .find_map(|a| max_heap(a))
        .map(heap_bytes)
        .transpose()
        .map_err(CommandError::invalid_argument)?;
    if max.is_some_and(|max| min > max) {
        return Err(CommandError::invalid_argument(
            "手写的最小堆或初始堆超过最大堆",
        ));
    }
    let bytes = max.unwrap_or_else(|| min.max((fallback as u64) << 20));
    i32::try_from(bytes.div_ceil(1 << 20))
        .map_err(|_| CommandError::invalid_argument("手写堆大小超出范围"))
}

pub(crate) fn memory_mb(
    requested: Option<i32>,
    saved: Option<MemorySetting>,
    instance: Option<&LoadedInstance>,
    smart: bool,
) -> Result<i32, CommandError> {
    let setting = requested
        .map(|megabytes| MemorySetting::Fixed { megabytes })
        .or(saved);
    if let Some(MemorySetting::Fixed { megabytes }) = setting {
        validate_fixed_setting(setting)?;
        return Ok(megabytes);
    }
    allocation(setting, system_memory(), instance, smart)
}

pub(crate) fn memory_preview(
    settings: &ylmcl_contract::VersionSettingsOverrides,
    instance: &LoadedInstance,
) -> Result<VersionMemoryPreview, CommandError> {
    // Preserve an oversized stored value in the editor so the player can correct it.
    let capacity = host_capacity()?;
    let allocated_mb = allocation(
        settings.memory,
        Some((capacity.total_mb, capacity.available_mb)),
        Some(instance),
        settings.smart_tuning == Some(true),
    )?;
    let allocated_mb = instance_budget(settings, allocated_mb)?;
    Ok(VersionMemoryPreview {
        capacity,
        allocated_mb,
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_not_free_memory_limits_fixed_allocations() {
        let cap = capacity(31925, 2048);
        assert_eq!(cap.max_fixed_mb, 31925);
        assert!(check_fixed(31925, &cap).is_ok());
        assert!(check_fixed(31926, &cap).is_err());
        assert!(check_fixed(65536, &cap).is_err());
        assert_eq!(capacity(131072, 65536).max_fixed_mb, 65536);
    }
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn launch_rejects_oversize_saved_or_one_time_heap() {
        let over = host_capacity().unwrap().max_fixed_mb + 1;
        assert!(memory_mb(Some(over), None, None, false).is_err());
        assert!(memory_mb(
            None,
            Some(MemorySetting::Fixed { megabytes: over }),
            None,
            false
        )
        .is_err());
    }

    #[test]
    fn authored_heap_is_not_a_four_gib_fallback() {
        let mut defaults = ylmcl_contract::LaunchDefaults::default();
        defaults.jvm_policy.smart = true;
        for args in [
            vec!["-Xmx8G"],
            vec!["-Xms8G"],
            vec!["-XX:MinHeapSize=8G"],
            vec!["-XX:MaxHeapSize=8G"],
        ] {
            defaults.jvm_arguments = Some(args.into_iter().map(str::to_owned).collect());
            let mut effective = defaults.effective(&Default::default());
            assert_eq!(instance_budget(&effective, 4096).unwrap(), 8192);
            effective.memory = Some(MemorySetting::Fixed { megabytes: 3072 });
            assert_eq!(instance_budget(&effective, 3072).unwrap(), 3072);
        }
    }
    #[test]
    fn auto_budget_tracks_both_load_and_available_memory() {
        assert_eq!(auto_allocation(16384, 12000, 0, true), 4096);
        assert_eq!(auto_allocation(16384, 3072, 0, true), 2048);
        assert_eq!(auto_allocation(16384, 12000, 0, false), 2048);
        assert_eq!(auto_allocation(16384, 12000, 128, false), 4096);
        assert_eq!(auto_allocation(16384, 3072, 128, false), 2048);
        assert_eq!(auto_allocation(1024, 1024, 256, false), 512);
    }
}
