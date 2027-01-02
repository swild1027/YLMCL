//! Launching an installed version: Java discovery, command assembly, spawn.
//!
//! The service reports what it can prove: a JDK that answered \`-version\` with
//! the major the plan requires, the exact command it built, the child pid, and
//! (when asked to wait) the exit code that child returned. It never claims the
//! game reached any internal state: process creation and process exit are the
//! only observable facts.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokio::process::Child;

use ylmcl_contract::{
    CommandError, ErrorCode, GcSetting, JavaCandidate, LaunchState, VersionSettingsOverrides,
};
use ylmcl_core::launch::GarbageCollector;
use ylmcl_core::{resolve_legacy_launch_plan, safe_name, LaunchOptions, LaunchPaths};

use crate::AppConfig;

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
pub(crate) fn apply_window_preferences(pid: u32, title: Option<&[u16]>, maximize: bool) -> bool {
    use std::ffi::c_void;
    type Window = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: unsafe extern "system" fn(Window, isize) -> i32,
            state: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(window: Window, pid: *mut u32) -> u32;
        fn ShowWindowAsync(window: Window, action: i32) -> i32;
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
        title: Option<&'a [u16]>,
        maximize: bool,
        found: bool,
    }
    unsafe extern "system" fn visit(window: Window, state: isize) -> i32 {
        // EnumWindows invokes the callback synchronously with our borrowed state.
        let target = unsafe { &mut *(state as *mut Target<'_>) };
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

        let caption = String::from_utf16_lossy(caption);
        // Legacy applets use AWT. Loader diagnostics can use that same class.
        if (class == "SunAwtFrame" && caption != "Minecraft")
            || matches!(caption.as_str(), "SDL_app" | "PopupMessageWindow")
            || caption.starts_with("GLFW")
            || caption.ends_with("Hidden Utility Window")
        {
            return 1;
        }
        target.found = true;
        if target.maximize {
            unsafe { ShowWindowAsync(window, 3) };
        }
        if let Some(title) = target.title {
            if caption
                .encode_utf16()
                .eq(title.iter().copied().take(title.len().saturating_sub(1)))
            {
                return 0;
            }
            const WM_SETTEXT: u32 = 0x000c;
            const SMTO_ABORTIFHUNG: u32 = 0x0002;
            unsafe {
                SendMessageTimeoutW(
                    window,
                    WM_SETTEXT,
                    0,
                    title.as_ptr() as isize,
                    SMTO_ABORTIFHUNG,
                    50,
                    std::ptr::null_mut(),
                )
            };
        }
        0
    }
    let mut target = Target {
        pid,
        title,
        maximize,
        found: false,
    };
    unsafe { EnumWindows(visit, &mut target as *mut Target<'_> as isize) };
    target.found
}

pub(crate) fn spawn_pre_launch_command(
    script: &str,
    game_dir: &Path,
    stdout: &File,
    stderr: &File,
    wait: bool,
) -> Result<tokio::process::Child, CommandError> {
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
        .with_problem(ylmcl_contract::CommandProblem::PreLaunch)
    };
    command
        .current_dir(game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout.try_clone().map_err(failed)?))
        .stderr(Stdio::from(stderr.try_clone().map_err(failed)?));
    tokio::process::Command::from(command)
        .kill_on_drop(wait)
        .spawn()
        .map_err(failed)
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
    pub(crate) tuning: Option<ylmcl_orchestrator::java_tuning::Tuning>,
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
    let mut options = LaunchOptions::default();
    match spec.settings.window.unwrap_or_default() {
        ylmcl_contract::GameWindow::Sized { width, height } => {
            options.width = width;
            options.height = height;
        }
        ylmcl_contract::GameWindow::Fullscreen => options.fullscreen = true,
        _ => {}
    }
    LaunchOptions {
        player_name: spec.player_name.clone(),
        // Zero delegates the exact byte spelling to the hand-written maximum.
        memory_mb: if spec.settings.memory.is_none()
            && spec
                .settings
                .jvm_arguments
                .as_ref()
                .is_some_and(|args| args.iter().any(|a| ylmcl_core::jvm::max_heap(a).is_some()))
        {
            0
        } else {
            spec.memory_mb
        },
        uuid: spec.uuid.clone(),
        access_token: spec.access_token.clone(),
        account_type: spec.account_type.clone(),
        authlib_injector_path: spec.authlib_injector.as_ref().map(|path| {
            ylmcl_core::jvm::argument_path(path)
                .to_string_lossy()
                .into_owned()
        }),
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
            Some(GcSetting::GenerationalZgc) => GarbageCollector::GenerationalZgc,
            Some(GcSetting::StandardG1) => GarbageCollector::StandardG1,
            Some(GcSetting::Unspecified) => GarbageCollector::Unspecified,
            Some(GcSetting::FollowGlobal) | None => GarbageCollector::Default,
        },
        ..options
    }
}

