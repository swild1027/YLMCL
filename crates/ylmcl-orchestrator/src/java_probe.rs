use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaObservation {
    pub version: String,
    pub major: i32,
    pub architecture: String,
    pub vendor: Option<String>,
    pub early_access: bool,
    pub home: Option<std::path::PathBuf>,
}

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const PIPE_LIMIT: usize = 64 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[derive(Clone, Copy)]
enum Stream {
    Stdout,
    Stderr,
}

impl Stream {
    fn name(self) -> &'static str {
        match self {
            Stream::Stdout => "stdout",
            Stream::Stderr => "stderr",
        }
    }
}

#[cfg(windows)]
mod recent;

/// Discovery deliberately refreshes the actual runtime, even after a recent hit.
pub fn probe(path: &Path) -> Result<JavaObservation, String> {
    verified(path, &[], false, || parse(&run(path, &[])?))
}
pub fn for_launch(path: &Path) -> Result<JavaObservation, String> {
    verified(path, &[], true, || parse(&run(path, &[])?))
}

pub(super) fn verified(
    path: &Path,
    flags: &'static [&'static str],
    allow_hit: bool,
    check: impl FnOnce() -> Result<JavaObservation, String>,
) -> Result<JavaObservation, String> {
    #[cfg(windows)]
    {
        recent::probe(path, flags, allow_hit, check)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, flags, allow_hit);
        check()
    }
}

pub(super) fn run(path: &Path, options: &[&str]) -> Result<String, String> {
    let mut command = Command::new(path);
    // Probing can happen on discovery, before the user chooses to launch.
    // Never execute agents injected via inherited Java launcher options.
    for key in ["JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS", "JDK_JAVA_OPTIONS"] {
        command.env_remove(key);
    }
    // Older Windows JVMs and newer JVM stderr streams can use the active
    // code page when redirected. The probe parses UTF-8, including java.home;
    // do not damage non-ASCII installation paths or relax the root check.
    // These properties apply only to the probe, never the game/server JVM.
    #[cfg(windows)]
    command.args([
        "-Dfile.encoding=UTF-8",
        "-Dsun.stderr.encoding=UTF-8",
        "-Dstderr.encoding=UTF-8",
    ]);
    command
        .args(options)
        .arg("-XshowSettings:properties")
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    probe_command(command)
}

fn probe_command(mut command: Command) -> Result<String, String> {
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|err| format!("failed to start java: {err}"))?;

    let stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("failed to capture java stdout".to_string());
        }
    };

    let stderr = match child.stderr.take() {
        Some(stderr) => stderr,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("failed to capture java stderr".to_string());
        }
    };

    let (failed_tx, failed_rx) = mpsc::channel();
    let stdout_tx = failed_tx.clone();

    let stdout_handle = match thread::Builder::new()
        .name("java-probe-stdout".to_string())
        .spawn(move || read_capped(stdout, Stream::Stdout, stdout_tx))
    {
        Ok(handle) => handle,
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("failed to start java stdout reader: {err}"));
        }
    };

    let stderr_handle = match thread::Builder::new()
        .name("java-probe-stderr".to_string())
        .spawn(move || read_capped(stderr, Stream::Stderr, failed_tx))
    {
        Ok(handle) => handle,
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = join_reader(stdout_handle);
            return Err(format!("failed to start java stderr reader: {err}"));
        }
    };

    let status = loop {
        if failed_rx.try_recv().is_ok() {
            let _ = child.kill();
            let _ = child.wait();
            let stdout = join_reader(stdout_handle);
            let stderr = join_reader(stderr_handle);
            return Err(reader_error(stdout, stderr));
        }

        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = join_reader(stdout_handle);
                let _ = join_reader(stderr_handle);
                return Err(format!("failed waiting for java: {err}"));
            }
        }

        if started.elapsed() >= PROBE_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            let _ = join_reader(stdout_handle);
            let _ = join_reader(stderr_handle);
            return Err("java probe timed out after 3 seconds".to_string());
        }

        thread::sleep(POLL_INTERVAL);
    };

    let stdout = join_reader(stdout_handle);
    let stderr = join_reader(stderr_handle);
    let stdout = stdout?;
    let stderr = stderr?;

    if !status.success() {
        return Err(format!("java probe exited with {status}"));
    }

    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    let mut text = String::with_capacity(stdout.len() + stderr.len() + 1);
    text.push_str(&stdout);
    text.push('\n');
    text.push_str(&stderr);

    Ok(text)
}

