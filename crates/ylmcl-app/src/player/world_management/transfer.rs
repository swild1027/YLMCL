//! Multi-root publication into an existing environment. A single new world
//! uses a directory rename instead, preserving empty folders as well.
use super::*;
use ylmcl_storage::{InstallTransaction, Integrity};
pub(super) fn check(root: &Path, extras: &BTreeSet<String>) -> Result<()> {
    for name in extras {
        if !OPTIONAL.contains(&name.as_str()) {
            return Err(invalid("不支持的附带资料"));
        }
        let path = checked_under(root, Path::new(name))?;
        if path.try_exists().map_err(error)? {
            return Err(invalid(format!(
                "目标中已有 {name}，请取消该项或改为新建长期副本。"
            )));
        }
    }
    Ok(())
}
pub(super) async fn write(
    plan: &CopyReview,
    app: &AppService,
    source_world: &Path,
    name: &str,
    extras: &BTreeSet<String>,
    facts: &BTreeMap<PathBuf, String>,
) -> Result<()> {
    let game = &plan.target.row.game_dir;
    let root = &plan.target.writable;
    let prefix = root.strip_prefix(game).map_err(error)?;
    let _lease = ylmcl_orchestrator::lock_client_root(game)
        .await
        .map_err(error)?;
    let dest = prefix.join("saves").join(leaf(name)?);
    let mut tx = InstallTransaction::begin(game).await.map_err(error)?;
    let staged = async {
        tx.require_absent(&dest).map_err(error)?;
        for extra in extras {
            if !facts.keys().any(|key| key.starts_with(extra)) {
                return Err(invalid(format!(
                    "{extra} 为空，若需保留空目录，请新建长期副本。"
                )));
            }
            tx.require_absent(&prefix.join(extra)).map_err(error)?;
        }
        for (rel, digest) in facts {
            let out = match rel.strip_prefix(source_world) {
                Ok(rest) => dest.join(rest),
                Err(_) => prefix.join(rel),
            };
            let src = checked_under(&plan.source.writable, rel)?;
            let sha = ylmcl_storage::sha1_file_blocking(&src).map_err(error)?;
            tx.require_current(&out, None).map_err(error)?;
            tx.stage_path(
                &out,
                &src,
                Integrity::sha1(sha, None).map_err(error)?,
                Some(digest),
            )
            .await
            .map_err(error)?;
        }
        if inspect_files(&plan.source.writable, plan.world.as_deref(), extras, None)?.0
            != plan.digest
        {
            return Err(invalid("复制过程中来源资料发生变化"));
        }
        plan.check_registration(app)?;
        let marker = Path::new(".ylmcl/world-transfers").join(format!("{}.json", tx.id()));
        tx.require_current(&marker, None).map_err(error)?;
        tx.stage_json(
            &marker,
            &serde_json::json!({"version":1,"world":name,"files":facts.len(),"sha256":plan.digest}),
        )
        .await
        .map_err(error)?;
        Ok::<_, CommandError>(())
    }
    .await;
    if let Err(e) = staged {
        tx.abort().await.map_err(error)?;
        return Err(e);
    }
    let done = tx.commit_retained().await.map_err(error)?;
    if let Err(e) = done.cleanup().await {
        ylmcl_storage::diagnostic!("world transfer cleanup deferred: {e}");
    }
    Ok(())
}
