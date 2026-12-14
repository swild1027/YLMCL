//! JVM option families shared by the client planner and the server launcher.
//! Do not split argv again: a class path or a quoted property is one value.

/// Only for typed paths passed to Java. Keep the original path for disk
/// access, identity, locks and transactions. A verbatim Windows drive prefix
/// breaks class loading even for ordinary canonical directories.
pub fn argument_path(path: &std::path::Path) -> &std::path::Path {
    dunce::simplified(path)
}

pub fn classpath_argument(paths: &[std::path::PathBuf], separator: &str) -> String {
    paths
        .iter()
        .map(|p| argument_path(p).to_string_lossy())
        .collect::<Vec<_>>()
        .join(separator)
}

pub(crate) const FALLBACK_BUDGET: i32 = -1;

/// Resolve only after legacy and instance fragments have joined the argv.
/// A handwritten maximum keeps its original byte spelling (zero = delegate).
pub(crate) fn budget(mb: i32, extra: &[String]) -> Result<i32, String> {
    let floor = lower_bound(extra.iter().map(String::as_str))?.unwrap_or(0);
    if mb <= 0 {
        if let Some(max) = extra.iter().rev().find_map(|s| max_heap(s)) {
            if floor > heap_bytes(max)? {
                return Err("最小堆或初始堆超过手写上限，请核对 JVM 参数".into());
            }
            return Ok(0);
        }
        if mb == FALLBACK_BUDGET {
            return i32::try_from(floor.div_ceil(1 << 20).max(4096))
                .map_err(|_| "手写堆大小超出范围".into());
        }
    } else if floor > (mb as u64) << 20 {
        return Err("最小堆或初始堆超过内存上限，请核对 JVM 参数".into());
    }
    Ok(mb)
}

pub fn max_heap(arg: &str) -> Option<&str> {
    arg.strip_prefix("-Xmx")
        .or_else(|| arg.strip_prefix("-XX:MaxHeapSize="))
}

pub fn initial_heap(arg: &str) -> Option<&str> {
    arg.strip_prefix("-Xms")
        .or_else(|| arg.strip_prefix("-XX:InitialHeapSize="))
}

pub fn minimum_heap(arg: &str) -> Option<&str> {
    arg.strip_prefix("-Xms")
        .or_else(|| arg.strip_prefix("-XX:MinHeapSize="))
}

pub fn lower_bound<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<Option<u64>, String> {
    let (mut initial, mut minimum) = (None, None);
    for arg in args {
        if let Some(v) = initial_heap(arg) {
            initial = Some(heap_bytes(v)?);
        }
        if let Some(v) = minimum_heap(arg) {
            minimum = Some(heap_bytes(v)?);
        }
    }
    if matches!((minimum,initial),(Some(min),Some(init)) if min>init) {
        return Err("最小堆不能超过初始堆，请检查 MinHeapSize 和 InitialHeapSize".into());
    }
    Ok(initial.or(minimum))
}

/// Remove only GC-family switches from the ephemeral command, never from
/// saved user text. Both signed boolean and name=value spellings occur.
pub fn incompatible_gc_option(arg: &str, zgc: bool) -> bool {
    if collector(arg).is_some() {
        return true;
    }
    let Some(rest) = arg.strip_prefix("-XX:") else {
        return false;
    };
    let key = rest
        .trim_start_matches(['+', '-'])
        .split('=')
        .next()
        .unwrap_or_default();
    key.starts_with("Shenandoah")
        || key.starts_with("CMS")
        || (zgc && key.starts_with("G1"))
        || key == "ZGenerational"
        || (!zgc && key.starts_with('Z') && !key.starts_with("Zero") && !key.starts_with("Zap"))
}

pub fn is_heap(arg: &str) -> bool {
    max_heap(arg).is_some() || initial_heap(arg).is_some() || arg.starts_with("-XX:MinHeapSize=")
}

pub fn collector(arg: &str) -> Option<(&str, bool)> {
    let (name, enabled) = if let Some(name) = arg.strip_prefix("-XX:+Use") {
        (name, true)
    } else {
        (arg.strip_prefix("-XX:-Use")?, false)
    };
    matches!(
        name,
        "SerialGC"
            | "ParallelGC"
            | "ParallelOldGC"
            | "ConcMarkSweepGC"
            | "G1GC"
            | "ZGC"
            | "ShenandoahGC"
            | "EpsilonGC"
    )
    .then_some((name, enabled))
}

/// Last sign wins for a flag; ParallelOldGC is a companion of ParallelGC.
pub fn conflicting_collectors<'a>(args: impl IntoIterator<Item = &'a str>) -> bool {
    let mut flags = std::collections::BTreeMap::new();
    for (name, enabled) in args.into_iter().filter_map(collector) {
        flags.insert(name, enabled);
    }
    let mut selected = None;
    for (name, enabled) in flags {
        if enabled {
            let family = if name == "ParallelOldGC" {
                "ParallelGC"
            } else {
                name
            };
            if selected
                .replace(family)
                .is_some_and(|prior| prior != family)
            {
                return true;
            }
        }
    }
    false
}

pub fn heap_bytes(size: &str) -> Result<u64, String> {
    let digits = size.bytes().take_while(u8::is_ascii_digit).count();
    let multiplier = match size[digits..].to_ascii_lowercase().as_str() {
        "" => 1,
        "k" => 1024,
        "m" => 1024 * 1024,
        "g" => 1024 * (1024 * 1024),
        "t" => 1024_u64.pow(4),
        _ => 0,
    };
    size[..digits]
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .filter(|n| *n != 0)
        .ok_or_else(|| "无效的 -Xms 或 -Xmx 内存值".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_the_effective_selectors_not_their_spelling_or_count() {
        assert!(conflicting_collectors([
            "-XX:+UseSerialGC",
            "-XX:+UseParallelGC"
        ]));
        assert!(!conflicting_collectors([
            "-XX:+UseParallelGC",
            "-XX:+UseParallelOldGC"
        ]));
        assert!(!conflicting_collectors([
            "-XX:+UseG1GC",
            "-XX:-UseG1GC",
            "-XX:+UseZGC"
        ]));
    }
}
