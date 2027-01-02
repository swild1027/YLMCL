use super::*;
use ylmcl_contract::{DependencyKind, ListLocalModsRequest};

async fn chain() -> (
    MockSource,
    tempfile::TempDir,
    AppService,
    String,
    String,
    ResourceReceipt,
) {
    let (source, temp, app, id, b) = installed_fixture().await;
    publish_dependent(&source, "required");
    let a = app
        .install_resource(dependent_request(&id))
        .await
        .unwrap()
        .receipt;
    (source, temp, app, id, b, a)
}

fn rows(app: &AppService, id: &str, names: &[&str]) -> Vec<String> {
    let inventory = app
        .list_local_mods(ListLocalModsRequest {
            instance_id: id.into(),
        })
        .unwrap();
    names
        .iter()
        .map(|name| {
            inventory
                .rows
                .iter()
                .find(|r| r.file_name == *name)
                .unwrap()
                .row_id
                .clone()
        })
        .collect()
}

#[tokio::test]
async fn a_changed_or_duplicate_receipt_never_authorizes_a_different_mod() {
    let (_source, directory, app, id, receipt_id) = installed_fixture().await;
    let receipts = directory.path().join("data/acquisition/receipts");
    let record = receipts.join(format!("{receipt_id}.json"));
    let (list, review) = app.review_mod_inventory(&id).unwrap();
    let row = &list.listing.rows[0];
    assert_eq!(row.receipt_id.as_deref(), Some(receipt_id.as_str()));
    let mut receipt = app
        .list_installed_resources(&id)
        .unwrap()
        .receipts
        .remove(0);
    receipt.installed_unix_ms += 1;
    let changed = serde_json::to_vec(&receipt).unwrap();
    std::fs::write(&record, &changed).unwrap();
    let ids = [row.row_id.clone()];
    assert!(app
        .toggle_reviewed_mods(&review, &ids, false, None)
        .unwrap()
        .into_report()
        .unwrap()
        .outcomes[0]
        .result
        .is_err());
    assert!(app.reviewed_mod_remove_preview(&review, &ids[0]).is_err());
    assert_eq!(std::fs::read(&record).unwrap(), changed);
    receipt.receipt_id = "a".repeat(40);
    let duplicate = receipts.join(format!("{}.json", receipt.receipt_id));
    std::fs::write(&duplicate, serde_json::to_vec(&receipt).unwrap()).unwrap();
    let (fresh, next) = app.review_mod_inventory(&id).unwrap();
    assert!(!fresh.listing.rows[0].managed);
    assert!(fresh
        .listing
        .issues
        .iter()
        .any(|issue| issue.message.contains("多份安装记录")));
    assert!(app
        .toggle_reviewed_mods(&next, &ids, false, None)
        .unwrap()
        .into_report()
        .unwrap()
        .outcomes[0]
        .result
        .is_err());
    assert!(app.local_mod_remove_preview(&id, &ids[0]).is_err());
    assert!(app
        .set_local_mod_enabled(ylmcl_contract::SetLocalModEnabledRequest {
            instance_id: id,
            row_id: ids[0].clone(),
            enabled: false
        })
        .is_err());
    assert_eq!(std::fs::read(&row.disk_path).unwrap(), b"managed content");
    assert_eq!(std::fs::read(&record).unwrap(), changed);
    assert_eq!(
        std::fs::read(duplicate).unwrap(),
        serde_json::to_vec(&receipt).unwrap()
    );
}

#[tokio::test]
async fn the_same_final_set_preserves_a_required_chain_in_either_selection_order() {
    for names in [
        ["example-mod.jar", "dependent.jar"],
        ["dependent.jar", "example-mod.jar"],
    ] {
        let (_source, _temp, app, id, _, a) = chain().await;
        let game = app.instance(&id).unwrap().game_dir;
        let a_path = game.join(&a.relative_path);
        let b_path = game.join("mods/example-mod.jar");
        let selected = rows(&app, &id, &names);
        for enabled in [false, true] {
            let done = app
                .set_local_mods_enabled(&id, Some(&game.join("mods")), &selected, enabled)
                .unwrap();
            assert_eq!(done.outcomes.len(), 2);
            assert!(done.outcomes.into_iter().all(|r| r.result.is_ok()));
            assert_eq!(a_path.exists(), enabled);
            assert_eq!(b_path.exists(), enabled);
        }
    }
}

#[tokio::test]
async fn an_unselected_dependent_keeps_the_a_b_chain_active_but_not_an_independent_row() {
    let (source, _temp, app, id, _, a) = chain().await;
    let payload = b"outside dependent";
    let mut c = version_json(
        "outside",
        "1.20.1",
        "fabric",
        &source.url("/files/outside.jar"),
        &sha1_of(payload),
        payload.len(),
    );
    c["id"] = json!("outside-v1");
    c["files"][0]["filename"] = json!("outside.jar");
    c["dependencies"] = json!([{"project_id":"dependent","version_id":"dependent-v1","dependency_type":"required"}]);
    source.json("/v2/version/outside-v1", &c);
    source.bytes("/files/outside.jar", payload.to_vec());
    app.install_resource(ResourceInstallRequest {
        project_id: "outside".into(),
        file_id: "outside-v1".into(),
        ..request(&id, None)
    })
    .await
    .unwrap();
    let game = app.instance(&id).unwrap().game_dir;
    std::fs::write(
        game.join("mods/independent.jar"),
        b"independent player file",
    )
    .unwrap();
    let chosen = rows(
        &app,
        &id,
        &["example-mod.jar", "independent.jar", "dependent.jar"],
    );
    let done = app
        .set_local_mods_enabled(&id, None, &chosen, false)
        .unwrap();
    assert_eq!(done.outcomes.iter().filter(|r| r.result.is_ok()).count(), 1);
    assert!(game.join("mods/independent.jar.disabled").is_file());
    assert!(game.join(&a.relative_path).is_file() && game.join("mods/example-mod.jar").is_file());
}

