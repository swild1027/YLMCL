//! Launching an installed version: Java discovery, command assembly, spawn.
//!
//! The service reports what it can prove: a JDK that answered \`-version\` with
//! the major the plan requires, the exact command it built, the child pid, and
//! (when asked to wait) the exit code that child returned. It never claims the
//! game reached any internal state: process creation and process exit are the
//! only observable facts.

use std::collections::HashSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ylmcl_contract::{
    CommandError, ErrorCode, GcSetting, JavaCandidate, LaunchState, VersionSettingsOverrides,
};
use ylmcl_core::launch::GarbageCollector;
use ylmcl_core::{resolve_legacy_launch_plan, safe_name, LaunchOptions, LaunchPaths};

use crate::AppConfig;

const ALLOWED_SCAN_DEPTH: usize = 2;
const MAX_CANDIDATES: usize = 24;

pub(crate) fn game_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW; game owns its GUI.
    }
    command
}

#[cfg(windows)]
pub(crate) fn set_game_window_title(pid: u32, title: &[u16]) {
    use std::ffi::c_void;
    type Window = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: unsafe extern "system" fn(Window, isize) -> i32,
            state: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(window: Window, pid: *mut u32) -> u32;
        fn IsWindowVisible(window: Window) -> i32;
        fn GetClassNameW(window: Window, class: *mut u16, capacity: i32) -> i32;
        fn GetWindowTextW(window: Window, text: *mut u16, capacity: i32) -> i32;
        fn SendMessageTimeoutW(
            window: Window,
            message: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout_ms: u32,
            result: *mut usize,
        ) -> isize;
    }
    struct Target<'a> {
        pid: u32,
        title: &'a [u16],
    }
    unsafe extern "system" fn visit(window: Window, state: isize) -> i32 {
        // EnumWindows invokes the callback synchronously with our borrowed state.
        let target = unsafe { &*(state as *const Target<'_>) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if pid != target.pid || unsafe { IsWindowVisible(window) } == 0 {
            return 1;
        }
        let mut class = [0; 32];
        let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        let class = String::from_utf16_lossy(&class[..len as usize]);
        if !matches!(
            class.as_str(),
            "GLFW30" | "LWJGL" | "SDL_app" | "SunAwtFrame"
        ) {
            return 1;
        }
        let mut caption = [0; 513];
        let len = unsafe { GetWindowTextW(window, caption.as_mut_ptr(), caption.len() as i32) };
        if len == 0 {
            return 1;
        }
        let caption = &caption[..len as usize];
        let desired = &target.title[..target.title.len() - 1];
        if caption == desired {
            return 0;
        }
        let caption = String::from_utf16_lossy(caption);
        // Legacy applets use AWT. Loader diagnostics can use that same class.
        if (class == "SunAwtFrame" && caption != "Minecraft")
            || matches!(caption.as_str(), "SDL_app" | "PopupMessageWindow")
            || caption.starts_with("GLFW")
            || caption.ends_with("Hidden Utility Window")
        {
            return 1;
        }
        {
            const WM_SETTEXT: u32 = 0x000c;
            const SMTO_ABORTIFHUNG: u32 = 0x0002;
            unsafe {
                SendMessageTimeoutW(
                    window,
                    WM_SETTEXT,
                    0,
                    target.title.as_ptr() as isize,
                    SMTO_ABORTIFHUNG,
                    50,
                    std::ptr::null_mut(),
                )
            };
        }
        0
    }
    let target = Target { pid, title };
    unsafe { EnumWindows(visit, &target as *const Target<'_> as isize) };
}

pub(crate) async fn run_pre_launch_command(
    script: &str,
    game_dir: &Path,
    log_path: &Path,
    stdout: &File,
    stderr: &File,
) -> Result<(), CommandError> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = game_command(Path::new("cmd.exe"));
        command
            .args(["/D", "/S", "/C"])
            .raw_arg(format!("\"{script}\""));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = game_command(Path::new("/bin/sh"));
        command.args(["-c", script]);
        command
    };
    let failed = |error: std::io::Error| {
        CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "cannot run the pre-launch command in {}: {error}",
                game_dir.display()
            ),
        )
    };
    command
        .current_dir(game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout.try_clone().map_err(failed)?))
        .stderr(Stdio::from(stderr.try_clone().map_err(failed)?));
    let status = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .status()
        .await
        .map_err(failed)?;
    if !status.success() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!(
                "pre-launch command failed ({status}); see {}",
                log_path.display()
            ),
        ));
    }
    Ok(())
}

