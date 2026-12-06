//! Returns after durable admission. No component or window owns the worker.
use crate::{suite::relay, suite_install};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_app::AppService;
use ylmcl_contract::ServerPackChoice;
use ylmcl_storage::FileLease;
use ylmcl_suite_ipc::creation::{Journal, Run};
pub use ylmcl_suite_ipc::creation::{Phase, Status};

fn recipe(input: &Value) -> Result<Value, String> {
    if input["acceptEula"] != true {
        return Err("创建前请先阅读并同意 Minecraft EULA。".into());
    }
    let mut v = if let Some(p) = input.get("pack") {
        let pack: ServerPackChoice =
            serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        json!({"pack":pack,"version":pack.game_version})
    } else {
        let kind = input["kind"]
            .as_str()
            .filter(|s| matches!(*s, "Paper" | "Vanilla"))
            .ok_or("未知服务端核心")?;
        json!({"kind":kind,"version":input["version"]})
    };
    if !v["version"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s.len() <= 64)
    {
        return Err("缺少有效游戏版本".into());
    }
    v["title"] = json!(input["title"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(120)
        .collect::<String>());
    v["acceptEula"] = json!(true);
    Ok(v)
}
async fn ask(data: &Path, req: Value) -> Result<Value, String> {
    let data = data.to_owned();
    tokio::task::spawn_blocking(move || relay(&data, req))
        .await
        .map_err(|e| e.to_string())?
}
/// The two shells share the same journal and admission; the active desktop
/// runtime owns the preparatory worker until the signed manager takes over.
pub async fn handle(service: Arc<AppService>, data: PathBuf, req: Value) -> Result<Value, String> {
    match req["op"].as_str() {
        Some("creationList" | "creationControl") => {
            return tokio::task::spawn_blocking(move || {
                suite_install::current(&data)?;
                let journal = Journal::new(&data.join("server-suite"));
                if req["op"] == "creationList" {
                    let rows = journal.list()?;
                    let free = !rows.iter().any(|r| r.status.live());
                    return Ok(Value::Array(rows.iter().map(|r| r.view(free)).collect()));
                }
                Ok(journal
                    .command(
                        req["job"].as_str().ok_or("缺少任务编号")?,
                        req["attempt"].as_u64().ok_or("缺少任务代次")?,
                        req["action"].as_str().ok_or("缺少操作")?,
                    )?
                    .view(false))
            })
            .await
            .map_err(|e| e.to_string())?;
        }
        Some("creationStart" | "creationRetry") => {}
        _ => return Err("未知建服操作".into()),
    }
    let (input, attempt) = if req["op"] == "creationRetry" {
        (None, Some(req["attempt"].as_u64().ok_or("缺少任务代次")?))
    } else {
        (Some(recipe(&req["input"])?), None)
    };
    let id = if attempt.is_some() {
        req["job"].as_str()
    } else {
        req["input"]["requestId"].as_str()
    }
    .ok_or("缺少任务编号")?
    .to_owned();
    let lease = FileLease::try_acquire_async(&suite_install::lease_path(&data), true)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("套件正在切换")?;
    if ask(&data, json!({"op":"creationProtocol"})).await != Ok(json!(1)) {
        return Err("无法确认套件支持可控建服。请核对套件版本与管理器连接，未开始创建。".into());
    }
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let journal = Journal::new(&data.join("server-suite"));
        let (run, worker, row) = journal.start(&id, input, attempt)?;
        let snapshot = row.view(false);
        // No view-owned await between admission and passing on both leases.
        runtime.spawn(async move {
            let (_lease, _worker) = (lease, worker);
            let result = prepare(&service, &data, &row.input, &row.id, &run).await;
            // Once the manager claims the task it writes its own terminal
            // receipt, even if the desktop closes before the reply.
            if let Err(message) = result {
                let _ = run.finish(&Err(message));
            }
        });
        Ok(snapshot)
    })
    .await
    .map_err(|e| e.to_string())?
}
async fn prepare(
    service: &AppService,
    data: &Path,
    input: &Value,
    id: &str,
    run: &Run,
) -> Result<Value, String> {
    if run.attempt() > 1
        && ask(data, json!({"op":"publishedCreation","requestId":id})).await? == true
    {
        run.enter(Phase::Handoff).await?;
        return ask(data,json!({"op":"createManaged","creationAttempt":run.attempt(),"requestId":id,"recoverOnly":true})).await;
    }
    let monitor = run.monitor();
    let mut next = if let Some(p) = input.get("pack") {
        let choice = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        let pack = tokio::select! {
            biased; _=monitor.token.wait()=>return Err("已停止读取整合包来源".into()),
            result=service.server_pack_download(choice)=>result.map_err(|e|e.to_string())?
        };
        json!({"op":"createPack","pack":pack,"version":pack.version})
    } else {
        json!({"op":"createManaged","kind":input["kind"],"version":input["version"]})
    };
    run.enter(Phase::Java).await?;
    next["java"] = json!(service
        .server_java_controlled(
            input["version"].as_str().ok_or("缺少游戏版本")?,
            &monitor.token
        )
        .await
        .map_err(|e| e.to_string())?);
    run.enter(Phase::Handoff).await?;
    drop(monitor);
    next["requestId"] = json!(id);
    next["creationAttempt"] = json!(run.attempt());
    next["acceptEula"] = json!(true);
    ask(data, next).await
}
