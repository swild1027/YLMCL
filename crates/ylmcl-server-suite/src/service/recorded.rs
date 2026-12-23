//! One receipt owner for commands that can change a server or start a JVM.
use super::policy::{Operation as Op, Root};
use super::{
    backup, field, inspect, journal, json, maintenance, now, path, read_optional, registry,
    with_receipt, world_locks, FileLease, Preferences, Server, Service, Value,
};
use std::path::PathBuf;

pub(super) struct Target<'a> {
    pub id: &'a str,
    pub root: PathBuf,
    pub dir: PathBuf,
    pub draft: PathBuf,
    pub vault: PathBuf,
}

impl Service {
    pub(super) fn execute_recorded(
        &self,
        target: Target<'_>,
        server: &mut Server,
        op: Op,
        req: &Value,
        status: Value,
    ) -> Result<Value, String> {
        let Target {
            id,
            root,
            dir,
            draft,
            vault,
        } = target;
        let stopped = super::stopped(&status);
        let token = crate::duty::key(field(req, "requestId")?)?;
        with_receipt(&dir, req, || {
            if stopped && op == Op::Stop {
                return Err("服务器已经停止。".into());
            }
            if stopped && op.policy().root == Root::Recover {
                let lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                    .map_err(|e| e.to_string())?
                    .ok_or("其他管理进程正在使用此服务端")?;
                let _guards = world_locks(&root)?;
                crate::rollback::recover(&root, &dir)?;
                server.lease = Some(lease)
            }
            let result = (|| match op {
                Op::DiscardOnlinePoint if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::online::discard(&dir, field(req, "task")?)
                }
                Op::DiscardOnlinePoint => {
                    Err("请先正常停服，让游戏结束写入，再丢弃临时文件。".into())
                }
                Op::SetOnlinePoints if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::online::configure(
                        &dir,
                        &root,
                        req["enabled"].as_bool().ok_or("请指定是否启用")?,
                    )
                }
                Op::SetOnlinePoints => Err("请先正常停服，再更改游戏侧组件。".into()),
                Op::SaveWorldCard => crate::player_checks::save_card(id, &dir, req),
                Op::SaveServerRequirements => {
                    crate::player_checks::save_requirements(id, &dir, req)
                }
                Op::SaveBookmark | Op::SaveTodo => crate::notebook::save(&dir, &root, req),
                Op::Start if stopped => {
                    if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                        return Err("请确认测试副本的插件数据库和外部服务已隔离".into());
                    }
                    server.runtime.start(
                        &root,
                        &path(req, "java")?,
                        field(req, "jar")?,
                        &Preferences::load(&dir)?,
                        &dir,
                    )
                }
                Op::Stop if !stopped => server.runtime.stop(),
                Op::ApplyWorldPoint if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::apply(&dir, &root, req)
                }
                Op::ApplyWorldPoint => Err("请保存并停服后再回退世界。".into()),
                Op::Backup if stopped => {
                    let _guards = world_locks(&root)?;
                    backup::backup(&root, &vault)
                }
                Op::RestoreScoped if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::rollback::apply(
                        &root,
                        &dir,
                        &vault,
                        field(req, "backupId")?,
                        serde_json::from_value(req["scope"].clone()).map_err(|e| e.to_string())?,
                        field(req, "planToken")?,
                    )
                }
                Op::RestoreScoped => Err("请保存并停止服务器后再恢复".into()),
                Op::Promote => {
                    let clone = field(req, "cloneId")?;
                    if clone == id {
                        return Err("请选择不同的测试副本和正式服。".into());
                    }
                    let src = self.routes.resolve(clone)?;
                    let _source_guard = registry::guard(&self.data, clone, &src)?;
                    let origin =
                        read_optional(&self.data.join("servers").join(clone).join("clone.json"))?;
                    if origin["source"] != id {
                        return Err("请选择这台正式服创建的测试副本".into());
                    }
                    let reviewed = req.get("draftRevision").is_some();
                    if reviewed
                        && req["draftRevision"] != maintenance::pending_plan(&draft)?["revision"]
                    {
                        return Err("正式服维护草稿已变化，请重新核对后再加入。".into());
                    }
                    let _clone_idle = if reviewed {
                        Some(
                            FileLease::try_acquire(&src.join(".ylmcl-server.lease"), false)
                                .map_err(|e| e.to_string())?
                                .ok_or("请先保存并停止测试副本，再提交它的改动。")?,
                        )
                    } else {
                        None
                    };
                    let target = field(req, "target")?;
                    let backup_id = field(&origin, "backupId")?;
                    if !inspect::filename(backup_id) || !backup_id.starts_with("backup-") {
                        return Err("试恢复副本的原备份编号无效。".into());
                    }
                    let base = vault.join(backup_id);
                    inspect::plain(&base)?;
                    let snapshot = base.join("files");
                    inspect::plain(&snapshot)?;
                    if target
                        .strip_prefix("plugins/")
                        .is_some_and(|n| inspect::filename(n) && n.to_lowercase().ends_with(".jar"))
                    {
                        inspect::plain(&src.join("plugins"))?;
                        let jar = src.join(target);
                        let snapshot_plugins = snapshot.join("plugins");
                        if snapshot_plugins.try_exists().map_err(|e| e.to_string())? {
                            inspect::plain(&snapshot_plugins)?;
                        }
                        maintenance::stage_trial_plugin(&root, &draft, &jar, &snapshot, reviewed)
                    } else {
                        if target == "server.properties" {
                            return Err(
                                "副本端口和绑定地址只用于本机，请在正式服编辑服务端配置".into()
                            );
                        }
                        if reviewed
                            && maintenance::pending(&draft)?
                                .as_array()
                                .is_some_and(|rows| {
                                    rows.iter().any(|row| {
                                        row["kind"] == "config"
                                            && maintenance::same_field(row, "target", target)
                                    })
                                })
                        {
                            return Err(
                                "正式服草稿已有该配置的改动。请先核对草稿，不会覆盖。".into()
                            );
                        }
                        let baseline = maintenance::config(&snapshot, target)?;
                        let updated = maintenance::config(&src, target)?;
                        maintenance::stage_config(
                            &root,
                            &draft,
                            target,
                            field(&updated, "text")?,
                            field(&baseline, "baseline")?,
                        )
                    }
                }
                Op::Maintain => {
                    if req.get("observedRun").is_some_and(|expected| {
                        expected != &json!({"stopped":stopped,"generation":status["generation"]})
                    }) {
                        return Err("服务器运行状态已改变，请重新预览后再维护。".into());
                    }
                    if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                        return Err("请确认测试副本外部依赖已隔离".into());
                    }
                    let java = path(req, "java")?;
                    let jar = field(req, "jar")?;
                    let revision = field(req, "revision")?;
                    let preview = crate::duty::preview(&root, &dir, req)?;
                    let settings = Preferences::load(&dir)?;
                    if req.get("settingsToken").is_some()
                        && req["settingsToken"] != preview["settingsToken"]
                    {
                        return Err("启动设置在预览后已改变，请重新核对".into());
                    }
                    let mut steps = crate::duty::Steps::begin(&dir, token, preview)?;
                    if !stopped {
                        server.runtime.command("say 服务端即将停服维护。")?;
                        steps.done("notified", Value::Null)?;
                        server.runtime.stop()?;
                        server.runtime.remember_run(&dir);
                    }
                    steps.done("stopped", Value::Null)?;
                    let guards = world_locks(&root)?;
                    let snapshot = backup::snapshot(&root, &vault, "beforeMaintenance")?;
                    steps.done("backup", snapshot["id"].clone())?;
                    journal(
                        &dir,
                        &json!({"time":now(),"op":"backup","id":snapshot["id"]}),
                    )?;
                    maintenance::apply(&root, &draft, revision, |row| {
                        steps.done("onDisk", row["target"].clone())
                    })?;
                    drop(guards);
                    let launched = server.runtime.start(&root, &java, jar, &settings, &dir)?;
                    steps.done("launched", launched["generation"].clone())?;
                    let ready = server.runtime.await_ready()?;
                    steps.done("ready", ready["generation"].clone())?;
                    Ok(ready)
                }
                _ => Err("此操作与当前运行状态冲突，请在服务器停止后创建备份".into()),
            })();
            if matches!(
                server.runtime.status()["state"].as_str(),
                Some("stopped" | "failed")
            ) {
                server.runtime.remember_run(&dir);
                server.lease = None
            }
            result
        })
    }
}
