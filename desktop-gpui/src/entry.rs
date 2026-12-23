//! Double-click uses the per-user profile or an opt-in isolated preview.
//! Generated game scripts never fall back to GUI startup or preview data.
use std::{
    ffi::OsString,
    io::{self, Read},
    path::{Path, PathBuf},
};

const PREVIEW_MARKER: &str = "ylmcl-preview-profile.txt";
const PREVIEW_TOKEN: &[u8] = b"YLMCL_PREVIEW_PROFILE_V1";
const PREVIEW_DIRECTORY: &str = "preview-data";

#[cfg(all(windows, ylmcl_closed_beta))]
pub(crate) fn check_beta_folder(exe: &Path) -> Result<(), String> {
    use windows::{Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK}, core::w};
    if ylmcl_session::supervisor_path(exe).is_file() && matches!(preview_path(exe), Ok(None)) {
        return Ok(());
    }
    // A Windows GUI process has no console on a normal double click.
    unsafe {
        let _ = MessageBoxW(None,
            w!("请将本次内测压缩包完整解压到一个新文件夹，再打开 YLMCL.exe。\n\n请保留 runtime 文件夹，不要覆盖旧的试用包。你的游戏资料未更改。"),
            w!("YLMCL · 请先完整解压"), MB_ICONWARNING | MB_OK);
    }
    Err("内测程序目录不完整，或含有旧的试用标记。".into())
}

