//! JVM option families shared by the client planner and the server launcher.
//! Do not split argv again: a class path or a quoted property is one value.

pub fn max_heap(arg: &str) -> Option<&str> {
    arg.strip_prefix("-Xmx")
        .or_else(|| arg.strip_prefix("-XX:MaxHeapSize="))
}

pub fn initial_heap(arg: &str) -> Option<&str> {
    arg.strip_prefix("-Xms")
        .or_else(|| arg.strip_prefix("-XX:InitialHeapSize="))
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
