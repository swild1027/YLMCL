//! Argument validation and a two-process check of durable install retry identity.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use ylmcl_cli::{parse_create_install_args, EXIT_INSTALL};

/// A directory this test creates and owns; no external crate or lock change.
struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("ylmcl-m1-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn words(raw: &[&str]) -> Vec<String> {
    raw.iter().map(|word| word.to_string()).collect()
}

#[test]
fn create_install_args_require_the_owned_inputs_and_parse_components() {
    let args = parse_create_install_args(&words(&[
        "--dedupe-key",
        "dedupe:new-game-1-20-1",
        "--name",
        "My Game",
        "--game-version",
        "1.20.1",
        "--data-dir",
        "C:/tmp/example",
        "--component",
        "fabric@0.20.1",
        "--source-mode",
        "official",
        "--json",
    ]))
    .unwrap();
    assert_eq!(args.dedupe_key, "dedupe:new-game-1-20-1");
    assert_eq!(args.name, "My Game");
    assert_eq!(args.game_version, "1.20.1");
    assert_eq!(args.components.len(), 1);
    assert_eq!(args.components[0].id, "fabric");
    assert_eq!(args.components[0].version, "0.20.1");
    assert!(args.json);

    for raw in [
        words(&["--name", "Game", "--game-version", "1.20.1"]),
        words(&["--dedupe-key", "k", "--game-version", "1.20.1"]),
        words(&["--dedupe-key", "k", "--name", "Game"]),
        words(&[
            "--dedupe-key",
            "k",
            "--name",
            "Game",
            "--game-version",
            "1.20.1",
        ]),
        words(&[
            "--dedupe-key",
            "k",
            "--name",
            "Game",
            "--game-version",
            "1.20.1",
            "--data-dir",
            "C:/tmp/example",
            "--component",
            "fabric",
        ]),
        words(&[
            "--dedupe-key",
            "k",
            "--name",
            "Game",
            "--game-version",
            "1.20.1",
            "--data-dir",
            "C:/tmp/example",
            "--source-mode",
            "mirror",
        ]),
    ] {
        assert!(
            parse_create_install_args(&raw).is_err(),
            "{raw:?} must not be accepted"
        );
    }
    assert!(parse_create_install_args(&words(&["--help"])).unwrap().help);
}

#[test]
fn repeating_the_same_confirmation_in_a_new_process_reuses_the_instance() {
    let directory = TestDir::new();
    let data_dir = directory.path().join("data");
    std::fs::create_dir_all(&data_dir).unwrap();
    let base = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"));
        command.args([
            "create-install",
            "--dedupe-key",
            "dedupe:controlled-1-20-1",
            "--name",
            "Controlled Game",
            "--game-version",
            "1.20.1",
            "--data-dir",
        ]);
        command.arg(&data_dir);
        // An unreachable loopback host makes both executions fail predictably.
        command.args([
            "--manifest-url",
            "http://127.0.0.1:9/manifest.json",
            "--json",
        ]);
        command
    };

    let first = base().output().unwrap();
    assert_eq!(
        first.status.code(),
        Some(EXIT_INSTALL),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_value: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_value["created_now"], true);
    assert_eq!(first_value["resumed"], false);
    assert_eq!(first_value["state"], "failed");
    assert_eq!(first_value["error"]["code"], "network_failed");
    let instance_id = first_value["instance_id"].as_str().unwrap().to_string();
    assert!(!instance_id.is_empty());

    // A fresh process is the restart case: the in-memory job is gone but the
    // persisted request record must still prevent a second instance.
    let second = base().output().unwrap();
    assert_eq!(
        second.status.code(),
        Some(EXIT_INSTALL),
        "stderr: {}",
        String::from_utf8_lossy(&second.stderr)
    );
    let second_value: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(second_value["state"], "failed");
    assert_eq!(second_value["created_now"], false, "no second instance");
    assert_eq!(second_value["instance_id"], instance_id);
    assert_eq!(
        second_value["job_id"], first_value["job_id"],
        "the resumed execution keeps one visible task"
    );
    assert_eq!(
        second_value["resumed"], true,
        "only the install is restarted"
    );
    assert_eq!(
        second_value["request_fingerprint"], first_value["request_fingerprint"],
        "an identical request keeps one fingerprint"
    );
}