#[tokio::test]
async fn a_known_dependency_cycle_is_not_partially_renamed() {
    let (_source, _temp, app, id, b, a) = chain().await;
    let root = app.instance(&id).unwrap().game_dir;
    let data = root.parent().unwrap().parent().unwrap().parent().unwrap();
    let file = data.join("acquisition/receipts").join(format!("{b}.json"));
    let mut receipt: ResourceReceipt =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    receipt
        .dependencies
        .push(ylmcl_contract::ResourceDependency {
            project_id: Some(a.project_id.clone()),
            file_id: Some(a.version_id.clone()),
            kind: DependencyKind::Required,
        });
    std::fs::write(file, serde_json::to_vec(&receipt).unwrap()).unwrap();
    let chosen = rows(&app, &id, &["example-mod.jar", "dependent.jar"]);
    let result = app
        .set_local_mods_enabled(&id, None, &chosen, false)
        .unwrap();
    assert!(result.outcomes.iter().all(|r| r
        .result
        .as_ref()
        .unwrap_err()
        .message
        .contains("循环依赖")));
    assert!(root.join("mods/example-mod.jar").is_file() && root.join(&a.relative_path).is_file());
}

#[cfg(windows)]
#[tokio::test]
async fn a_failed_rename_does_not_release_a_prerequisite() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_source, _temp, app, id, _, a) = chain().await;
    let root = app.instance(&id).unwrap().game_dir;
    let path = root.join(&a.relative_path);
    let _held = std::fs::File::options()
        .read(true)
        .share_mode(1 | 2)
        .open(&path)
        .unwrap();
    let chosen = rows(&app, &id, &["example-mod.jar", "dependent.jar"]);
    let result = app
        .set_local_mods_enabled(&id, None, &chosen, false)
        .unwrap();
    assert!(result.outcomes.iter().all(|r| r.result.is_err()));
    assert!(path.is_file() && root.join("mods/example-mod.jar").is_file());
    // The operation did not fake the planned final state in either receipt.
    assert!(app
        .list_installed_resources(&id)
        .unwrap()
        .receipts
        .iter()
        .all(|r| r.enabled));
}

#[tokio::test]
async fn a_batch_reports_only_risks_from_dependents_still_active_at_the_actual_write() {
    let (_source, _temp, app, id, _, a) = chain().await;
    let game = app.instance(&id).unwrap().game_dir;
    let a_path = game.join(&a.relative_path);
    let edited = vec![b'!'; a.size_bytes as usize];
    std::fs::write(&a_path, &edited).unwrap();
    let b = rows(&app, &id, &["example-mod.jar"]);
    let outcome = app.set_local_mods_enabled(&id, None, &b, false).unwrap();
    let warnings = outcome.outcomes[0].result.as_ref().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("dependent.jar") && warnings[0].contains("ver-001"));
    assert_eq!(std::fs::read(&a_path).unwrap(), edited);
    app.set_local_mods_enabled(&id, None, &b, true).unwrap();
    let pair = rows(&app, &id, &["example-mod.jar", "dependent.jar"]);
    let done = app.set_local_mods_enabled(&id, None, &pair, false).unwrap();
    assert!(done.outcomes.iter().all(|r| r.result.is_ok()));
    // The external edit remains independent of the original pack receipt.
    assert_eq!(
        std::fs::read(game.join("mods/dependent.jar.disabled")).unwrap(),
        edited
    );
}

#[cfg(windows)]
#[tokio::test]
async fn a_risk_report_tracks_whether_its_edited_dependent_actually_stopped() {
    use std::os::windows::fs::OpenOptionsExt;
    for block_dependent in [false, true] {
        let (source, _temp, app, id, _) = installed_fixture().await;
        // The provider sorts before this edited dependent. No verified edge
        // orders the two writes, so a warning is observed while stopping B.
        publish_named_dependent(
            &source,
            "z-dependent.jar",
            json!([{"project_id":"proj-example","version_id":"ver-001","dependency_type":"required"}]),
        );
        let a = app
            .install_resource(dependent_request(&id))
            .await
            .unwrap()
            .receipt;
        let game = app.instance(&id).unwrap().game_dir;
        let a_path = game.join(&a.relative_path);
        let edited = vec![b'!'; a.size_bytes as usize];
        std::fs::write(&a_path, &edited).unwrap();
        let _hold = block_dependent.then(|| {
            std::fs::File::options()
                .read(true)
                .share_mode(1 | 2)
                .open(&a_path)
                .unwrap()
        });
        let selected = rows(&app, &id, &["example-mod.jar", "z-dependent.jar"]);
        let result = app
            .set_local_mods_enabled(&id, None, &selected, false)
            .unwrap();
        let provider = result
            .outcomes
            .iter()
            .find(|row| row.row_id == selected[0])
            .unwrap();
        let warnings = provider.result.as_ref().unwrap();
        assert_eq!(warnings.len(), usize::from(block_dependent));
        if block_dependent {
            assert!(warnings[0].contains("z-dependent.jar"));
        }
        let edited_result = result
            .outcomes
            .iter()
            .find(|row| row.row_id == selected[1])
            .unwrap();
        assert_eq!(edited_result.result.is_err(), block_dependent);
        assert!(game.join("mods/example-mod.jar.disabled").is_file());
        let actual = if block_dependent {
            a_path
        } else {
            game.join("mods/z-dependent.jar.disabled")
        };
        assert_eq!(std::fs::read(actual).unwrap(), edited);
    }
}