/// Materials are shared by the workbench's profile, never by an instance's
/// game directory. Persisted and per-task overrides remain AppService policy.
pub(crate) fn profile_app_config(data: &Path) -> ylmcl_app::AppConfig {
    ylmcl_app::AppConfig {
        data_dir: Some(data.to_owned()),
        cache: Some(data.join("cache")),
        pack_inbox: Some(dirs::download_dir().unwrap_or_default()),
        ..Default::default()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    Player,
    Operator,
    Instance(String),
    Restore(String),
}

pub struct Startup {
    pub data: PathBuf,
    pub mode: Mode,
    pub preview: bool,
}

pub fn startup(args: impl IntoIterator<Item = OsString>, executable: &Path) -> Result<Startup, String> {
    let mut args = args.into_iter().peekable();
    if args.peek().is_none() {
        return double_click(executable, std::env::var_os("LOCALAPPDATA"));
    }

    let (data, mode) = parse(args)?;
    // The session supervisor restores with an explicit profile. Retain the
    // preview restrictions if this is the very same isolated directory.
    let preview = if matches!(mode, Mode::Instance(_))
        || data.file_name().is_none_or(|name| name != PREVIEW_DIRECTORY)
    {
        false
    } else {
        let origin = data.parent().map(|p|p.join("ylmcl-gpui.exe"));
        let updated = executable.starts_with(data.join("native-desktop/releases"));
        preview_path(if updated {origin.as_deref().unwrap_or(executable)}else{executable})
            .ok()
            .flatten()
            .is_some_and(|preview| {
                data == preview
                    || std::fs::canonicalize(&data)
                        .ok()
                        .zip(std::fs::canonicalize(&preview).ok())
                        .is_some_and(|(data, preview)| data == preview)
            })
    };
    Ok(Startup { data, mode, preview })
}

fn double_click(executable: &Path, local: Option<OsString>) -> Result<Startup, String> {
    if let Some(data) = preview_path(executable)
        .map_err(|error| format!("无法使用试用资料：{error}"))?
    {
        return Ok(Startup { data, mode: Mode::Player, preview: true });
    }
    let base = local.map(PathBuf::from).filter(|p| p.is_absolute())
        .ok_or("缺少当前用户的本地应用资料目录，请显式指定 --data-dir。")?;
    Ok(Startup { data: base.join("YLMCL"), mode: Mode::Player, preview: false })
}

fn preview_path(executable: &Path) -> io::Result<Option<PathBuf>> {
    let Some(directory) = executable.parent().filter(|dir| dir.is_absolute()) else {
        return Ok(None);
    };
    let marker = match std::fs::File::open(directory.join(PREVIEW_MARKER)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut token = Vec::new();
    marker.take(PREVIEW_TOKEN.len() as u64 + 1).read_to_end(&mut token)?;
    if token != PREVIEW_TOKEN {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "试用包标记无效，请重新解压完整候选包"));
    }

    let profile = directory.join(PREVIEW_DIRECTORY);
    match std::fs::symlink_metadata(&profile) {
        Ok(metadata) => {
            let resolved = std::fs::canonicalize(&profile)?;
            let expected = std::fs::canonicalize(directory)?.join(PREVIEW_DIRECTORY);
            if !metadata.is_dir() || resolved != expected {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "试用资料必须是程序旁的 preview-data 普通文件夹"));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(Some(profile))
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(PathBuf, Mode), String> {
    let mut iter = args.into_iter();
    let mut data = None;
    let mut mode = Mode::Player;
    while let Some(arg) = iter.next() {
        if arg == "--server-console" {
            if mode != Mode::Player {
                return Err("不能同时指定多个启动方式。".into());
            }
            mode = Mode::Operator;
            continue;
        }
        if let Some(instance) = arg
            .to_str()
            .and_then(|a| a.strip_prefix("--launch-instance="))
        {
            if mode != Mode::Player || instance.trim().is_empty() {
                return Err("必须指定一个非空、唯一的启动实例 ID。".into());
            }
            mode = Mode::Instance(instance.to_owned());
            continue;
        }
        if arg == "--restore-session" {
            let id=iter.next().and_then(|value|value.into_string().ok()).ok_or("缺少恢复会话编号")?;
            if mode != Mode::Player || !id.starts_with("s-") || id.len()>96 ||
                !id.bytes().all(|ch|ch.is_ascii_alphanumeric() || matches!(ch,b'-'|b'_')) {
                return Err("无效的恢复会话编号".into());
            }
            mode=Mode::Restore(id);
            continue;
        }
        let path = if arg == "--data-dir" {
            PathBuf::from(iter.next().ok_or("缺少资料目录")?)
        } else if let Some(path) = arg.to_str().and_then(|a| a.strip_prefix("--data-dir=")) {
            PathBuf::from(path)
        } else {
            return Err(
                "用法：ylmcl-gpui [--server-console | --launch-instance=<实例 ID>] --data-dir <资料目录的绝对路径>".into(),
            );
        };
        if !path.is_absolute() || data.is_some() {
            return Err("需要一个不重复的绝对资料目录".into());
        }
        data = Some(path);
    }
    Ok((data.ok_or("原生启动器必须显式指定绝对资料目录")?, mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_default_cache_reuses_a_verified_resource_across_sources_and_isolation() {
        use serde_json::json;
        use std::sync::{Arc, Mutex};
        use tokio::{
            io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
            net::TcpListener,
        };
        use ylmcl_contract::{
            CreateInstanceRequest, DownloadRecipe, DownloadTaskState, InstanceComponent,
            IsolationPolicy, ResourceInstallRequest, ResourceInstallResponse,
            SetInstanceIsolationRequest,
        };
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let bytes = b"one resource from two routes";
            let hash = ylmcl_storage::sha1_hex(bytes);
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let consumed = Arc::new(Mutex::new(Vec::new()));
            let requests = Arc::clone(&consumed);
            let endpoint = base.clone();
            let identity = hash.clone();
            let server = tokio::spawn(async move {
                while let Ok((socket, _)) = listener.accept().await {
                    let mut socket = BufReader::new(socket);
                    let mut line = String::new();
                    socket.read_line(&mut line).await.unwrap();
                    let target = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                    loop {
                        line.clear();
                        if socket.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" { break; }
                    }
                    requests.lock().unwrap().push(target.clone());
                    let (status, content_type, body) = match target.as_str() {
                        "/v2/project/proj-fixture" => ("200 OK", "application/json", br#"{"project_type":"mod","categories":[]}"#.to_vec()),
                        "/v2/version/file-a" | "/v2/version/file-b" => {
                            let id = target.rsplit('/').next().unwrap();
                            let response = json!({"id":id,"project_id":"proj-fixture",
                                "game_versions":["1.20.1"],"loaders":["fabric"],
                                "files":[{"primary":true,"filename":"example.jar",
                                "url":format!("{endpoint}/material/{id}"),"size":bytes.len(),
                                "hashes":{"sha1":identity}}]});
                            ("200 OK", "application/json", response.to_string().into_bytes())
                        }
                        "/material/file-a" | "/material/file-b" => ("200 OK", "application/java-archive", bytes.to_vec()),
                        _ => ("404 Not Found", "text/plain", Vec::new()),
                    };
                    let header = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = socket.get_mut().write_all(header.as_bytes()).await;
                    let _ = socket.get_mut().write_all(&body).await;
                }
            });
            let app = ylmcl_app::AppService::new(ylmcl_app::AppConfig {
                modrinth_api_url: format!("{base}/v2"),
                ..profile_app_config(dir.path())
            }).unwrap();
            let install = |name: &str, policy, file: &str| {
                let app = &app;
                let mut request = CreateInstanceRequest::new(name, "1.20.1");
                request.components.push(InstanceComponent { id:"fabric".into(), version:"0.18.4".into(), source:None });
                let row = app.create_instance(request).unwrap();
                app.set_instance_isolation(SetInstanceIsolationRequest { instance_id: row.id.clone(), policy:Some(policy) }).unwrap();
                // Resource task needs an installed target, not a real JVM.
                let version = row.game_dir.join("versions/1.20.1");
                std::fs::create_dir_all(&version).unwrap();
                std::fs::write(version.join("1.20.1.json"), br#"{"id":"1.20.1","jar":"1.20.1","type":"release"}"#).unwrap();
                std::fs::write(version.join("1.20.1.jar"), b"fixture only").unwrap();
                let request = ResourceInstallRequest {
                    file_label:None, source:Default::default(), instance_id:row.id,
                    project_id:"proj-fixture".into(), game_version:"1.20.1".into(),
                    loader:Some("fabric".into()), file_id:file.into(), expected_sha1:Some(hash.clone()), target:None,
                };
                async move {
                    let task = app.start_download(DownloadRecipe::Resource(request)).unwrap();
                    let outcome = tokio::time::timeout(std::time::Duration::from_secs(8), app.wait_download(&task.task_id)).await.unwrap().unwrap();
                    assert_eq!(outcome.state, DownloadTaskState::Succeeded, "{outcome:?}");
                    let response: ResourceInstallResponse = serde_json::from_value(outcome.result.expect("resource result")).unwrap();
                    row.game_dir.join(response.receipt.relative_path)
                }
            };
            let first = install("Separate root A", IsolationPolicy::Off, "file-a").await;
            std::fs::write(&first, b"user edit").unwrap();
            let second = install("Separate root B", IsolationPolicy::All, "file-b").await;
            let observed = consumed.lock().unwrap();
            assert!(observed.iter().any(|target| target == "/v2/version/file-b"));
            assert_eq!(observed.iter().filter(|target| target.starts_with("/material/")).count(), 1);
            assert_ne!(first, second);
            assert!(!first.ends_with(Path::new("versions/1.20.1/mods/example.jar")));
            assert!(second.ends_with(Path::new("versions/1.20.1/game/mods/example.jar")), "{second:?}");
            assert_eq!(std::fs::read(first).unwrap(), b"user edit");
            assert_eq!(std::fs::read(second).unwrap(), bytes);
            assert_eq!(std::fs::read(dir.path().join("cache").join(format!("{hash}.blob"))).unwrap(), bytes);
            server.abort();
        });
    }

    #[test]
    fn double_click_uses_a_stable_user_profile_unless_marked_preview() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("ylmcl-gpui.exe");
        let local = root.path().join("用户资料");
        let fresh = double_click(&executable, Some(local.clone().into())).unwrap();
        assert_eq!(fresh.data, local.join("YLMCL"));
        assert!(!fresh.preview && !fresh.data.exists());
        assert_eq!(fresh.mode, Mode::Player);
        assert_eq!(double_click(&root.path().join("v2/ylmcl-gpui.exe"), Some(local.into())).unwrap().data, fresh.data);
        assert!(double_click(&executable, None).is_err());
        assert!(double_click(&executable, Some("relative".into())).is_err());
        std::fs::write(root.path().join(PREVIEW_MARKER), PREVIEW_TOKEN).unwrap();
        let opened = startup([], &executable).unwrap();
        assert_eq!(opened.mode, Mode::Player);
        assert_eq!(opened.data, root.path().join(PREVIEW_DIRECTORY));
        assert!(opened.preview);
        assert!(!opened.data.exists(), "argument resolution does not create data");
        let restored = startup([
            OsString::from("--data-dir"),
            opened.data.into_os_string(),
            OsString::from("--restore-session"),
            OsString::from("s-probe"),
        ], &executable).unwrap();
        assert!(restored.preview);
        assert_eq!(restored.mode, Mode::Restore("s-probe".into()));
        assert!(startup([OsString::from("--launch-instance=game")], &executable).is_err());
        assert!(startup([OsString::from("--server-console")], &executable).is_err());
    }

    #[test]
    fn malformed_preview_package_does_not_override_an_explicit_profile() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("ylmcl-gpui.exe");
        std::fs::write(root.path().join(PREVIEW_MARKER), b"wrong").unwrap();
        assert!(startup([], &executable).is_err());
        let explicit = root.path().join("separate-data");
        let opened = startup([
            OsString::from("--data-dir"),
            explicit.clone().into_os_string(),
        ], &executable).unwrap();
        assert_eq!(opened.data, explicit);
        assert!(!opened.preview);
    }

    #[test]
    fn desktop_shortcuts_require_explicit_profile() {
        let d = std::env::temp_dir();
        assert_eq!(
            parse([
                OsString::from("--server-console"),
                OsString::from(format!("--data-dir={}", d.display()))
            ])
            .unwrap(),
            (d.clone(), Mode::Operator)
        );
        assert_eq!(
            parse([OsString::from("--data-dir"), d.clone().into_os_string()]).unwrap(),
            (d.clone(), Mode::Player)
        );
        assert_eq!(
            parse([
                OsString::from("--launch-instance=local-1"),
                OsString::from("--data-dir"),
                d.into_os_string()
            ])
            .unwrap(),
            (std::env::temp_dir(), Mode::Instance("local-1".into()))
        );
    }

    #[test]
    fn script_mode_rejects_ambiguous_or_incomplete_arguments() {
        let d = format!("--data-dir={}", std::env::temp_dir().display());
        for args in [
            vec!["--server-console"],
            vec!["--launch-instance=local-1"],
            vec!["--data-dir", "relative"],
            vec!["--unexpected", &d],
            vec!["--launch-instance", "local-1", &d],
            vec!["--launch-instance=", &d],
            vec!["--launch-instance=local-1", "--launch-instance=local-2", &d],
            vec!["--server-console", "--launch-instance=local-1", &d],
            vec!["--launch-instance=local-1", "--server-console", &d],
            vec![&d, "--launch-instance=local-1", &d],
        ] {
            assert!(parse(args.iter().map(OsString::from)).is_err(), "{args:?}");
        }
    }
}
