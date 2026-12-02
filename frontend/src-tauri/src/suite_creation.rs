//! Returns after durable admission. No component or window owns the worker.
use super::{relay, suite_install};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_app::AppService;
use ylmcl_contract::ServerPackChoice;
use ylmcl_storage::FileLease;
use ylmcl_suite_ipc::creation::{Journal, Phase, Run};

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
    tauri::async_runtime::spawn_blocking(move || relay(&data, req))
        .await
        .map_err(|e| e.to_string())?
}
pub(super) async fn handle(
    service: Arc<AppService>,
    data: PathBuf,
    req: Value,
) -> Result<Value, String> {
    suite_install::current(&data)?;
    let journal = Journal::new(&data.join("server-suite"));
    match req["op"].as_str() {
        Some("creationList") => {
            let rows = journal.list()?;
            let free = !rows.iter().any(|r| r.status.live());
            return Ok(Value::Array(rows.iter().map(|r| r.view(free)).collect()));
        }
        Some("creationControl") => {
            return Ok(journal
                .command(
                    req["job"].as_str().ok_or("缺少任务编号")?,
                    req["attempt"].as_u64().ok_or("缺少任务代次")?,
                    req["action"].as_str().ok_or("缺少操作")?,
                )?
                .view(false))
        }
        _ => {}
    }
    let lease = FileLease::try_acquire_async(&suite_install::lease_path(&data), true)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("套件正在切换")?;
    if ask(&data, json!({"op":"creationProtocol"})).await != Ok(json!(1)) {
        return Err("无法确认套件支持可控建服。请核对套件版本与管理器连接，未开始创建。".into());
    }
    let (id, input, retry) = if req["op"] == "creationRetry" {
        (
            req["job"].as_str(),
            None,
            Some(req["attempt"].as_u64().ok_or("缺少任务代次")?),
        )
    } else {
        (
            req["input"]["requestId"].as_str(),
            Some(recipe(&req["input"])?),
            None,
        )
    };
    let (run, worker, row) = journal.start(id.ok_or("缺少任务编号")?, input, retry)?;
    let snapshot = row.view(false);
    tauri::async_runtime::spawn(async move {
        let (_lease, _worker) = (lease, worker);
        let result = prepare(&service, &data, &row.input, &row.id, &run).await;
        // Once the manager claims the task it writes its own terminal receipt,
        // even if the desktop closes before the IPC reply is delivered.
        if let Err(message) = result {
            let _ = run.finish(&Err(message));
        }
    });
    Ok(snapshot)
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
