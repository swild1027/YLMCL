//! Launching an installed version: Java discovery, command assembly, spawn.
//!
//! The service reports what it can prove: a JDK that answered \`-version\` with
//! the major the plan requires, the exact command it built, the child pid, and
//! (when asked to wait) the exit code that child returned. It never claims the
//! game reached any internal state: process creation and process exit are the
//! only observable facts.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ylmcl_contract::{
    CommandError, ErrorCode, JavaCandidate, LaunchReport, LaunchRequest, LaunchState,
};
use ylmcl_core::{resolve_legacy_launch_plan, LaunchOptions, LaunchPaths, LaunchPlan};

use crate::AppConfig;

const ALLOWED_SCAN_DEPTH: usize = 2;
const MAX_CANDIDATES: usize = 24;

pub(crate) async fn launch(
    config: &AppConfig,
    request: LaunchRequest,
) -> Result<LaunchReport, CommandError> {
    let game_dir =
        std::path::absolute(&request.game_dir).unwrap_or_else(|_| request.game_dir.clone());
    let marker = game_dir
        .join("versions")
        .join(&request.version)
        .join(format!("{}.json", request.version));
    if !marker.is_file() {
        return Err(CommandError::invalid_argument(format!(
            "version {} is not installed in {}: {} is missing",
            request.version,
            game_dir.display(),
            marker.display()
        )));
    }
    let path_options = LaunchOptions {
        player_name: request
            .player_name
            .clone()
            .unwrap_or_else(|| "Player".to_string()),
        memory_mb: request.memory_mb.unwrap_or(4096),
        ..LaunchOptions::default()
    };
    let paths = LaunchPaths::new(&game_dir, &game_dir);
    let plan =
        resolve_legacy_launch_plan(&paths, &request.version, &path_options).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot plan launch: {error}"),
            )
        })?;
    if !plan.client_jar.is_file() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("client jar is missing: {}", plan.client_jar.display()),
        ));
    }

    let started = Instant::now();
    let (program, args, java, java_major, java_source, candidates) =
        resolve_program(config, &request, &plan)?;
    let mut command = Command::new(&program);
    command.args(&args);
    command.current_dir(&plan.game_dir);
    command.stdin(Stdio::null());
    command.stdout(Stdio::inherit());
    command.stderr(Stdio::inherit());
    let mut child = command.spawn().map_err(|error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!("cannot start {}: {error}", program.display()),
        )
    })?;
    let pid = child.id();
    let (state, exit_code, timed_out) = if request.wait {
        wait_for_exit(&mut child, request.timeout_ms).await?
    } else {
        (LaunchState::ProcessStarted, None, false)
    };
    Ok(LaunchReport {
        version: plan.id.clone(),
        game_dir: plan.game_dir.clone(),
        java,
        java_major,
        java_source,
        main_class: plan.main_class.clone(),
        classpath_entries: plan.classpath.len(),
        pid,
        state,
        exit_code,
        timed_out,
        elapsed_ms: started.elapsed().as_millis() as u64,
        candidates,
    })
}

