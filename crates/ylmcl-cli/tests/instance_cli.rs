//! The CLI is a second entry point: it must see the same persisted instance,
//! selection and session conflicts as the app service, including after the
//! launcher process that wrote them is gone.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn test_root(tag: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join("cli-instance")
        .join(format!("{tag}-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .args(args)
        .output()
        .expect("run ylmcl-cli")
}

fn json_stdout(output: &std::process::Output) -> Value {
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .unwrap_or_else(|| panic!("no json line in stdout: {text}"));
    serde_json::from_str(line).expect("the last json line parses")
}

fn create_instance(data_dir: &Path) -> Value {
    let output = run(&[
        "instance",
        "create",
        "--data-dir",
        data_dir.to_str().unwrap(),
        "--name",
        "CLI Instance",
        "--version",
        "1.8.9",
        "--json",
    ]);
    assert!(output.status.success(), "create failed: {output:?}");
    json_stdout(&output)
}

fn write_session(instance_dir: &Path, owner_pid: u32, game_pid: u32, state: &str) -> PathBuf {
    let sessions = instance_dir.join("runtime").join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let record = serde_json::json!({
        "schema_version": 1,
        "session_id": "s-test",
        "pid": game_pid,
        "owner_pid": owner_pid,
        "state": state,
        "started_unix_ms": 1,
        "log_path": "logs/s-test.log"
    });
    let path = sessions.join("s-test.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    path
}

fn finished_pid() -> u32 {
    let mut command = if cfg!(windows) {
        let mut command =
            Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string()));
        command.args(["/c", "exit", "0"]);
        command
    } else {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 0"]);
        command
    };
    let mut child = command.spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[test]
fn the_cli_lists_the_same_instance_and_selection_after_a_restart() {
    let data = test_root("restart-list");
    let created = create_instance(&data);
    let id = created["id"].as_str().expect("id").to_string();
    let game_dir = created["game_dir"].as_str().expect("game_dir");
    assert_eq!(
        Path::new(game_dir)
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str()),
        Some(id.as_str()),
        "{game_dir} must be derived from {id}"
    );
    assert_ne!(id, "1.8.9");

    let first = run(&[
        "instance",
        "list",
        "--data-dir",
        data.to_str().unwrap(),
        "--json",
    ]);
    assert!(first.status.success(), "list failed: {first:?}");
    let first = json_stdout(&first);
    let second = run(&[
        "instance",
        "list",
        "--data-dir",
        data.to_str().unwrap(),
        "--json",
    ]);
    assert!(second.status.success(), "second list failed: {second:?}");
    let second = json_stdout(&second);
    assert_eq!(first, second, "a new process must see the same data");
    assert_eq!(first["selected_instance_id"], id);
    assert_eq!(first["instances"][0]["id"], id);
    assert_eq!(first["instances"][0]["name"], "CLI Instance");
    assert_eq!(first["instances"][0]["selected"], true);

    let before = first["instances"][0]["game_dir"].clone();
    let renamed = run(&[
        "instance",
        "rename",
        "--data-dir",
        data.to_str().unwrap(),
        "--id",
        &id,
        "--name",
        "Renamed In Place",
        "--json",
    ]);
    assert!(renamed.status.success(), "rename failed: {renamed:?}");
    let renamed = json_stdout(&renamed);
    assert_eq!(renamed["name"], "Renamed In Place");
    assert_eq!(
        renamed["game_dir"], before,
        "rename must not move the instance"
    );
    let listed = run(&[
        "instance",
        "list",
        "--data-dir",
        data.to_str().unwrap(),
        "--json",
    ]);
    let listed = json_stdout(&listed);
    assert_eq!(listed["instances"][0]["name"], "Renamed In Place");
    assert_eq!(listed["instances"][0]["id"], id);
}

#[test]
fn the_cli_rejects_an_instance_install_while_a_session_is_unresolved() {
    let data = test_root("cli-conflict");
    let created = create_instance(&data);
    let id = created["id"].as_str().expect("id").to_string();
    let game_dir = PathBuf::from(created["game_dir"].as_str().expect("game_dir"));
    let instance_dir = game_dir.parent().expect("instance directory");
    write_session(
        instance_dir,
        std::process::id(),
        std::process::id(),
        "started",
    );

    let output = run(&[
        "instance",
        "install",
        "--data-dir",
        data.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert!(
        !output.status.success(),
        "the CLI must reject the install: {output:?}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stdout.contains("\"event\":\"failed\"") || stderr.contains("error:"),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stdout.contains("session") || stderr.contains("session"),
        "the conflict must name the session: stdout={stdout} stderr={stderr}"
    );
}

#[cfg(windows)]
#[test]
fn the_cli_file_lock_rejects_another_process() {
    use std::os::windows::fs::OpenOptionsExt;

    let data = test_root("cli-file-lock");
    let created = create_instance(&data);
    let id = created["id"].as_str().expect("id").to_string();
    let game_dir = PathBuf::from(created["game_dir"].as_str().expect("game_dir"));
    let lock_path = game_dir.join(".ylmcl-runtime.lock");
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(&lock_path)
        .expect("hold the scope lock");

    let output = run(&[
        "instance",
        "install",
        "--data-dir",
        data.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert!(!output.status.success(), "{output:?}");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("locked by another launcher process"),
        "the other process must see the lock: {text}"
    );
}

#[test]
fn the_cli_refuses_an_unsupported_component_instead_of_installing_vanilla() {
    let data = test_root("cli-component");
    let created = create_instance(&data);
    let id = created["id"].as_str().expect("id").to_string();
    let game_dir = PathBuf::from(created["game_dir"].as_str().expect("game_dir"));
    let instance_dir = game_dir.parent().expect("instance directory");
    let file = instance_dir.join("instance.json");
    let mut document: Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).expect("document");
    document["components"]
        .as_array_mut()
        .expect("components")
        .push(serde_json::json!({
            "id": "loader",
            "version": "0.15.0",
            "source": "fabric"
        }));
    std::fs::write(&file, serde_json::to_vec_pretty(&document).unwrap()).unwrap();

    let output = run(&[
        "instance",
        "install",
        "--data-dir",
        data.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert!(!output.status.success(), "{output:?}");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("loader") && text.contains("0.15.0"),
        "the unsupported component must be named: {text}"
    );
    assert!(
        text.contains("refusing") || text.contains("cannot install"),
        "the error must not look like a vanilla attempt: {text}"
    );
}

#[test]
fn the_cli_reports_a_lost_session_left_by_a_previous_launcher() {
    let data = test_root("cli-lost");
    let created = create_instance(&data);
    let id = created["id"].as_str().expect("id").to_string();
    let game_dir = PathBuf::from(created["game_dir"].as_str().expect("game_dir"));
    let instance_dir = game_dir.parent().expect("instance directory");
    let pid = finished_pid();
    write_session(instance_dir, pid, pid, "started");

    let output = run(&[
        "instance",
        "sessions",
        "--data-dir",
        data.to_str().unwrap(),
        "--id",
        &id,
        "--json",
    ]);
    assert!(output.status.success(), "sessions failed: {output:?}");
    let value = json_stdout(&output);
    let session = &value["sessions"][0];
    assert_eq!(session["session_id"], "s-test");
    assert_eq!(session["state"], "lost");
    assert_eq!(session["reason"], "launcher_lost");
    assert_eq!(session["process_alive"], false);
    assert!(session.get("exit_code").is_none() || session["exit_code"].is_null());
}
