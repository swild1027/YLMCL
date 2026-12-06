#![cfg(windows)]
// Real .cmd -> native binary -> engine -> JVM proof. No game window, public
// download, private profile, account credentials, or foreground interaction.

use serde_json::json;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    AddVersionRootRequest, ExportVersionLaunchScriptRequest, JavaSelection, SelectInstanceRequest,
    SetVersionSettingsRequest, UpdateInstanceConfigRequest, VersionLogin,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hidden(exe: impl AsRef<Path>) -> Command {
    let mut command = Command::new(exe.as_ref());
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

fn check(output: Output) {
    assert!(
        output.status.success(),
        "{}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn register(app: &AppService, path: &Path, jar: &[u8], java: &Path, name: &str) -> String {
    let folder = path.join("versions/probe");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("probe.jar"), jar).unwrap();
    fs::write(
        folder.join("probe.json"),
        json!({
            "id": "probe",
            "clientVersion": "1.20.1",
            "mainClass": "LaunchScriptWitness",
            "javaVersion": {"majorVersion": 25},
            "minecraftArguments": "--username ${auth_player_name}",
            "downloads": {"client": {
                "url": "http://127.0.0.1:1/unused.jar", "size": jar.len(),
                "sha1": ylmcl_storage::sha1_hex(jar),
            }},
            "libraries": [],
        })
        .to_string(),
    )
    .unwrap();
    let pool = app
        .add_version_root(AddVersionRootRequest {
            path: path.to_path_buf(),
        })
        .unwrap();
    let id = pool.versions[0].instance_id.clone().unwrap();
    app.update_instance_config(UpdateInstanceConfigRequest {
        instance_id: id.clone(),
        player_name: name.into(),
    })
    .unwrap();
    let mut settings = app.instance_presentation(&id).unwrap().0.settings;
    settings.java = JavaSelection::Path {
        path: java.to_path_buf(),
    };
    settings.login = Some(VersionLogin::Offline);
    app.set_version_settings(SetVersionSettingsRequest {
        instance_id: id.clone(),
        settings,
    })
    .unwrap();
    id
}

#[test]
#[ignore = "requires YLMCL_SCRIPT_JDK pointing to a local JDK 25; optional YLMCL_SCRIPT_QA_ROOT and YLMCL_SCRIPT_EXE"]
fn launch_script_runs_the_native_binary_and_returns_the_selected_jvms_exit_code() {
    let jdk = PathBuf::from(std::env::var_os("YLMCL_SCRIPT_JDK").expect("set YLMCL_SCRIPT_JDK"));
    let exe = std::env::var_os("YLMCL_SCRIPT_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_ylmcl-gpui")));
    let temp = std::env::var_os("YLMCL_SCRIPT_QA_ROOT")
        .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        .unwrap();
    let dir = temp.path();
    let launcher = std::path::absolute(dir.join("启动 器 % ! & ^.exe")).unwrap();
    if fs::hard_link(&exe, &launcher).is_err() {
        fs::copy(&exe, &launcher).unwrap();
    }
    let source = dir.join("LaunchScriptWitness.java");
    fs::write(
        &source,
        r#"
public class LaunchScriptWitness {
    public static void main(String[] args) throws Exception {
        int name = java.util.Arrays.asList(args).indexOf("--username");
        String player = name >= 0 && name + 1 < args.length ? args[name + 1] : "missing";
        java.nio.file.Files.writeString(
            java.nio.file.Path.of("script-witness.txt"),
            player + "\n" + System.getProperty("java.home")
        );
        System.exit(37);
    }
}
"#,
    )
    .unwrap();
    check(
        hidden(jdk.join("bin/javac.exe"))
            .args(["--release", "17", "-d"])
            .arg(dir)
            .arg(&source)
            .output()
            .unwrap(),
    );
    let jar = dir.join("witness.jar");
    check(
        hidden(jdk.join("bin/jar.exe"))
            .arg("cf")
            .arg(&jar)
            .arg("-C")
            .arg(dir)
            .arg("LaunchScriptWitness.class")
            .output()
            .unwrap(),
    );
    let jar = fs::read(jar).unwrap();
    let data = dir.join("启动资料 中文 100% ! & ^");
    fs::create_dir(&data).unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(data.clone()),
        ..Default::default()
    })
    .unwrap();
    let original = dir.join("selected");
    let target = dir.join("requested");
    let java = jdk.join("bin/java.exe");
    let original_id = register(&app, &original, &jar, &java, "Selected");
    let target_id = register(&app, &target, &jar, &java, "Requested");
    app.select_instance(SelectInstanceRequest {
        instance_id: original_id.clone(),
    })
    .unwrap();

    let batch = dir.join("launch.cmd");
    app.export_version_launch_script(ExportVersionLaunchScriptRequest {
        instance_id: target_id.clone(),
        target_path: batch.clone(),
        overwrite: false,
    })
    .unwrap();
    let script = fs::read_to_string(&batch).unwrap();
    // The test runner is not the application. Replace only the executable
    // slot of the shared exporter's real output, leaving its binding and
    // command-processor logic intact.
    let recorded = std::path::absolute(std::env::current_exe().unwrap()).unwrap();
    let slot = format!(
        "set \"_YLMCL_EXE={}\"",
        recorded.display().to_string().replace('%', "%%")
    );
    assert_eq!(script.matches(&slot).count(), 1);
    fs::write(
        &batch,
        script.replacen(
            &slot,
            &format!(
                "set \"_YLMCL_EXE={}\"",
                launcher.display().to_string().replace('%', "%%")
            ),
            1,
        ),
    )
    .unwrap();
    fs::write(
        dir.join("caller.cmd"),
        concat!(
            "@echo off\r\nchcp 437 >nul || exit /b 95\r\n",
            "call launch.cmd\r\nif errorlevel 38 exit /b 96\r\nif not errorlevel 37 exit /b 97\r\n",
            "chcp >codepage.txt\r\nexit /b 37\r\n"
        ),
    )
    .unwrap();

    let cmd = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("cmd.exe");
    let result = hidden(cmd)
        .args(["/d", "/v:on", "/c", "caller.cmd"])
        .current_dir(dir)
        .env("ERRORLEVEL", "92")
        .output()
        .unwrap();
    if result.status.code() != Some(37) {
        let retained = temp.keep();
        panic!(
            "bad exit {}; isolated evidence: {}\nstdout: {}\nstderr: {}",
            result.status,
            retained.display(),
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    assert!(String::from_utf8_lossy(&fs::read(dir.join("codepage.txt")).unwrap()).contains("437"));
    let witness = fs::read_to_string(target.join("script-witness.txt")).unwrap();
    let mut fields = witness.lines();
    assert_eq!(fields.next(), Some("Requested"));
    assert_eq!(
        fs::canonicalize(fields.next().unwrap()).unwrap(),
        fs::canonicalize(&jdk).unwrap()
    );
    assert!(!original.join("script-witness.txt").exists());
    assert!(app.launch_attempts(&original_id).unwrap().is_empty());
    let launches = app.launch_attempts(&target_id).unwrap();
    assert_eq!(launches.len(), 1);
    assert!(launches[0].finished && launches[0].session_id.is_some());

    assert_eq!(
        app.launcher_state()
            .unwrap()
            .selected_instance_id
            .as_deref(),
        Some(original_id.as_str())
    );

    fs::remove_file(target.join("script-witness.txt")).unwrap();
    let invalid = hidden(&launcher)
        .arg("--launch-instance=no-such-instance")
        .arg(format!("--data-dir={}", data.display()))
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(!target.join("script-witness.txt").exists());
    assert!(!original.join("script-witness.txt").exists());
    let absent = dir.join("profile-moved");
    let result = hidden(&launcher)
        .arg(format!("--launch-instance={target_id}"))
        .arg(format!("--data-dir={}", absent.display()))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert!(!absent.exists());
    eprintln!("Unicode batch restored CP 437, selected only {target_id}, propagated JVM exit 37");
}
