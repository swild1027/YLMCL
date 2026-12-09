use std::{fs, path::Path, process::Command};

use serde_json::Value;

fn init(cache: &Path) {
    fs::create_dir_all(cache.join(".ylmcl")).unwrap();
    fs::write(cache.join(".ylmcl/use.lease"), []).unwrap();
}

fn cache_command(data: &Path, arguments: &[&str]) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_ylmcl-cli"))
        .arg("cache")
        .args(arguments)
        .arg("--data-dir")
        .arg(data)
        .arg("--json")
        .output()
        .unwrap();
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!("{error}: {}", String::from_utf8_lossy(&output.stderr));
    });
    (output.status.success(), value)
}

#[test]
fn review_and_confirm_only_remove_the_reviewed_disposable_cache_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let cache = root.join("cache");
    init(&cache);
    let blob = cache.join(format!("{}.blob", "a".repeat(40)));
    let part = cache.join(format!("{}.blob.part", "a".repeat(40)));
    let staging = cache.join(format!("{}.fetch", "b".repeat(40)));
    let unrelated = cache.join("manual.zip");
    let independent = root.join("instance-source.jar");
    for (p, bytes) in [
        (&blob, b"installed copy's bytes".as_slice()),
        (&independent, b"installed copy's bytes"),
        (&part, b"resume"),
        (&staging, b"staging"),
        (&unrelated, b"mine"),
    ] {
        fs::write(p, bytes).unwrap();
    }

    let (ok, review) = cache_command(root, &["review", "--mode", "completed"]);
    assert!(ok);
    assert_eq!(review["status"], "ready");
    assert_eq!(review["occupancy"]["completed"]["files"], 1);
    assert_eq!(review["occupancy"]["staging"]["files"], 2);
    assert_eq!(review["occupancy"]["other_entries"], 1);
    assert_eq!(review["cleanup"]["completed"]["logical_bytes"], 22);
    assert_eq!(review["cleanup"]["staging"]["files"], 0);
    assert!(blob.exists(), "the preview is read-only");

    let token = review["confirmation"].as_str().unwrap();
    let (ok, wrong_mode) = cache_command(root, &["clean", "--confirm", token]);
    assert!(!ok);
    assert_eq!(wrong_mode["status"], "review_changed");
    assert!(blob.exists());

    let (ok, result) = cache_command(root, &["clean", "--mode", "completed", "--confirm", token]);
    assert!(ok);
    assert_eq!(result["status"], "applied");
    assert_eq!(result["removed"]["completed"]["logical_bytes"], 22);
    assert_eq!(result["not_removed"], 0);
    assert!(!blob.exists());
    assert_eq!(fs::read(independent).unwrap(), b"installed copy's bytes");
    assert_eq!(fs::read(part).unwrap(), b"resume");
    assert_eq!(fs::read(staging).unwrap(), b"staging");
    assert_eq!(fs::read(unrelated).unwrap(), b"mine");
}

#[test]
fn desktop_cache_directory_change_invalidates_a_cli_confirmation() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let default = root.join("cache");
    let custom = root.join("user-cache");
    for path in [&default, &custom] {
        init(path);
        fs::write(path.join(format!("{}.blob", "f".repeat(40))), b"same data").unwrap();
    }
    let (ok, review) = cache_command(root, &["review", "--mode", "completed"]);
    assert!(ok);
    let token = review["confirmation"].as_str().unwrap();
    let mut settings = ylmcl_contract::LauncherSettings::default();
    settings.download.cache_dir = Some(custom.clone());
    fs::write(
        root.join("launcher.json"),
        serde_json::to_vec(&serde_json::json!({
            "schema_version": 1,
            "settings": settings,
        }))
        .unwrap(),
    )
    .unwrap();
    let (ok, result) = cache_command(root, &["clean", "--mode", "completed", "--confirm", token]);
    assert!(!ok);
    assert_eq!(result["status"], "review_changed");
    let (ok, review) = cache_command(root, &["review", "--mode", "completed"]);
    assert!(ok);
    assert_eq!(review["path"], custom.to_str().unwrap());
    assert_eq!(review["occupancy"]["completed"]["files"], 1);
    assert!(default.join(format!("{}.blob", "f".repeat(40))).is_file());
}
