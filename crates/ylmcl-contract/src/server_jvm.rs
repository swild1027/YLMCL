//! The signed manager and native editor agree on JVM option syntax. This is
//! not a shell command parser: a core, main class or argument file is not an
//! acceptable replacement for the server's configured launch target.
use std::ops::Range;
use ylmcl_core::jvm::{conflicting_collectors, heap_bytes, initial_heap, max_heap};

pub const MAX_OPTION_BYTES: usize = 8192;
const MIB: u64 = 1024 * 1024;
const AIKAR: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:+AlwaysPreTouch",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:InitiatingHeapOccupancyPercent=15",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:+PerfDisableSharedMem",
    "-XX:MaxTenuringThreshold=1",
    "-Dusing.aikars.flags=https://mcflags.emc.gs",
    "-Daikars.new.flags=true",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Token {
    pub span: Range<usize>,
    pub value: String,
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    if source.len() > MAX_OPTION_BYTES
        || source
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err("JVM 参数过长或含无效控制字符".into());
    }
    let mut remaining = source.char_indices().peekable();
    let mut tokens = Vec::new();
    while let Some((start, first)) = remaining.next() {
        if first.is_ascii_whitespace() {
            continue;
        }
        let mut value = String::new();
        let mut quote = None;
        let mut next = Some((start, first));
        let mut end = source.len();
        while let Some((index, c)) = next {
            match quote {
                Some(q) if c == q => quote = None,
                Some(q) if c == '\\' && remaining.peek().is_some_and(|&(_, next)| next == q) => {
                    value.push(remaining.next().unwrap().1);
                }
                None if matches!(c, '\'' | '"') => quote = Some(c),
                None if c.is_ascii_whitespace() => {
                    end = index;
                    break;
                }
                _ => value.push(c),
            }
            next = remaining.next();
        }
        if quote.is_some() {
            return Err("JVM 参数的引号未闭合".into());
        }
        tokens.push(Token {
            span: start..end,
            value,
        });
    }
    Ok(tokens)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Heap {
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub aikar: bool,
}

impl Heap {
    pub fn max_mib(self) -> Option<u64> {
        self.max_bytes.filter(|n| n % MIB == 0).map(|n| n / MIB)
    }

    pub fn validate_bounds(self) -> Result<(), &'static str> {
        if matches!((self.min_bytes, self.max_bytes), (Some(min), Some(max)) if min > max) {
            Err("初始堆内存 -Xms 不能大于最大堆内存 -Xmx")
        } else {
            Ok(())
        }
    }
}

fn inspect_tokens(tokens: &[Token]) -> Result<Heap, String> {
    let mut follow_value = false;
    let mut heap = Heap::default();
    for t in tokens {
        let token = &t.value;
        if follow_value && !token.is_empty() && !token.starts_with(['-', '@']) {
            follow_value = false;
            continue;
        }
        if follow_value
            || !token.starts_with('-')
            || token == "--"
            || matches!(
                token.split('=').next().unwrap_or(""),
                "-jar"
                    | "-m"
                    | "--module"
                    | "--source"
                    | "-version"
                    | "--version"
                    | "-help"
                    | "--help"
                    | "-?"
                    | "-X"
            )
        {
            return Err("这里只接受 JVM 参数，核心 JAR、主类和启动参数文件由服务端配置决定".into());
        }
        follow_value = matches!(
            token.as_str(),
            "--add-opens"
                | "--add-exports"
                | "--add-reads"
                | "--add-modules"
                | "--limit-modules"
                | "--patch-module"
                | "--module-path"
                | "-p"
                | "--upgrade-module-path"
                | "-cp"
                | "-classpath"
                | "--class-path"
                | "--enable-native-access"
        );
        if let Some(size) = initial_heap(token) {
            heap.min_bytes = Some(heap_bytes(size)?);
        } else if let Some(size) = max_heap(token) {
            heap.max_bytes = Some(heap_bytes(size)?);
        }
    }
    if follow_value {
        return Err("JVM 参数缺少选项值".into());
    }
    if conflicting_collectors(tokens.iter().map(|t| t.value.as_str())) {
        return Err("同时启用了多个垃圾收集器，请只保留一种 GC".into());
    }
    heap.min_bytes = ylmcl_core::jvm::lower_bound(tokens.iter().map(|t| t.value.as_str()))?;
    heap.aikar = AIKAR.iter().all(|v| tokens.iter().any(|t| &t.value == v));
    Ok(heap)
}

pub fn inspect(source: &str) -> Result<Heap, String> {
    inspect_tokens(&tokenize(source)?)
}

pub fn options(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source)?;
    inspect_tokens(&tokens)?.validate_bounds()?;
    Ok(tokens.into_iter().map(|t| t.value).collect())
}