async fn wait_for_exit(
    child: &mut Child,
    timeout_ms: Option<u64>,
) -> Result<(LaunchState, Option<i32>, bool), CommandError> {
    let deadline = timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((LaunchState::Exited, status.code(), false)),
            Ok(None) => {}
            Err(error) => {
                return Err(CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("cannot wait for the game process: {error}"),
                ))
            }
        }
        if let Some(deadline) = deadline {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Ok((LaunchState::Exited, None, true));
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

type ResolvedProgram = (
    PathBuf,
    Vec<String>,
    PathBuf,
    i32,
    String,
    Vec<JavaCandidate>,
);

fn resolve_program(
    config: &AppConfig,
    request: &LaunchRequest,
    plan: &LaunchPlan,
) -> Result<ResolvedProgram, CommandError> {
    let mut args = plan.jvm_args.clone();
    args.push(plan.main_class.clone());
    args.extend(plan.game_args.iter().cloned());
    if let Some(hook) = config.launch_test_hook.as_ref() {
        return Ok((
            hook.program.clone(),
            hook.args.clone(),
            hook.program.clone(),
            0,
            "test hook".to_string(),
            Vec::new(),
        ));
    }
    let (java, java_major, java_source, candidates) =
        discover_java(request.java.as_deref(), plan.java_major)?;
    Ok((
        java.clone(),
        args,
        java,
        java_major,
        java_source,
        candidates,
    ))
}

pub(crate) fn discover_java(
    explicit: Option<&Path>,
    required_major: i32,
) -> Result<(PathBuf, i32, String, Vec<JavaCandidate>), CommandError> {
    let (candidates, exact) = inspect_candidates(explicit, required_major);
    if let Some(index) = exact {
        let candidate = &candidates[index];
        return Ok((
            candidate.path.clone(),
            candidate.major.unwrap_or_default(),
            candidate.note.clone(),
            candidates,
        ));
    }
    let mut reason = format!("no Java {required_major} runtime answered; inspect:");
    for candidate in candidates.iter().take(8) {
        reason.push_str(&format!(
            " {} ({}: {})",
            candidate.path.display(),
            candidate.source,
            candidate.note
        ));
    }
    Err(CommandError::invalid_argument(reason))
}

fn candidate_paths(explicit: Option<&Path>) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut push = |path: PathBuf, source: String| {
        let key = path.to_string_lossy().to_lowercase();
        let dedupe = PathBuf::from(key);
        if seen.insert(dedupe) {
            out.push((path, source));
        }
    };
    if let Some(explicit) = explicit {
        push(explicit.to_path_buf(), "explicit --java".to_string());
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        push(
            PathBuf::from(home).join("bin").join(java_exe()),
            "JAVA_HOME".to_string(),
        );
    }
    if let Some(path) = std::env::var_os("PATH") {
        for entry in std::env::split_paths(&path) {
            push(entry.join(java_exe()), "PATH".to_string());
        }
    }
    for root in scan_roots() {
        collect_scan(&root, 0, &mut push);
    }
    out
}

fn scan_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for key in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "USERPROFILE",
    ] {
        if let Some(value) = std::env::var_os(key) {
            let base = PathBuf::from(value);
            if key == "LOCALAPPDATA" {
                roots.push(base.join("Programs"));
            } else if key == "USERPROFILE" {
                roots.push(base.join(".jdks"));
            } else {
                for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "BellSoft"] {
                    roots.push(base.join(vendor));
                }
            }
        }
    }
    roots
}

fn collect_scan(root: &Path, depth: usize, push: &mut impl FnMut(PathBuf, String)) {
    let direct = root.join("bin").join(java_exe());
    if direct.is_file() {
        push(direct, format!("scan {}", root.display()));
    }
    if depth >= ALLOWED_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    children.sort();
    for child in children {
        collect_scan(&child, depth + 1, push);
    }
}

fn inspect_candidates(
    explicit: Option<&Path>,
    required_major: i32,
) -> (Vec<JavaCandidate>, Option<usize>) {
    let mut candidates = Vec::new();
    let mut exact = None;
    for (index, (path, source)) in candidate_paths(explicit).into_iter().enumerate() {
        if index >= MAX_CANDIDATES {
            break;
        }
        let is_explicit = source == "explicit --java";
        let major = if path.is_file() {
            probe_major(&path)
        } else {
            None
        };
        let note = match major {
            Some(major) => format!("Java {major}"),
            None if !path.is_file() => "no such executable".to_string(),
            None => "did not answer -version".to_string(),
        };
        if explicit.is_some() && !is_explicit {
            candidates.push(JavaCandidate {
                path,
                source,
                major,
                note,
            });
            continue;
        }
        let matched = major == Some(required_major);
        candidates.push(JavaCandidate {
            path,
            source,
            major,
            note: if matched {
                format!("{note}, matches the plan")
            } else {
                note
            },
        });
        if matched && exact.is_none() {
            exact = Some(candidates.len() - 1);
        }
    }
    (candidates, exact)
}

fn probe_major(path: &Path) -> Option<i32> {
    let output = Command::new(path)
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    parse_java_major(&text)
}

