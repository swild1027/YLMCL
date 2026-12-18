use ylmcl_contract::{
    CommandError, ErrorCode, HostMemoryCapacity, MemorySetting, VersionMemoryPreview,
};

use crate::instances::LoadedInstance;

// Recommendations are heap ceilings, never an initial reservation or an
// integrity decision. The same calculation backs the editor and launch.
struct Budget {
    mb: i32,
    reason: String,
}

fn recommend(
    total: u64,
    available: u64,
    version: &str,
    author: Option<i32>,
    mods: Option<usize>,
) -> Budget {
    // Only lower the baseline on a recognizable legacy release.
    let mut parts = version.split('.');
    let legacy = parts.next() == Some("1")
        && parts
            .next()
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n <= 16);
    let base = if legacy { 2048 } else { 4096 };
    let (target, mut reason) = if let Some(mb) = author.filter(|n| (512..=65536).contains(n)) {
        (mb as u64, format!("整合包作者建议 {mb} MiB"))
    } else {
        let estimate = match mods.unwrap_or_default() {
            256.. => 8192,
            128.. => 6144,
            64.. => 4096,
            1.. => 3072,
            _ => 0,
        };
        let mut text = if legacy {
            "旧版游戏以 2 GiB 为起点"
        } else {
            "未提供整合包建议，按游戏版本从 4 GiB 起估算"
        }
        .to_owned();
        if estimate > base {
            text.push_str(&format!("，按已启用的模组估算为 {} GiB", estimate / 1024));
        } else if mods.is_none() {
            text.push_str("，暂时无法统计模组");
        }
        (base.max(estimate), text)
    };
    // Preserve half of physical memory and leave room for off-heap/game
    // allocations and the OS. A bad manifest must never force a huge heap.
    let cap = ((total / 2).min(available.saturating_sub(1536)) / 256 * 256).clamp(512, 16384);
    let mb = target.min(cap);
    if mb < target {
        reason.push_str(&format!("。按本机容量和可用内存，当前建议上限为 {mb} MiB"));
        if available < target + 1536 && total / 2 >= target && target <= 16384 {
            reason.push_str("，关闭其他程序后可重新估算");
        }
    }
    Budget {
        mb: mb as i32,
        reason,
    }
}

fn allocation(
    saved: Option<MemorySetting>,
    machine: Option<(u64, u64)>,
    instance: Option<&LoadedInstance>,
) -> Result<Budget, CommandError> {
    match saved {
        Some(MemorySetting::Fixed { megabytes }) => {
            ylmcl_contract::validate_memory_mb(megabytes)?;
            Ok(Budget {
                mb: megabytes,
                reason: "沿用你设置的固定上限".into(),
            })
        }
        Some(MemorySetting::Auto) => {
            let (total, available) = machine.ok_or_else(|| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    "无法确认系统内存，请指定固定上限。",
                )
            })?;
            let Some(instance) = instance else {
                return Ok(recommend(total, available, "", None, Some(0)));
            };
            let author = instance
                .document
                .pack_memory_mb
                .filter(|n| (512..=65536).contains(n));
            if author.is_some() {
                return Ok(recommend(total, available, "", author, None));
            }
            let folder = instance.runtime_version()?;
            // A registered local folder may legitimately have no component
            // summary. Its version JSON still decides the actual launch.
            let version = if instance.preserves_existing_layout()
                && !instance
                    .document
                    .components
                    .iter()
                    .any(|c| c.id == crate::instances::GAME_COMPONENT)
            {
                folder.clone()
            } else {
                instance.game_version()?
            };
            let dir = instance
                .writable_game_dir(&folder, instance.isolation_override()?)
                .join("mods");
            // Only the highest occupied tier matters. Never open jar contents.
            let mods = match std::fs::read_dir(dir) {
                Ok(entries) => Some(
                    entries
                        .flatten()
                        .filter(|e| {
                            e.path()
                                .extension()
                                .is_some_and(|v| v.eq_ignore_ascii_case("jar"))
                                && e.file_type().is_ok_and(|t| t.is_file())
                        })
                        .take(256)
                        .count(),
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
                Err(_) => None,
            };
            Ok(recommend(total, available, &version, None, mods))
        }
        Some(MemorySetting::FollowGlobal) | None => Ok(Budget {
            mb: machine.map_or(4096, |(total, _)| total.min(4096) as i32),
            reason: "沿用手写的 JVM 内存参数".into(),
        }),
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
) -> Result<i32, CommandError> {
    let setting = requested
        .map(|megabytes| MemorySetting::Fixed { megabytes })
        .or(saved);
    if let Some(MemorySetting::Fixed { megabytes }) = setting {
        validate_fixed_setting(setting)?;
        return Ok(megabytes);
    }
    allocation(setting, system_memory(), instance).map(|b| b.mb)
}

pub(crate) fn memory_preview(
    settings: &ylmcl_contract::VersionSettingsOverrides,
    instance: &LoadedInstance,
) -> Result<VersionMemoryPreview, CommandError> {
    // Preserve an oversized stored value in the editor so the player can correct it.
    let capacity = host_capacity()?;
    let budget = allocation(
        settings.memory,
        Some((capacity.total_mb, capacity.available_mb)),
        Some(instance),
    )?;
    let allocated_mb = instance_budget(settings, budget.mb)?;
    Ok(VersionMemoryPreview {
        capacity,
        allocated_mb,
        reason: budget.reason,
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
        assert!(memory_mb(Some(over), None, None).is_err());
        assert!(memory_mb(None, Some(MemorySetting::Fixed { megabytes: over }), None,).is_err());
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
    fn local_folder_without_component_summary_still_has_a_budget() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("profile");
        let game = root.path().join("game");
        let folder = game.join("versions/1.20.1");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("1.20.1.json"), br#"{"id":"1.20.1"}"#).unwrap();
        let app = crate::AppService::new(crate::AppConfig {
            data_dir: Some(data),
            ..Default::default()
        })
        .unwrap();
        let instance = app.register_local_version(&game, "1.20.1", vec![]).unwrap();
        let preview = app.version_memory_preview(&instance.id, None).unwrap();
        assert!(preview.allocated_mb > 0);
    }
    #[test]
    fn auto_budget_tracks_both_load_and_available_memory() {
        assert_eq!(recommend(16384, 12000, "1.7.10", None, Some(0)).mb, 2048);
        assert_eq!(recommend(16384, 12000, "1.21.1", None, Some(0)).mb, 4096);
        assert_eq!(recommend(32768, 24000, "26.3", Some(8196), None).mb, 8196);
        assert_eq!(recommend(16384, 12000, "1.12.2", None, Some(256)).mb, 8192);
        assert_eq!(
            recommend(16384, 12000, "1.20.1", Some(5120), Some(256)).mb,
            5120
        );
        assert_eq!(recommend(16384, 4096, "1.20.1", Some(8192), None).mb, 2560);
        assert_eq!(
            recommend(32768, 24000, "1.20.1", Some(i32::MAX), Some(0)).mb,
            4096
        );
    }
}
