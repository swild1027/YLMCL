use super::*;
use std::process::{Command, Stdio};

#[tokio::test]
async fn publishing_child() {
    let Some(root) = std::env::var_os("YLMCL_TXN_TEST_ROOT").map(PathBuf::from) else {
        return;
    };
    let operation = std::env::var("YLMCL_TXN_TEST_OPERATION").ok();
    let point = std::env::var("YLMCL_TXN_TEST_CRASH").unwrap();
    if point == "recovery" || operation.as_deref() == Some("recover-cleanup") {
        InstallTransaction::recover(state_dir_for(&root))
            .await
            .unwrap();
    } else {
        let mut tx = InstallTransaction::begin(&root).await.unwrap();
        match operation.as_deref() {
            Some("asset") => {
                let h = ExpectedSha1::of_bytes(b"asset");
                let relative = asset_path(&h);
                tx.require_current(&relative, None).unwrap();
                tx.stage_path(&relative, &root.join("input"), Integrity::Sha1(h), None)
                    .await
                    .unwrap();
            }
            Some("detach") => tx
                .stage_independent(
                    Path::new("revision.json"),
                    Integrity::Sha1(ExpectedSha1::of_bytes(br#""old-revision""#)),
                )
                .await
                .unwrap(),
            Some("unlink") => tx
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
        let receipt = tx.commit_retained().await.unwrap();
        if point == "empty-staging" {
            receipt.cleanup().await.unwrap();
        }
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

#[tokio::test]
async fn ordinary_interruption_preserves_post_publish_edits_and_untrusted_backups() {
    for change in [
        "edited-in-place",
        "replaced-with-same-bytes",
        "missing-target",
        "rewritten-backup-alias",
        "marker-lost",
        "marker-damaged",
        "manifest-lost",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let live = root.join("revision.json");
        let old = br#""old-revision""#;
        let new = br#""new-revision""#;
        let edited = br#""own-revision""#;
        std::fs::write(&live, old).unwrap();
        run_interruption(root, "material");
        let transaction = transaction_dirs(&state_dir_for(root)).pop().unwrap();
        let backup = transaction.join(BACKUP_DIR_NAME).join("revision.json");
        let marker = transaction.join(APPLIED_DIR_NAME).join("revision.json");
        assert_eq!(std::fs::read(&live).unwrap(), new);
        assert_eq!(std::fs::read(&backup).unwrap(), old);

        let expected_live: Option<&[u8]> = match change {
            "edited-in-place" => {
                std::fs::write(&live, edited).unwrap();
                Some(edited)
            }
            "replaced-with-same-bytes" => {
                let replacement = root.join("replacement");
                std::fs::write(&replacement, new).unwrap();
                crate::atomic::atomic_replace_blocking(&replacement, &live).unwrap();
                Some(new)
            }
            "missing-target" => {
                std::fs::remove_file(&live).unwrap();
                None
            }
            "rewritten-backup-alias" => {
                // The old inode can be rewritten through another name even
                // when the saved name and its final link count are unchanged.
                let alias = root.join("backup-alias");
                std::fs::hard_link(&backup, &alias).unwrap();
                std::fs::write(&alias, edited).unwrap();
                std::fs::remove_file(&alias).unwrap();
                Some(new)
            }
            "marker-lost" => {
                std::fs::remove_file(marker).unwrap();
                Some(new)
            }
            "marker-damaged" => {
                std::fs::write(marker, b"{").unwrap();
                Some(new)
            }
            "manifest-lost" => {
                std::fs::remove_file(transaction.join(MANIFEST_FILE_NAME)).unwrap();
                Some(new)
            }
            _ => unreachable!(),
        };
        for _ in 0..2 {
            let report = InstallTransaction::recover(state_dir_for(root))
                .await
                .unwrap();
            assert_eq!(report.skipped, 1, "{change}: {report:?}");
            assert_eq!(report.cleaned, 0, "{change}");
            assert_eq!(
                std::fs::read(&live).ok().as_deref(),
                expected_live,
                "{change}"
            );
            assert_eq!(
                std::fs::read(&backup).unwrap().as_slice(),
                if change == "rewritten-backup-alias" {
                    edited
                } else {
                    old
                },
                "{change}"
            );
        }
    }
}

#[tokio::test]
async fn a_new_file_with_equal_bytes_but_a_different_identity_is_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    run_interruption(root, "material");
    let live = root.join("revision.json");
    let replacement = root.join("replacement");
    let published = std::fs::read(&live).unwrap();
    std::fs::write(&replacement, &published).unwrap();
    crate::atomic::atomic_replace_blocking(&replacement, &live).unwrap();
    let report = InstallTransaction::recover(state_dir_for(root))
        .await
        .unwrap();
    assert_eq!(report.skipped, 1, "{report:?}");
    assert_eq!(std::fs::read(&live).unwrap(), published);
}

fn run_interruption(root: &Path, point: &str) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "install::crash_tests::publishing_child"])
        .env("YLMCL_TXN_TEST_ROOT", root)
        .env("YLMCL_TXN_TEST_CRASH", point)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73), "{point}");
}