/// Parse the major from \`java -version\` output: \`version "1.8.0_402"\` is 8,
/// \`openjdk version "21.0.2"\` is 21. Anything else is not a version line.
pub(crate) fn parse_java_major(output: &str) -> Option<i32> {
    for line in output.lines() {
        let Some(start) = line.find("version \"") else {
            continue;
        };
        let rest = &line[start + "version \"".len()..];
        let Some(end) = rest.find('"') else { continue };
        let token = &rest[..end];
        let mut parts = token.split(['.', '_', '-']);
        let first = parts.next()?.parse::<i32>().ok()?;
        if first == 1 {
            return parts.next()?.parse::<i32>().ok();
        }
        return Some(first);
    }
    None
}

fn java_exe() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join("launch");
        std::fs::create_dir_all(&base).unwrap();
        let dir = base.join(format!("{tag}-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn shell(exit_code: i32) -> (PathBuf, Vec<String>) {
        if cfg!(windows) {
            (
                PathBuf::from(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string())),
                vec!["/c".to_string(), "exit".to_string(), exit_code.to_string()],
            )
        } else {
            (
                PathBuf::from("/bin/sh"),
                vec!["-c".to_string(), format!("exit {exit_code}")],
            )
        }
    }

    #[test]
    fn version_lines_map_to_java_majors() {
        assert_eq!(parse_java_major("java version \"1.8.0_402\""), Some(8));
        assert_eq!(
            parse_java_major("openjdk version \"21.0.2\" 2024-01-16"),
            Some(21)
        );
        assert_eq!(parse_java_major("java version \"25\""), Some(25));
        assert_eq!(parse_java_major("no version here"), None);
        assert_eq!(parse_java_major("java version \"1.8\""), Some(8));
    }

    #[test]
    fn an_explicit_missing_java_is_reported_with_its_origin() {
        let dir = temp_dir("missing-java");
        let missing = dir.join("bin").join("java.exe");
        let error = discover_java(Some(&missing), 8).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("no Java 8"), "{message}");
        assert!(message.contains("explicit --java"), "{message}");
        assert!(message.contains("no such executable"), "{message}");
    }

    #[test]
    fn an_explicit_java_outranks_the_environment() {
        let dir = temp_dir("explicit-first");
        let fake = dir.join("java.exe");
        std::fs::write(&fake, b"not a real java").unwrap();
        let (_, exact) = inspect_candidates(Some(&fake), 8);
        assert!(exact.is_none(), "a broken explicit java must not match");
        let (candidates, _) = inspect_candidates(Some(&fake), 8);
        assert_eq!(candidates[0].source, "explicit --java");
    }

    #[tokio::test]
    async fn waiting_reports_the_child_exit_code() {
        let (program, args) = shell(7);
        let mut child = Command::new(program)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (state, code, timed_out) = wait_for_exit(&mut child, Some(10_000)).await.unwrap();
        assert_eq!(state, LaunchState::Exited);
        assert_eq!(code, Some(7));
        assert!(!timed_out);
    }

    #[tokio::test]
    async fn a_timeout_terminates_the_child_and_says_so() {
        let (program, args) = if cfg!(windows) {
            (
                PathBuf::from(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string())),
                vec![
                    "/c".to_string(),
                    "ping".to_string(),
                    "-n".to_string(),
                    "30".to_string(),
                    "127.0.0.1".to_string(),
                ],
            )
        } else {
            (
                PathBuf::from("/bin/sh"),
                vec!["-c".to_string(), "sleep 30".to_string()],
            )
        };
        let mut child = Command::new(program)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (state, code, timed_out) = wait_for_exit(&mut child, Some(150)).await.unwrap();
        assert_eq!(state, LaunchState::Exited);
        assert_eq!(code, None);
        assert!(timed_out);
    }

    #[tokio::test]
    async fn an_uninstalled_version_is_rejected_before_any_process() {
        let dir = temp_dir("uninstalled");
        let request = LaunchRequest::new("1.8.9", &dir);
        let error = launch(&AppConfig::default(), request).await.unwrap_err();
        let message = error.to_string();
        assert!(message.contains("is not installed"), "{message}");
        assert!(message.contains("1.8.9.json"), "{message}");
    }
}
