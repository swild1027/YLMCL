use super::*;
use std::process::{Command, Stdio};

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
        match std::env::var("YLMCL_TXN_TEST_OPERATION").as_deref() {
            Ok("detach") => tx
                .stage_independent(
                    Path::new("revision.json"),
                    Integrity::Sha1(ExpectedSha1::of_bytes(br#""old-revision""#)),
                )
                .await
                .unwrap(),
            Ok("unlink") => tx
                .stage_remove(
                    Path::new("revision.json"),
                    crate::sha1_hex(br#""old-revision""#),
                )
                .unwrap(),
            _ => tx
                .stage_metadata(Path::new("revision.json"), &"new-revision")
                .await
                .unwrap(),
        }
        tx.stage_json("version.json", &"new-version").await.unwrap();
        let _receipt = tx.commit_retained().await.unwrap();
        interrupt("committed");
    }
}

#[tokio::test]
async fn shared_targets_have_independent_rollback_and_recovery_preserves_external_replacements() {
    for (operation, contest) in [
        ("detach", false),
        ("unlink", false),
        ("detach", true),
        ("unlink", true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let live = root.join("revision.json");
        let alias = root.join("alias");
        std::fs::write(&live, br#""old-revision""#).unwrap();
        std::fs::hard_link(&live, &alias).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "install::crash_tests::publishing_child"])
            .env("YLMCL_TXN_TEST_ROOT", root)
            .env("YLMCL_TXN_TEST_CRASH", "material")
            .env("YLMCL_TXN_TEST_OPERATION", operation)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73), "{operation}");
        // The original object can change through the other instance. Its
        // contents are not the rollback snapshot.
        std::fs::write(&alias, br#""edit-through-link""#).unwrap();
        if operation == "detach" {
            assert_eq!(std::fs::read(&live).unwrap(), br#""old-revision""#);
        } else {
            assert!(!live.exists());
        }
        if contest {
            let external = root.join("external");
            std::fs::write(&external, br#""old-revision""#).unwrap();
            // Same bytes are not proof that recovery owns this replacement.
            crate::atomic::atomic_replace_blocking(&external, &live).unwrap();
        }
        let report = InstallTransaction::recover(state_dir_for(root))
            .await
            .unwrap();
        assert_eq!(report.skipped, usize::from(contest));
        assert_eq!(report.rolled_back, usize::from(!contest));
        assert_eq!(std::fs::read(&live).unwrap(), br#""old-revision""#);
        assert_eq!(std::fs::read(&alias).unwrap(), br#""edit-through-link""#);
        assert!(!root.join("version.json").exists());
        let again = InstallTransaction::recover(state_dir_for(root))
            .await
            .unwrap();
        assert_eq!(again.skipped, usize::from(contest));
        assert_eq!(again.rolled_back, 0);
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