fn read_capped<R: std::io::Read + Send + 'static>(
    mut reader: R,
    stream: Stream,
    failed: mpsc::Sender<()>,
) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];

    loop {
        match reader.read(&mut buf) {
            Ok(0) => return Ok(data),
            Ok(n) => {
                if data.len() + n > PIPE_LIMIT {
                    let _ = failed.send(());
                    return Err(format!(
                        "java {} exceeded {} bytes",
                        stream.name(),
                        PIPE_LIMIT
                    ));
                }
                data.extend_from_slice(&buf[..n]);
            }
            Err(err) => {
                let _ = failed.send(());
                return Err(format!("failed reading java {}: {err}", stream.name()));
            }
        }
    }
}

fn join_reader(handle: thread::JoinHandle<Result<Vec<u8>, String>>) -> Result<Vec<u8>, String> {
    match handle.join() {
        Ok(result) => result,
        Err(_) => Err("java probe reader thread panicked".to_string()),
    }
}

fn reader_error(stdout: Result<Vec<u8>, String>, stderr: Result<Vec<u8>, String>) -> String {
    stdout
        .err()
        .or_else(|| stderr.err())
        .unwrap_or_else(|| "java output reader stopped".to_string())
}

pub(crate) fn parse(text: &str) -> Result<JavaObservation, String> {
    let mut version: Option<String> = None;
    let mut runtime_version: Option<String> = None;
    let mut vendor: Option<String> = None;
    let mut architecture: Option<String> = None;
    let mut home = None;

    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };

        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }

        match key {
            "java.version" => version = Some(value.to_string()),
            "java.runtime.version" => runtime_version = Some(value.to_string()),
            "java.vendor" => vendor = Some(value.to_string()),
            "os.arch" => architecture = Some(value.to_string()),
            "java.home" => home = Some(std::path::PathBuf::from(value)),
            _ => {}
        }
    }

    let version = runtime_version
        .or(version)
        .or_else(|| banner_version(text))
        .ok_or_else(|| {
            "could not determine Java version from properties or version banner".to_string()
        })?;

    let architecture = architecture
        .ok_or_else(|| "could not determine Java architecture from os.arch".to_string())?;

    let major =
        parse_major(&version).ok_or_else(|| format!("unsupported Java version: {version}"))?;

    let early_access = version.contains("-ea") || version.contains("-internal");

    Ok(JavaObservation {
        version,
        major,
        architecture: normalize_arch(&architecture).to_string(),
        vendor,
        early_access,
        home,
    })
}

fn banner_version(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim_start();
        let Some(rest) = line
            .strip_prefix("openjdk version \"")
            .or_else(|| line.strip_prefix("java version \""))
        else {
            continue;
        };

        let Some(end) = rest.find('"') else {
            continue;
        };
        let candidate = &rest[..end];

        if parse_major(candidate).is_some() {
            return Some(candidate.to_string());
        }
    }

    None
}

pub(crate) fn parse_major(version: &str) -> Option<i32> {
    let version = version.trim();
    let (first, rest) = leading_digits(version)?;
    let first = first.parse::<i32>().ok()?;

    if first == 1 {
        if let Some(rest) = rest.strip_prefix('.') {
            let (minor, _) = leading_digits(rest)?;
            let major = minor.parse::<i32>().ok()?;
            return (major > 0).then_some(major);
        }
    }

    (first > 0).then_some(first)
}

fn leading_digits(text: &str) -> Option<(&str, &str)> {
    let end = text
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();

    if end == 0 {
        None
    } else {
        Some((&text[..end], &text[end..]))
    }
}

