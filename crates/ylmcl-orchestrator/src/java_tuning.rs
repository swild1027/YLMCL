//! Opt-in VM selection. Never replay user agents, external argument files or
//! credentials in a probe. The probe tests the selected binary, not the version JSON.
use std::path::Path;
use ylmcl_core::jvm::collector;

const G1: &str = "-XX:+UseG1GC";
const Z: &str = "-XX:+UseZGC";
const GENERATIONAL: &str = "-XX:+ZGenerational";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tuning {
    Balanced,
    GenerationalZ,
    Explicit,
    Unsupported,
}

impl Tuning {
    pub fn description(self) -> &'static str {
        match self {
            Self::Balanced => "G1 · 由 Java 根据实际负载调整回收节奏",
            Self::GenerationalZ => "分代 ZGC · 优先减少停顿",
            Self::Explicit => "沿用已有的 JVM 或整合包选项",
            Self::Unsupported => "未确认支持推荐方案，沿用原参数",
        }
    }
}

#[cfg(test)]
fn compatible(text: &str, expected: &[&str]) -> Option<i32> {
    verified_vm(text, expected).map(|vm| vm.major)
}
fn verified_vm(text: &str, expected: &[&str]) -> Option<super::java_probe::JavaObservation> {
    let vm = super::java_probe::parse(text).ok()?;
    let hotspot = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("java.vm.name = "))
        .any(|v| v.contains("HotSpot") || v.starts_with("OpenJDK 64-Bit Server VM"));
    let reported = text.lines().any(|line| {
        let flags = line.split_ascii_whitespace();
        expected
            .iter()
            .all(|expected| flags.clone().any(|f| f == *expected))
    });
    (hotspot && reported).then_some(vm)
}

fn supports(java: &Path, flags: &'static [&'static str]) -> Option<i32> {
    let mut opts = vec!["-Xms64M", "-Xmx256M", "-XX:+PrintCommandLineFlags"];
    opts.extend_from_slice(flags);
    super::java_probe::verified(java, flags, true, || {
        let output = super::java_probe::run(java, &opts)?;
        verified_vm(&output, flags).ok_or_else(|| "unconfirmed VM capabilities".to_owned())
    })
    .ok()
    .map(|vm| vm.major)
}

/// Never replace a distribution's chosen GC, e.g. the ZGC branch of 26.1+.
/// An unsupported VM simply keeps its own ergonomics.
pub fn apply(java: &Path, args: &mut Vec<String>) -> Tuning {
    if args.iter().any(|s| {
        s.starts_with('@')
            || collector(s).is_some()
            || s.starts_with("-Xgc:")
            || s.starts_with("-XX:Flags=")
    }) || ["_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS"]
        .iter()
        .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
    {
        return Tuning::Explicit;
    }
    if !supports(java, &[G1]).is_some_and(|major| major >= 8) {
        return Tuning::Unsupported;
    }
    args.push(G1.into());
    Tuning::Balanced
}

pub fn confirm_g1(java: &Path, major: i32) -> Result<Tuning, &'static str> {
    if supports(java, &[G1]) != Some(major) {
        return Err("所选 Java 未确认支持 G1。请改用 JVM 默认策略或选择支持 G1 的 Java。");
    }
    Ok(Tuning::Balanced)
}

/// JDK 21/22 require the opt-in flag. JDK 23 made generational the
/// default; later VMs may reject the old flag entirely.
pub fn confirm_zgc(
    java: &Path,
    major: i32,
    args: &mut Vec<String>,
) -> Result<Tuning, &'static str> {
    if major < 21 || args.iter().any(|s| s == "-XX:-ZGenerational") {
        return Err("分代 ZGC 需要支持它的 Java 21 或更新版本。请改用 G1，或检查自定义参数。");
    }
    let flags: &[&str] = if major < 23 { &[Z, GENERATIONAL] } else { &[Z] };
    if supports(java, flags) != Some(major) {
        return Err("当前 Java 未确认支持分代 ZGC，请改用 G1 或更换 Java。");
    }
    if major < 23 && !args.iter().any(|s| s == GENERATIONAL) {
        args.push(GENERATIONAL.into());
    }
    Ok(Tuning::GenerationalZ)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepted_options_are_not_a_capability_witness() {
        let s = format!("java.vm.name = OpenJDK 64-Bit Server VM\njava.version = 21\nos.arch = amd64\n{Z} {GENERATIONAL}");
        assert_eq!(compatible(&s, &[Z, GENERATIONAL]), Some(21));
        assert_eq!(
            compatible(&s.replace(GENERATIONAL, ""), &[Z, GENERATIONAL]),
            None
        );
        assert_eq!(
            compatible(
                &s.replace("OpenJDK 64-Bit Server VM", "Eclipse OpenJ9 VM"),
                &[Z]
            ),
            None
        );
    }
    #[test]
    fn openj9_cannot_prove_g1_by_accepting_an_option() {
        let text =
            "java.vm.name = Eclipse OpenJ9 VM\njava.version = 21\nos.arch = amd64\n-XX:+UseG1GC";
        assert_eq!(compatible(text, &[G1]), None);
    }
    #[test]
    fn explicit_options_win_without_a_probe() {
        for flag in [G1, Z, "-XX:-UseG1GC", "@args", "-Xgc:concurrentScavenge"] {
            let mut args = vec![flag.to_string()];
            assert_eq!(apply(Path::new("missing"), &mut args), Tuning::Explicit);
            assert_eq!(args, [flag]);
        }
        assert!(confirm_zgc(Path::new("missing"), 17, &mut vec![Z.into()]).is_err());
    }

    #[test]
    #[ignore = "requires YLMCL_TUNING_JAVA and an isolated environment with injected Java options"]
    fn discovery_ignores_injected_agents() {
        let java = std::env::var_os("YLMCL_TUNING_JAVA").unwrap();
        let java = Path::new(&java);
        let major = super::super::java_probe::probe(java).unwrap().major;
        confirm_g1(java, major).unwrap();
        if major >= 21 {
            confirm_zgc(java, major, &mut vec![Z.into()]).unwrap();
        }
        // Neither discovery nor capability checks may mutate the real
        // launch environment. The ordinary child deliberately retains it.
        assert!(["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"]
            .iter()
            .any(|k| std::env::var_os(k).is_some()));
    }

    #[test]
    #[ignore = "requires an actual HotSpot JDK at YLMCL_TUNING_JAVA"]
    fn real_selected_vm_reports_the_profile() {
        let path = std::env::var_os("YLMCL_TUNING_JAVA").unwrap();
        let java = Path::new(&path);
        let major = super::super::java_probe::probe(java).unwrap().major;
        let mut args = vec!["-Xmx2G".into(), "-Xms512M".into()];
        assert_eq!(apply(java, &mut args), Tuning::Balanced);
        let mut opts = args.iter().map(String::as_str).collect::<Vec<_>>();
        opts.push("-XX:+PrintCommandLineFlags");
        let flags = super::super::java_probe::run(java, &opts).unwrap();
        for expected in [
            G1,
            "-XX:InitialHeapSize=536870912",
            "-XX:MaxHeapSize=2147483648",
        ] {
            assert!(
                flags.split_ascii_whitespace().any(|s| s == expected),
                "{expected}"
            );
        }
        if major >= 21 {
            let mut z = vec![Z.into()];
            confirm_zgc(java, major, &mut z).unwrap();
            assert_eq!(z.iter().any(|f| f == GENERATIONAL), major < 23);
        }
    }
}