#[tokio::test]
async fn removal_restores_only_the_expected_absence_not_a_recreated_file() {
    for recreated in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("revision.json");
        let old = br#""old-revision""#;
        let edited = br#""own-revision""#;
        std::fs::write(&path, old).unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "install::crash_tests::publishing_child"])
            .env("YLMCL_TXN_TEST_ROOT", root)
            .env("YLMCL_TXN_TEST_CRASH", "material")
            .env("YLMCL_TXN_TEST_OPERATION", "unlink")
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        assert!(!path.exists());
        if recreated {
            std::fs::write(&path, edited).unwrap();
        }
        let report = InstallTransaction::recover(state_dir_for(root))
            .await
            .unwrap();
        assert_eq!(report.skipped, usize::from(recreated));
        assert_eq!(report.rolled_back, usize::from(!recreated));
        assert_eq!(
            std::fs::read(path).unwrap(),
            if recreated { edited } else { old }
        );
    }
}

#[tokio::test]
async fn interrupted_final_cleanup_leaves_no_ambiguous_witnesses() {
    for recovered in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let live = root.join("revision.json");
        std::fs::write(&live, br#""old-revision""#).unwrap();
        if recovered {
            run_interruption(root, "material");
        }
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", "install::crash_tests::publishing_child"])
            .env("YLMCL_TXN_TEST_ROOT", root)
            .env("YLMCL_TXN_TEST_CRASH", "empty-staging")
            .stdout(Stdio::null());
        if recovered {
            child.env("YLMCL_TXN_TEST_OPERATION", "recover-cleanup");
        }
        assert_eq!(child.status().unwrap().code(), Some(73));
        let path = transaction_dirs(&state_dir_for(root)).pop().unwrap();
        assert!(std::fs::read_dir(path).unwrap().next().is_none());
        let report = InstallTransaction::recover(state_dir_for(root))
            .await
            .unwrap();
        assert_eq!(report.skipped, 0, "{report:?}");
        assert_eq!(report.cleaned, 1);
        assert_eq!(
            std::fs::read(&live).unwrap(),
            if recovered {
                br#""old-revision""#
            } else {
                br#""new-revision""#
            }
        );
    }
}

fn asset_path(h: &ExpectedSha1) -> PathBuf {
    Path::new("assets/objects")
        .join(&h.hex()[..2])
        .join(h.hex())
}

#[tokio::test]
async fn fresh_assets_survive_crash_boundaries_without_owning_external_files() {
    let kill = |root: &Path, point: &str| {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "install::crash_tests::publishing_child"])
            .env("YLMCL_TXN_TEST_ROOT", root)
            .env("YLMCL_TXN_TEST_CRASH", point)
            .env("YLMCL_TXN_TEST_OPERATION", "asset")
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73), "{point}");
    };
    for (point, action) in [
        ("material", "rollback"),
        ("marker", "recovery"),
        ("committed", "keep"),
        ("material", "edit"),
        ("material", "replace"),
        ("material", "link"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let relative = asset_path(&ExpectedSha1::of_bytes(b"asset"));
        let live = root.join(&relative);
        let state = state_dir_for(root);
        std::fs::write(root.join("input"), b"asset").unwrap();
        kill(root, point);
        let transactions = transaction_dirs(&state);
        assert_eq!(transactions.len(), 1);
        let stage = &transactions[0];
        assert!(!stage.join(APPLIED_DIR_NAME).join(&relative).exists());
        let manifest: Manifest =
            serde_json::from_slice(&std::fs::read(stage.join(MANIFEST_FILE_NAME)).unwrap())
                .unwrap();
        assert_eq!(manifest.version, MANIFEST_VERSION);
        assert!(manifest.entries[0].new_asset.is_some());
        assert_eq!(std::fs::read(&live).unwrap(), b"asset");
        match action {
            "recovery" => kill(root, "recovery"),
            "edit" => std::fs::write(&live, b"other").unwrap(),
            "replace" => {
                let foreign = root.join("replacement");
                std::fs::write(&foreign, b"asset").unwrap();
                crate::atomic::atomic_replace_blocking(&foreign, &live).unwrap();
            }
            "link" => std::fs::hard_link(&live, root.join("outside")).unwrap(),
            _ => {}
        }
        let contested = matches!(action, "edit" | "replace" | "link");
        for _ in 0..2 {
            let report = InstallTransaction::recover(&state).await.unwrap();
            assert_eq!(
                report.skipped,
                usize::from(contested),
                "{action}: {report:?}"
            );
            assert_eq!(live.exists(), contested || action == "keep", "{action}");
            assert_eq!(root.join("version.json").exists(), action == "keep");
            if contested {
                assert_eq!(
                    std::fs::read(&live).unwrap(),
                    if action == "edit" { b"other" } else { b"asset" }
                );
            }
            if action == "link" {
                assert_eq!(std::fs::read(root.join("outside")).unwrap(), b"asset");
            }
            assert_eq!(std::fs::read(root.join("input")).unwrap(), b"asset");
        }
    }
}