pub(crate) fn normalize_arch(arch: &str) -> &str {
    match arch {
        "amd64" | "x86_64" => "x86_64",
        "i386" | "i486" | "i586" | "i686" | "x86" => "x86",
        "arm64" => "aarch64",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_fixture() {
        let Ok(mode) = std::env::var("YLMCL_JAVA_PROBE_FIXTURE") else {
            return;
        };
        match mode.as_str() {
            "timeout" => thread::sleep(Duration::from_secs(30)),
            "overflow" => {
                use std::io::Write;
                std::io::stderr()
                    .write_all(&vec![b'x'; PIPE_LIMIT + 8192])
                    .unwrap();
            }
            _ => panic!("unknown fixture mode"),
        }
    }

    fn fixture(mode: &str) -> Command {
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.args(["--exact", "java_probe::tests::child_fixture", "--nocapture"])
            .env("YLMCL_JAVA_PROBE_FIXTURE", mode)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        c
    }
    #[test]
    fn reaps_a_timed_out_probe() {
        let started = Instant::now();
        assert!(probe_command(fixture("timeout"))
            .unwrap_err()
            .contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(8));
    }
    #[test]
    fn rejects_excessive_output_without_blocking_on_full_pipes() {
        let started = Instant::now();
        assert!(probe_command(fixture("overflow"))
            .unwrap_err()
            .contains("exceeded"));
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    #[test]
    fn parses_java_8_properties() {
        let text = r#"
Property settings:
    java.version = 1.8.0_402
    java.runtime.version = 1.8.0_402-b06
    java.vendor = Oracle Corporation
    os.arch = amd64
java version "1.8.0_402"
Java(TM) SE Runtime Environment (build 1.8.0_402-b06)
"#;

        let observation = parse(text).expect("java 8 should parse");

        assert_eq!(observation.version, "1.8.0_402-b06");
        assert_eq!(observation.major, 8);
        assert_eq!(observation.architecture, "x86_64");
        assert_eq!(observation.vendor.as_deref(), Some("Oracle Corporation"));
        assert!(!observation.early_access);
    }

    #[test]
    fn parses_modern_early_access() {
        let text = r#"
Property settings:
    java.version = 21.0.2-ea
    java.vendor = Eclipse Adoptium
    os.arch = arm64
openjdk version "21.0.2-ea" 2024-01-16
"#;

        let observation = parse(text).expect("ea should parse");

        assert_eq!(observation.version, "21.0.2-ea");
        assert_eq!(observation.major, 21);
        assert_eq!(observation.architecture, "aarch64");
        assert_eq!(observation.vendor.as_deref(), Some("Eclipse Adoptium"));
        assert!(observation.early_access);

        let internal =
            parse("Property settings:\n    java.version = 21.0.2-internal\n    os.arch = x86_64\n")
                .expect("internal version should parse");

        assert_eq!(internal.major, 21);
        assert!(internal.early_access);
    }

    #[test]
    fn rejects_missing_architecture() {
        let text = r#"
Property settings:
    java.version = 17.0.9
    java.vendor = Eclipse Adoptium
openjdk version "17.0.9" 2023-10-17
"#;

        assert!(parse(text).is_err());
    }

    #[test]
    fn rejects_missing_version() {
        let text = r#"
Property settings:
    java.vendor = Eclipse Adoptium
    os.arch = amd64
"#;

        assert!(parse(text).is_err());
    }

    #[test]
    fn ignores_unrelated_version_words() {
        let text = r#"
Property settings:
    java.version.date = 2024-01-16
    java.vendor.version = 21.0.2
    os.arch = amd64
some version "99.0.0"
java version note "1.8.0_402"
"#;

        assert!(parse(text).is_err());
    }

    #[test]
    fn falls_back_to_version_banner() {
        let text = r#"
Property settings:
    java.vendor = Oracle Corporation
    os.arch = x86_64
openjdk version "21.0.2" 2024-01-16
"#;

        let observation = parse(text).expect("banner should supply version");

        assert_eq!(observation.version, "21.0.2");
        assert_eq!(observation.major, 21);
        assert_eq!(observation.architecture, "x86_64");
        assert_eq!(observation.vendor.as_deref(), Some("Oracle Corporation"));
        assert!(!observation.early_access);
    }

    #[test]
    fn normalizes_architectures() {
        assert_eq!(normalize_arch("amd64"), "x86_64");
        assert_eq!(normalize_arch("x86_64"), "x86_64");
        assert_eq!(normalize_arch("i686"), "x86");
        assert_eq!(normalize_arch("arm64"), "aarch64");
        assert_eq!(normalize_arch("aarch64"), "aarch64");
        assert_eq!(normalize_arch("ppc64le"), "ppc64le");
    }
}
