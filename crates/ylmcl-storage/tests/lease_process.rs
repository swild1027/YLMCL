use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use ylmcl_storage::FileLease;

fn temp_dir() -> tempfile::TempDir {
    let base =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/storage");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::tempdir_in(&base).unwrap()
}

#[test]
fn child_holder_fixture() {
    let Some(path) = std::env::var_os("YLMCL_TEST_LEASE_HOLDER") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let _lease = FileLease::try_acquire(&path, false).unwrap().unwrap();
    std::fs::write(path.with_extension("ready"), b"ready").unwrap();
    std::thread::sleep(Duration::from_secs(10));
}

#[test]
fn live_process_excludes_new_owner_and_process_death_releases_lease() {
    let dir = temp_dir();
    let path = dir.path().join("shared.lease");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_holder_fixture"])
        .env("YLMCL_TEST_LEASE_HOLDER", &path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while !path.with_extension("ready").exists() && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let ready = path.with_extension("ready").exists();
    let blocked = ready && FileLease::try_acquire(&path, false).unwrap().is_none();
    let _ = child.kill();
    child.wait().unwrap();
    assert!(ready, "helper must hold the lease before this assertion");
    assert!(blocked, "a live process cannot be timed out or stolen");
    assert!(
        path.exists(),
        "process death does not unlink the lease identity"
    );
    assert!(FileLease::try_acquire(&path, false).unwrap().is_some());
}