/// Everything the caller decided about one launch before Java or the plan is
/// inspected. The runtime layer builds this from a request or an instance
/// document; this module never consults persisted state itself.
#[derive(Clone)]
pub(crate) struct LaunchSpec {
    pub(crate) game_dir: PathBuf,
    pub(crate) local_writable_dir: Option<PathBuf>,
    pub(crate) version: String,
    pub(crate) player_name: String,
    pub(crate) memory_mb: i32,
    pub(crate) uuid: Option<String>,
    /// Short-lived Minecraft session token for an online account. `None` keeps
    /// the legacy offline identity.
    pub(crate) access_token: Option<String>,
    /// Authentication mode for this launch.
    pub(crate) account_type: String,
    pub(crate) authlib_injector: Option<PathBuf>,
    pub(crate) client_id: Option<String>,
    pub(crate) xuid: Option<String>,
    pub(crate) java: Option<PathBuf>,
    pub(crate) settings: VersionSettingsOverrides,
    /// The effective isolation decision resolved from the instance document.
    /// `None` keeps the legacy directory heuristic for instances that never
    /// took part in the policy.
    pub(crate) isolation: Option<bool>,
}

/// A fully resolved command. Starting the child and owning it belongs to the
/// runtime session layer, not here.
pub(crate) struct PreparedLaunch {
    pub(crate) version: String,
    pub(crate) game_dir: PathBuf,
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) java: PathBuf,
    pub(crate) java_major: i32,
    pub(crate) java_source: String,
    pub(crate) main_class: String,
    pub(crate) classpath_entries: usize,
    pub(crate) candidates: Vec<JavaCandidate>,
}

/// The game arguments contain the Minecraft access token. Never render them
/// through a generic debug formatter.
impl std::fmt::Debug for PreparedLaunch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedLaunch")
            .field("version", &self.version)
            .field("game_dir", &self.game_dir)
            .field("program", &self.program)
            .field(
                "args",
                &format!("<{} arguments; tokens redacted>", self.args.len()),
            )
            .field("java", &self.java)
            .field("java_major", &self.java_major)
            .field("java_source", &self.java_source)
            .field("main_class", &self.main_class)
            .field("classpath_entries", &self.classpath_entries)
            .field("candidates", &self.candidates)
            .finish()
    }
}

/// Translate the resolved launch identity into core options. Kept separate so
/// the identity mapping is testable without a real JDK or game arguments.
pub(crate) fn options_for(spec: &LaunchSpec) -> LaunchOptions {
    LaunchOptions {
        player_name: spec.player_name.clone(),
        memory_mb: spec.memory_mb,
        uuid: spec.uuid.clone(),
        access_token: spec.access_token.clone(),
        account_type: spec.account_type.clone(),
        authlib_injector_path: spec
            .authlib_injector
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned()),
        yggdrasil_api_root: spec
            .authlib_injector
            .as_ref()
            .map(|_| crate::littleskin::API_ROOT.to_owned()),
        client_id: spec.client_id.clone(),
        xuid: spec.xuid.clone(),
        isolation: spec.isolation,
        auto_join_server: spec.settings.auto_join_server.clone(),
        jvm_arguments: spec.settings.jvm_arguments.clone(),
        game_arguments: spec.settings.game_arguments.clone().unwrap_or_default(),
        custom_version_info: spec.settings.custom_info.clone(),
        garbage_collector: match spec.settings.gc {
            Some(GcSetting::StandardG1) => GarbageCollector::StandardG1,
            Some(GcSetting::Unspecified) => GarbageCollector::Unspecified,
            Some(GcSetting::FollowGlobal) | None => GarbageCollector::Default,
        },
        ..LaunchOptions::default()
    }
}

