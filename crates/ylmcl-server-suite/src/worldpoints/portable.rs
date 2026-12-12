//! A separately keyed, standard restic repository. The managed vault is a read
//! source only; an export never enrolls a new key in it or copies its DPAPI file.
use super::{
    err, local_repository, lock, points, recovery::validate_password, repo_at, vault, Result, TAG,
};
use rustic_core::{CheckOptions, ConfigOptions, Credentials, KeyOptions};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, io, path::Path};

fn require_new(dest: &Path) -> Result<()> {
    match fs::symlink_metadata(dest) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(err(error)),
        Ok(_) => Err("目标已存在，不会覆盖。".into()),
    }
}

pub(crate) fn export_history(dir: &Path, dest: &Path, password: &str) -> Result<Value> {
    validate_password(password)?;
    require_new(dest)?;
    let parent = dest.parent().ok_or("请选择新的仓库目录。")?;
    let credentials = Credentials::Password(password.into());

    let (stage, world_points, expected) = {
        let _lease = lock(dir, true)?;
        let vault = vault(dir);
        if !vault.try_exists().map_err(err)? {
            return Err("没有已保存的回档点可导出。".into());
        }
        let points = points(&vault)?;
        if points.is_empty() {
            return Err("没有已保存的回档点可导出。".into());
        }
        let source = repo_at(&vault, false)?.to_indexed().map_err(err)?;
        let mut expected = BTreeSet::new();
        let mut snapshots = Vec::new();
        for point in &points {
            let label = format!("{TAG}{}", point.id);
            for member in point.members() {
                let mut snapshot = source
                    .get_snapshot_from_str(member.snapshot, |_| true)
                    .map_err(err)?;
                if matches!(
                    member.read(&source, &snapshot, &point.id)?,
                    super::assets::Entry::LegacyEmpty
                ) {
                    snapshot.tags.add("ylmcl-presence:legacy-empty".to_owned());
                }
                if !expected.insert(snapshot.id) {
                    return Err("回档点的内部快照不匹配，未导出仓库。".into());
                }
                // Standard snapshot tags are encrypted with the rest of the
                // snapshot. Keep grouping and both paths readable in restic,
                // without an external index exposing private world names.
                snapshot.original = Some(snapshot.id);
                snapshot.tags.add(label.clone());
                snapshot.tags.add(format!("ylmcl-name:{}", point.name));
                if let Some(proof) = &point.save_proof {
                    snapshot.tags.add(format!("ylmcl-save-proof:{proof}"));
                }
                snapshot
                    .tags
                    .add(format!("ylmcl-captured-ms:{}", point.created_at_ms));
                if let Some(scope) = &point.asset_scope {
                    snapshot.tags.add(format!(
                        "ylmcl-scope:{}",
                        serde_json::to_string(scope).map_err(err)?
                    ));
                }
                if point.asset_only.is_some() {
                    snapshot.tags.add("ylmcl-assets-only".to_owned());
                }
                snapshot.tags.add(format!("ylmcl-source:{}", member.source));
                snapshot.tags.add(format!("ylmcl-target:{}", member.target));
                snapshots.push(snapshot);
            }
        }
        let stage = tempfile::Builder::new()
            .prefix(".ylmcl-history-")
            .tempdir_in(parent)
            .map_err(err)?;
        let target = local_repository(stage.path())?
            .init(
                &credentials,
                &KeyOptions::default(),
                &ConfigOptions::default(),
            )
            // Do not propagate a third-party credential error to IPC/logs.
            .map_err(|_| "无法创建独立加密仓库，请检查保存位置是否可写。")?
            .to_indexed_ids()
            .map_err(err)?;
        source.copy(&target, &snapshots).map_err(err)?;
        (stage, points.len(), expected)
    };

    // Reopen by password alone, then verify the actual bytes in the newly
    // written repository. A failed or interrupted export is not published.
    let target = local_repository(stage.path())?
        .open(&credentials)
        .map_err(|_| "导出仓库未能使用恢复口令重新打开。")?;
    let snapshots = target.get_all_snapshots().map_err(err)?;
    let actual: BTreeSet<_> = snapshots.iter().filter_map(|snap| snap.original).collect();
    if actual != expected || snapshots.len() != expected.len() {
        return Err("导出仓库缺少回档点成员，未发布。".into());
    }
    target
        .check(CheckOptions::default().read_data(true))
        .and_then(|results| results.is_ok())
        .map_err(err)?;
    drop(target);

    fs::write(
        stage.path().join("RECOVER.txt"),
        include_str!("portable-recovery.txt"),
    )
    .map_err(err)?;
    require_new(dest)?;
    // The shipped Windows manager cannot replace another directory with
    // fs::rename. Stage in the chosen parent to publish on the same volume.
    fs::rename(stage.path(), dest).map_err(err)?;
    Ok(json!({"destination":dest,"points":world_points,"snapshots":snapshots.len()}))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn broken_history_never_publishes_a_repository() {
        let t = tempfile::tempdir().unwrap();
        let server = t.path().join("server");
        let manager = t.path().join("manager");
        fs::create_dir(&manager).unwrap();
        fs::create_dir_all(server.join("world")).unwrap();
        fs::write(server.join("world/level.dat"), b"test world").unwrap();
        let point = super::super::capture(
            &manager,
            &server,
            &json!({"requestId":"00000000000000000000000000000001"}),
        )
        .unwrap();
        let snapshot = point["worlds"]["world"].as_str().unwrap();
        let vault = vault(&manager);
        let chunk = vault.join("chunks/snapshots").join(snapshot);
        let held = t.path().join("missing-snapshot");
        fs::rename(&chunk, &held).unwrap();
        let destination = t.path().join("export");
        let password = "A long disposable test password";
        assert!(export_history(&manager, &destination, password).is_err());
        assert!(!destination.exists());
        fs::rename(&held, &chunk).unwrap();
        let packs = vault.join("chunks/data");
        let pack = fs::read_dir(packs)
            .unwrap()
            .filter_map(|bucket| {
                let dir = bucket.unwrap();
                fs::read_dir(dir.path())
                    .unwrap()
                    .next()
                    .map(|file| file.unwrap().path())
            })
            .next()
            .unwrap();
        fs::rename(&pack, &held).unwrap();
        assert!(export_history(&manager, &destination, password).is_err());
        assert!(!destination.exists());
        fs::rename(held, pack).unwrap();
        // Include a partial checkpoint in the independently keyed export.
        fs::create_dir_all(server.join("config/cobblemon")).unwrap();
        fs::write(
            server.join("config/cobblemon/main.json"),
            r#"{"storageFormat":"nbt"}"#,
        )
        .unwrap();
        fs::create_dir_all(server.join("world/pokemon")).unwrap();
        fs::write(server.join("world/pokemon/team"), "before").unwrap();
        super::super::capture(&manager, &server, &json!({"requestId":"2".repeat(32)})).unwrap();
        fs::write(server.join("world/pokemon/team"), "after").unwrap();
        super::super::apply(&manager,&server,&json!({"requestId":"3".repeat(32),"point":"2".repeat(32),"restoreParts":{"world":false,"pokemon":true,"balance":false}})).unwrap();
        let exported = export_history(&manager, &destination, password).unwrap();
        assert_eq!(exported["points"], 3);
        assert_eq!(exported["snapshots"], 3);
    }
}