// Keep the first missing dependency in classpath order. The probes are
// read-only and scoped to this launch; no cached file-existence decisions.
fn missing_library(paths: &[PathBuf]) -> Option<&PathBuf> {
    let first = |files: &[PathBuf]| files.iter().position(|p| !p.is_file());
    if paths.len() < 64 {
        return first(paths).map(|i| &paths[i]);
    }
    let lanes = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let chunk = paths.len().div_ceil(lanes);
    std::thread::scope(|s| {
        let tasks = paths
            .chunks(chunk)
            .skip(1)
            .map(|part| {
                (
                    part,
                    std::thread::Builder::new().spawn_scoped(s, move || first(part)),
                )
            })
            .collect::<Vec<_>>();
        let front = &paths[..chunk];
        let mut missing = first(front).map(|i| &front[i]);
        for (part, job) in tasks {
            let result = job
                .ok()
                .and_then(|h| h.join().ok())
                .unwrap_or_else(|| first(part));
            if missing.is_none() {
                missing = result.map(|i| &part[i]);
            }
        }
        missing
    })
}

pub(crate) fn plan(
    config: &AppConfig,
    spec: &LaunchSpec,
) -> Result<ylmcl_core::LaunchPlan, CommandError> {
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
            .with_problem(ylmcl_contract::CommandProblem::InvalidLaunchPlan)
        })?;
    plan.resolve_bootstrap_ignore_list();
    if !plan.client_jar.is_file() {
        return Err(CommandError::new(
            ErrorCode::InstallFailed,
            format!("client jar is missing: {}", plan.client_jar.display()),
        )
        .with_problem(ylmcl_contract::CommandProblem::MissingGameFiles));
    }

    if config.launch_test_hook.is_none() && spec.settings.pre_launch_file_check != Some(false) {
        if let Some(missing) = missing_library(&plan.classpath) {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                format!(
                    "required library is missing: {}; run install/verify before launching",
                    missing.display()
                ),
            )
            .with_problem(ylmcl_contract::CommandProblem::MissingGameFiles));
        }
    }
    Ok(plan)
}

#[cfg(test)]
pub(crate) fn prepare(
    config: &AppConfig,
    spec: &LaunchSpec,
) -> Result<PreparedLaunch, CommandError> {
    prepare_from_plan(config, spec, plan(config, spec)?, None)
}

pub(crate) fn prepare_from_plan(
    config: &AppConfig,
    spec: &LaunchSpec,
    plan: ylmcl_core::LaunchPlan,
    selected: Option<crate::java::Selection>,
) -> Result<PreparedLaunch, CommandError> {
    let (program, mut args, java, java_major, java_source, candidates) =
        resolve_program(config, spec.java.as_deref(), &plan, selected)?;
    let tuning = if config.launch_test_hook.is_none() {
        use ylmcl_orchestrator::java_tuning;
        let tuning = if spec.settings.gc == Some(GcSetting::StandardG1) {
            Some(
                java_tuning::confirm_g1(&java, java_major)
                    .map_err(CommandError::invalid_argument)?,
            )
        } else if spec.settings.gc == Some(GcSetting::GenerationalZgc) {
            Some(
                java_tuning::confirm_zgc(&java, java_major, &mut args)
                    .map_err(CommandError::invalid_argument)?,
            )
        } else {
            None
        };
        args.push(plan.main_class.clone());
        args.extend(plan.game_args.iter().cloned());
        tuning
    } else {
        None
    };
    #[cfg(windows)]
    if config.launch_test_hook.is_none() && !plan.native_archives.is_empty() {
        // A managed instance can also have its disposable cache removed.
        // Use the same installed archives and checks as an external version.
        let game_dir = std::path::absolute(&spec.game_dir)
            .map_err(|_| CommandError::invalid_argument("无法确定游戏资料位置。"))?;
        let check = |path: &Path| {
            let relative = path
                .strip_prefix(&game_dir)
                .map_err(|_| CommandError::invalid_argument("本地库路径不在所选游戏中。"))?;
            crate::player::checked_under(&game_dir, relative)
        };
        let destination = check(&plan.natives_dir)?;
        let problem = |error: String| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法从已有文件准备游戏本地库，请先修复游戏。{error}"),
            )
            .with_problem(ylmcl_contract::CommandProblem::MissingGameFiles)
        };
        if ylmcl_storage::directory_identity(&destination)
            .map_err(|e| problem(e.to_string()))?
            .is_none()
        {
            for archive in &plan.native_archives {
                check(&archive.path)?;
            }
            ylmcl_orchestrator::materialize_launch_natives(&destination, &plan.native_archives)
                .map_err(|e| problem(e.to_string()))?;
        }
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
        tuning,
        main_class: plan.main_class.clone(),
        classpath_entries: plan.classpath.len(),
        candidates,
    })
}