pub(crate) fn prepare(
    config: &AppConfig,
    spec: &LaunchSpec,
) -> Result<PreparedLaunch, CommandError> {
    let game_dir = std::path::absolute(&spec.game_dir).unwrap_or_else(|_| spec.game_dir.clone());
    let paths = LaunchPaths::new(&game_dir, &game_dir);
    let paths = if let Some(writable_dir) = &spec.local_writable_dir {
        paths.with_local_writable_dir(writable_dir)
    } else {
        let name = safe_name(&spec.version);
        let marker = game_dir
            .join("versions")
            .join(&name)
            .join(format!("{name}.json"));
        if !marker.is_file() {
            return Err(CommandError::invalid_argument(format!(
                "version {} is not installed in {}: {} is missing",
                spec.version,
                game_dir.display(),
                marker.display()
            )));
        }
        paths
    };
    let path_options = options_for(spec);
    let mut plan =
        resolve_legacy_launch_plan(&paths, &spec.version, &path_options).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot plan launch: {error}"),
            )
        })?;
    plan.resolve_bootstrap_ignore_list();
    if !plan.client_jar.is_file() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("client jar is missing: {}", plan.client_jar.display()),
        ));
    }

    if config.launch_test_hook.is_none() && spec.settings.pre_launch_file_check != Some(false) {
        if let Some(missing) = plan.classpath.iter().find(|path| !path.is_file()) {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "required library is missing: {}; run install/verify before launching",
                    missing.display()
                ),
            ));
        }
    }
    let (program, args, java, java_major, java_source, candidates) =
        resolve_program(config, spec.java.as_deref(), &plan)?;
    #[cfg(windows)]
    if spec.local_writable_dir.is_some() && config.launch_test_hook.is_none() {
        ylmcl_orchestrator::materialize_launch_natives(&plan.natives_dir, &plan.native_archives)
            .map_err(|error| {
                CommandError::new(
                    ErrorCode::InstallFailed,
                    format!("{error}; run install/verify before launching"),
                )
            })?;
    }
    let args = {
        let mut cleaned = Vec::new();
        let mut source = args.into_iter().peekable();
        while let Some(arg) = source.next() {
            if matches!(arg.as_str(), "--clientId" | "--xuid") {
                match source.peek() {
                    None => continue,
                    Some(value) if value.is_empty() => {
                        source.next();
                        continue;
                    }
                    Some(value) if value.starts_with("--") => continue,
                    _ => {}
                }
            }
            cleaned.push(arg);
        }
        cleaned
    };
    Ok(PreparedLaunch {
        version: plan.id.clone(),
        game_dir: plan.game_dir.clone(),
        program,
        args,
        java,
        java_major,
        java_source,
        main_class: plan.main_class.clone(),
        classpath_entries: plan.classpath.len(),
        candidates,
    })
}

pub(crate) async fn wait_for_exit(
    child: &mut Child,
    timeout_ms: Option<u64>,
) -> Result<(LaunchState, Option<i32>, bool), CommandError> {
    let deadline = match timeout_ms {
        Some(ms) => Some(
            Instant::now()
                .checked_add(Duration::from_millis(ms))
                .ok_or_else(|| CommandError::invalid_argument("timeout is too large"))?,
        ),
        None => None,
    };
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
                if let Ok(Some(status)) = child.try_wait() {
                    return Ok((LaunchState::Exited, status.code(), false));
                }
                let kill_error = child.kill().err();
                match child.wait() {
                    Ok(_) => return Ok((LaunchState::Exited, None, true)),
                    Err(wait_error) => {
                        return Err(CommandError::new(
                            ErrorCode::InstallFailed,
                            format!(
                                "cannot terminate the game process after the timeout: kill={kill_error:?}, wait={wait_error}"
                            ),
                        ))
                    }
                }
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
    explicit_java: Option<&Path>,
    plan: &ylmcl_core::LaunchPlan,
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
        discover_java(explicit_java, plan.java_major)?;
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
        if explicit.is_some() && !is_explicit {
            continue;
        }
        let probe = if path.is_file() {
            probe_java(&path)
        } else {
            None
        };
        let major = probe.as_ref().map(|(major, _)| *major);
        let architecture = probe.as_ref().and_then(|(_, arch)| arch.as_deref());
        let compatible_arch = architecture.map(normalize_arch) == Some(std::env::consts::ARCH);
        let note = match major {
            Some(major) => format!(
                "Java {major}, architecture {} (requires {})",
                architecture.unwrap_or("unknown"),
                std::env::consts::ARCH
            ),
            None if !path.is_file() => "no such executable".to_string(),
            None => "did not answer -version".to_string(),
        };
        let matched = major == Some(required_major) && compatible_arch;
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
            break;
        }
    }
    (candidates, exact)
}

fn probe_java(path: &Path) -> Option<(i32, Option<String>)> {
    use std::io::Read;
    let mut child = game_command(path)
        .args(["-XshowSettings:properties", "-version"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let stderr = child.stderr.take()?;
    let out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stdout.take(16384).read_to_end(&mut b);
        b
    });
    let err = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = stderr.take(16384).read_to_end(&mut b);
        b
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(3) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let mut text = String::from_utf8_lossy(&err.join().ok()?).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.join().ok()?));
    Some((parse_java_major(&text)?, java_arch(&text)))
}