// Replace the effective value at its original position; remove shadowed
// heap options. Untouched tokens (including their quoting) and gaps are copied
// from the original bytes rather than reserialized from decoded argv.
fn rewrite(
    source: &str,
    tokens: &[Token],
    heap_set: Option<(u64, bool)>,
    remove_preset: bool,
    add_preset: bool,
) -> Result<String, String> {
    let mut out = String::with_capacity(source.len());
    let mut end = 0;
    let last_max = tokens.iter().rposition(|t| max_heap(&t.value).is_some());
    let floor = |s: &str| initial_heap(s).is_some() || ylmcl_core::jvm::minimum_heap(s).is_some();
    let last_min = tokens.iter().rposition(|t| floor(&t.value));
    for (index, t) in tokens.iter().enumerate() {
        out.push_str(&source[end..t.span.start]);
        if let Some((mib, align)) =
            heap_set.filter(|(_, align)| max_heap(&t.value).is_some() || *align && floor(&t.value))
        {
            if Some(index) == last_max {
                out.push_str(&format!("-Xmx{mib}M"));
            }
            if align && Some(index) == last_min {
                out.push_str(&format!("-Xms{mib}M"));
            }
        } else if !remove_preset || !AIKAR.contains(&t.value.as_str()) {
            out.push_str(&source[t.span.clone()]);
        }
        end = t.span.end;
    }
    out.push_str(&source[end..]);
    let mut append = |value: &str| {
        if !out.is_empty() && !out.ends_with(|c: char| c.is_ascii_whitespace()) {
            out.push(' ');
        }
        out.push_str(value);
    };
    if let Some((mib, align)) = heap_set {
        if align && last_min.is_none() {
            append(&format!("-Xms{mib}M"));
        }
        if last_max.is_none() {
            append(&format!("-Xmx{mib}M"));
        }
    }
    if add_preset {
        for flag in AIKAR {
            if !tokens.iter().any(|t| &t.value == flag) {
                append(flag);
            }
        }
    }
    options(&out)?;
    Ok(out)
}

pub fn set_max_mib(source: &str, mib: u64) -> Result<String, String> {
    let bytes = mib
        .checked_mul(MIB)
        .filter(|n| *n > 0)
        .ok_or("无效的最大堆内存")?;
    let tokens = tokenize(source)?;
    let heap = inspect_tokens(&tokens)?;
    let align = heap.aikar || heap.min_bytes.is_some_and(|n| n > bytes);
    if heap.max_bytes == Some(bytes) && (!align || heap.min_bytes == Some(bytes)) {
        return Ok(source.to_owned());
    }
    rewrite(source, &tokens, Some((mib, align)), false, false)
}

fn same_flag(a: &str, b: &str) -> bool {
    fn key(s: &str) -> (&str, &str) {
        let s = s.split('=').next().unwrap_or(s);
        if let Some(rest) = s.strip_prefix("-XX:") {
            ("-XX:", rest.trim_start_matches(['+', '-']))
        } else {
            ("", s)
        }
    }
    key(a) == key(b)
}

pub fn set_aikar(source: &str, enabled: bool, max_mib: Option<u64>) -> Result<String, String> {
    let tokens = tokenize(source)?;
    if !enabled {
        return rewrite(source, &tokens, None, true, false);
    }
    inspect_tokens(&tokens)?;
    if tokens.iter().any(|t| {
        let v = &t.value;
        !AIKAR.contains(&v.as_str())
            && (AIKAR.iter().any(|flag| same_flag(v, flag))
                || v.starts_with("-XX:+Use") && v.ends_with("GC"))
    }) {
        return Err(
            "现有 JVM 参数与 Aikar 预设冲突。请在原始参数中核对 GC 和同名选项；本次没有更改草稿。"
                .into(),
        );
    }
    let max = max_mib
        .filter(|n| *n > 0)
        .ok_or("请先选择本机可用的最大堆内存")?;
    rewrite(source, &tokens, Some((max, true)), false, true)
}

#[test]
fn heap_aliases_and_collectors_cannot_bypass_the_editor() {
    assert!(options("-XX:MinHeapSize=4G -Xmx2G").is_err());
    assert_eq!(
        options(&set_max_mib("-XX:MinHeapSize=4G -Xmx6G", 2048).unwrap()).unwrap(),
        ["-Xms2048M", "-Xmx2048M"]
    );
    let s = "-XX:InitialHeapSize=2G -Xmx4G -XX:MaxHeapSize=3G";
    assert_eq!(inspect(s).unwrap().max_mib(), Some(3072));
    assert_eq!(
        options(&set_max_mib(s, 1024).unwrap()).unwrap(),
        ["-Xms1024M", "-Xmx1024M"]
    );
    assert!(options("-XX:+UseG1GC -XX:+UseParallelGC").is_err());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jvm_rewrite_preserves_other_bytes_and_can_repair_heap_bounds() {
        let start = " \t\"-Dtitle=C:\\两 人\\世界\"\r\n-Xms8G \t-Xmx10G  --add-opens java.base/java.lang=ALL-UNNAMED ";
        let edit = set_max_mib(start, 4097).unwrap();
        assert_eq!(edit, " \t\"-Dtitle=C:\\两 人\\世界\"\r\n-Xms4097M \t-Xmx4097M  --add-opens java.base/java.lang=ALL-UNNAMED ");
        assert_eq!(inspect(&edit).unwrap().max_mib(), Some(4097));
        assert_eq!(options(&edit).unwrap()[0], "-Dtitle=C:\\两 人\\世界");
        assert!(set_max_mib("-Dfoo=\"unfinished -Xmx2G", 4097).is_err());
        assert!(options("-Xmx2G -jar wrong.jar").is_err());
        assert!(options("@other.args").is_err());
    }

    #[test]
    fn preset_does_not_override_custom_gc_or_consume_unrelated_options() {
        let original = "-Xmx2G -Dtitle=\"a b\"";
        let preset = set_aikar(original, true, Some(2048)).unwrap();
        assert!(inspect(&preset).unwrap().aikar);
        assert_eq!(inspect(&preset).unwrap().min_bytes, Some(2048 * MIB));
        assert!(set_aikar("-Xmx2G -XX:+UseZGC", true, Some(2048)).is_err());
        assert!(set_aikar("-Xmx2G -XX:MaxGCPauseMillis=100", true, Some(2048)).is_err());
        let off = set_aikar(&preset, false, None).unwrap();
        assert_eq!(
            options(&off).unwrap(),
            ["-Xmx2048M", "-Dtitle=a b", "-Xms2048M"]
        );
    }
}