pub(crate) async fn wait_for_exit(
    child: &mut Child,
    timeout_ms: Option<u64>,
) -> Result<(LaunchState, Option<i32>, bool), CommandError> {
    // Tokio registers the Windows process handle with the system wait
    // pool. This wait can be dropped and resumed during a handoff.
    let status = if let Some(ms) = timeout_ms {
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(ms))
            .ok_or_else(|| CommandError::invalid_argument("timeout is too large"))?;
        match tokio::time::timeout_at(deadline.into(), child.wait()).await {
            Ok(result) => result,
            Err(_) => {
                if let Ok(Some(status)) = child.try_wait() {
                    return Ok((LaunchState::Exited, status.code(), false));
                }
                let kill_error = child.start_kill().err();
                return child.wait().await
                    .map(|_| (LaunchState::Exited, None, true))
                    .map_err(|wait_error| {
                        CommandError::new(
                            ErrorCode::InstallFailed,
                            format!("cannot terminate the game process after the timeout: kill={kill_error:?}, wait={wait_error}"),
                        )
                    });
            }
        }
    } else {
        child.wait().await
    };
    status
        .map(|s| (LaunchState::Exited, s.code(), false))
        .map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("cannot wait for the game process: {error}"),
            )
        })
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
    selected: Option<crate::java::Selection>,
) -> Result<ResolvedProgram, CommandError> {
    let args = plan.jvm_args.clone();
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
    let (java, java_major, java_source, candidates) = match selected {
        Some(selection) => selection,
        None => crate::java::select_for(
            config,
            explicit_java,
            plan.java_major,
            &plan.compatible_java_majors,
            false,
        )?,
    };
    Ok((
        java.clone(),
        args,
        java,
        java_major,
        java_source,
        candidates,
    ))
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
    fn an_explicit_missing_java_is_reported_with_its_origin() {
        let dir = temp_dir("missing-java");
        let missing = dir.join("bin/java.exe");
        let error = crate::java::select(&AppConfig::default(), Some(&missing), 8).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(error.message.contains("explicit --java"));
        assert!(error.message.contains("no such executable"));
    }

    #[tokio::test]
    async fn waiting_reports_the_child_exit_code() {
        let (program, args) = shell(7);
        let mut child = tokio::process::Command::new(program)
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
        let mut child = tokio::process::Command::new(program)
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
    #[tokio::test]
    async fn quiet_game_wait_is_event_driven() {
        use std::future::{poll_fn, Future};
        let mut child = tokio::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "launch::tests::sleeping_child_fixture"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut waiting = std::pin::pin!(wait_for_exit(&mut child, None));
        let mut polls = 0;
        let (_, code, expired) = poll_fn(|cx| {
            polls += 1;
            waiting.as_mut().poll(cx)
        })
        .await
        .unwrap();
        assert_eq!((code, expired), (Some(0), false));
        eprintln!("quiet game wait polls={polls}");
        #[cfg(windows)]
        assert!(polls < 10, "unexpected periodic wakeups: {polls}");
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
            tuning: None,
            main_class: "net.minecraft.client.main.Main".to_string(),
            classpath_entries: 1,
            candidates: Vec::new(),
        };
        let rendered = format!("{prepared:?}");
        assert!(!rendered.contains("SUPER-SECRET-TOKEN"), "{rendered}");
        assert!(rendered.contains("tokens redacted"), "{rendered}");
    }

    #[test]
    fn parallel_checks_preserve_order_and_notice_files_restored_between_launches() {
        let tmp = tempfile::tempdir().unwrap();
        let paths: Vec<_> = (0..128)
            .map(|i| tmp.path().join(format!("dependency-{i}.jar")))
            .collect();
        for path in &paths {
            std::fs::write(path, b"fixture").unwrap();
        }
        assert_eq!(missing_library(&paths), None);
        for i in [98, 52, 21] {
            std::fs::remove_file(&paths[i]).unwrap();
        }
        for i in [21, 52, 98] {
            assert_eq!(missing_library(&paths), Some(&paths[i]));
            std::fs::write(&paths[i], b"repaired").unwrap();
        }
        assert_eq!(missing_library(&paths), None);
    }
}