fn java_arch(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.trim() == "os.arch").then(|| value.trim().to_string())
    })
}
fn normalize_arch(arch: &str) -> &str {
    match arch {
        "amd64" | "x86_64" => "x86_64",
        "i386" | "i486" | "i586" | "i686" | "x86" => "x86",
        "arm64" | "aarch64" => "aarch64",
        other => other,
    }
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
        let program = std::env::current_exe().unwrap();
        let args = vec![
            "--exact".to_string(),
            "launch::tests::sleeping_child_fixture".to_string(),
        ];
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

    #[test]
    fn an_authorized_identity_maps_into_core_launch_options() {
        let spec = LaunchSpec {
            game_dir: PathBuf::from("C:/game"),
            local_writable_dir: None,
            version: "1.20.1".to_string(),
            player_name: "OnlinePlayer".to_string(),
            memory_mb: 2048,
            uuid: Some("069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string()),
            access_token: Some("MC-TOKEN".to_string()),
            account_type: "microsoft".to_string(),
            authlib_injector: None,
            client_id: Some("client-1".to_string()),
            xuid: Some("12345".to_string()),
            java: None,
            settings: Default::default(),
            isolation: None,
        };
        let options = options_for(&spec);
        assert_eq!(options.account_type, "microsoft");
        assert_eq!(options.access_token.as_deref(), Some("MC-TOKEN"));
        assert_eq!(options.client_id.as_deref(), Some("client-1"));
        assert_eq!(options.xuid.as_deref(), Some("12345"));
        assert_eq!(options.player_name, "OnlinePlayer");
        assert_eq!(
            options.uuid.as_deref(),
            Some("069a79f4-44e9-4726-a5be-fca90e38aaf5")
        );
        let mut spec = spec;
        spec.account_type = "littleskin".into();
        spec.authlib_injector = Some(PathBuf::from("C:/tools/authlib-injector-1.2.8.jar"));
        let options = options_for(&spec);
        assert_eq!(options.account_type, "littleskin");
        assert_eq!(
            options.yggdrasil_api_root.as_deref(),
            Some(crate::littleskin::API_ROOT)
        );
        assert_eq!(
            options.authlib_injector_path.as_deref(),
            Some("C:/tools/authlib-injector-1.2.8.jar")
        );
    }

    #[test]
    fn an_uninstalled_version_is_rejected_before_any_process() {
        let dir = temp_dir("uninstalled");
        let spec = LaunchSpec {
            game_dir: dir,
            local_writable_dir: None,
            version: "1.8.9".to_string(),
            player_name: "Player".to_string(),
            memory_mb: 4096,
            uuid: None,
            access_token: None,
            account_type: "offline".to_string(),
            authlib_injector: None,
            client_id: None,
            xuid: None,
            java: None,
            settings: Default::default(),
            isolation: None,
        };
        let error = prepare(&AppConfig::default(), &spec).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("is not installed"), "{message}");
        assert!(message.contains("1.8.9.json"), "{message}");
    }
    #[test]
    fn sleeping_child_fixture() {
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(test)]
mod architecture_tests {
    use super::*;
    #[test]
    fn architecture_aliases_and_unknown_are_explicit() {
        assert_eq!(
            java_arch("    os.arch = amd64\n")
                .as_deref()
                .map(normalize_arch),
            Some("x86_64")
        );
        assert_eq!(normalize_arch("i386"), "x86");
        assert_eq!(normalize_arch("arm64"), "aarch64");
        assert_eq!(java_arch("version \"17\""), None);
    }

    #[test]
    fn prepared_launch_debug_never_prints_the_access_token() {
        let prepared = PreparedLaunch {
            version: "1.20.1".to_string(),
            game_dir: PathBuf::from("game"),
            program: PathBuf::from("java.exe"),
            args: vec![
                "--accessToken".to_string(),
                "SUPER-SECRET-TOKEN".to_string(),
            ],
            java: PathBuf::from("java.exe"),
            java_major: 17,
            java_source: "managed".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            classpath_entries: 1,
            candidates: Vec::new(),
        };
        let rendered = format!("{prepared:?}");
        assert!(!rendered.contains("SUPER-SECRET-TOKEN"), "{rendered}");
        assert!(rendered.contains("tokens redacted"), "{rendered}");
    }
}
