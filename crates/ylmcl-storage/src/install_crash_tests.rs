use super::*;
use std::process::{Command, Stdio};

pub(super) fn interrupt(point: &str) {
    if std::env::var_os("YLMCL_TXN_TEST_CRASH").as_deref() == Some(point.as_ref()) {
        std::process::exit(73);
    }
}
#[tokio::test]
async fn publishing_child() {
    let Some(root) = std::env::var_os("YLMCL_TXN_TEST_ROOT").map(PathBuf::from) else {
        return;
    };
    if std::env::var("YLMCL_TXN_TEST_CRASH").unwrap() == "recovery" {
        InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
    } else {
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        tx.stage_metadata(Path::new("revision.json"), &"new-revision")
            .await
            .unwrap();
        tx.stage_json("version.json", &"new-version").await.unwrap();
        let _receipt = tx.commit_retained().await.unwrap();
        interrupt("committed");
    }
}
#[tokio::test]
async fn reopening_after_process_exit_uses_the_commit_decision_even_if_recovery_also_exits() {
    let run = |root: &Path, point: &str| {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "install::crash_tests::publishing_child"])
            .env("YLMCL_TXN_TEST_ROOT", root)
            .env("YLMCL_TXN_TEST_CRASH", point)
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73), "{point}");
    };
    for point in ["material", "marker", "committed"] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("revision.json"), br#""old-revision""#).unwrap();
        std::fs::write(root.join("version.json"), br#""old-version""#).unwrap();
        run(root, point);
        if point != "committed" {
            run(root, "recovery");
        }
        let report = InstallTransaction::recover(state_dir_for(root))
            .await
            .unwrap();
        assert_eq!(report.skipped, 0);
        for (file, noun) in [("revision.json", "revision"), ("version.json", "version")] {
            let value: String =
                serde_json::from_slice(&std::fs::read(root.join(file)).unwrap()).unwrap();
            assert_eq!(
                value,
                format!(
                    "{}-{noun}",
                    if point == "committed" { "new" } else { "old" }
                )
            );
        }
    }
}
