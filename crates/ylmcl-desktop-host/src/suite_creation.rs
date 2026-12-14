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
    let detached = match ask(&data, json!({"op":"creationProtocol","describe":true})).await {
        Ok(reply) if reply == json!(1) => false,
        Ok(reply) if reply["version"] == 1 && reply["detachedAdmission"] == true => true,
        _ => {
            return Err("无法确认套件支持可控建服。请核对套件版本与管理器连接，未开始创建。".into())
        }
    };
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let journal = Journal::new(&data.join("server-suite"));
        let (run, worker, row) = journal.start(&id, input, attempt)?;
        let snapshot = row.view(false);
        // No view-owned await between admission and passing on both leases.
        runtime.spawn(async move {
            let (_lease, _worker) = (lease, worker);
            let result = prepare(&service, &data, &row.input, &row.id, &run, detached).await;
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
    detached: bool,
) -> Result<Value, String> {
    if run.attempt() > 1
        && ask(data, json!({"op":"publishedCreation","requestId":id})).await? == true
    {
        run.enter(Phase::Handoff).await?;
        return handoff(
            data,
            json!({"op":"createManaged","creationAttempt":run.attempt(),"requestId":id,"recoverOnly":true}),
            detached,
        )
        .await;
    }
    let monitor = run.monitor();
    let mut next = if let Some(p) = input.get("pack") {
        let choice = serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        let pack = tokio::select! {
            biased; _=monitor.token.wait()=>return Err("已停止读取整合包来源".into()),
            result=service.server_pack_download(choice)=>result.map_err(|e|e.to_string())?
        };
        let mut request = json!({"op":"createPack","pack":pack,"version":pack.version});
        if pack.source == ylmcl_contract::ResourceSource::Modrinth {
            request["clientPackIds"] = json!(
                service
                    .server_pack_donors_for(Some(pack.sha1.to_ascii_lowercase()))
                    .await
            );
        }
        request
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
    handoff(data, next, detached).await
}

async fn handoff(data: &Path, mut request: Value, detached: bool) -> Result<Value, String> {
    if detached {
        request["ackAfterAdmission"] = json!(true);
    }
    let response = ask(data, request).await?;
    if detached && response["admitted"] != true {
        return Err("服主管理器未确认接管。请刷新建服任务。".into());
    }
    Ok(response)
}

#[cfg(all(test, windows))]
mod signed_qa {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fs;

    #[test]
    #[ignore = "requires a locally QA-signed suite, JDK 17 and Mojang network access"]
    fn admit_official_download_qa_without_recording_eula_acceptance() {
        let scratch = PathBuf::from(std::env::var_os("YLMCL_CREATION_QA_ROOT").unwrap());
        let package = PathBuf::from(std::env::var_os("YLMCL_CREATION_QA_SUITE").unwrap());
        let java =
            PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap()).join("bin/java.exe");
        assert!(java.is_file());
        let fixture = tempfile::tempdir_in(&scratch).unwrap();
        let profile = fixture.path().join("profile");
        suite_install::install(&profile, &package).unwrap();
        let id = format!(
            "{:x}",
            Sha256::digest(fixture.path().to_string_lossy().as_bytes())
        );
        let id = &id[..32];
        let journal = Journal::new(&profile.join("server-suite"));
        let (run, lease, _) = journal.start(id, Some(json!({
            "kind":"Vanilla","version":"1.20.1","title":"隔离建服下载核对","acceptEula":false
        })), None).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(run.enter(Phase::Handoff)).unwrap();
        let prepared =
            crate::suite::request(&profile, json!({"op":"creationProtocol","describe":true}))
                .unwrap();
        assert_eq!(prepared["detachedAdmission"], true);
        let ack = crate::suite::request(
            &profile,
            json!({
                "op":"createManaged","kind":"Vanilla","version":"1.20.1","java":java,
                "acceptEula":false,"requestId":id,"creationAttempt":1,"ackAfterAdmission":true
            }),
        )
        .unwrap();
        assert_eq!(ack["admitted"], true);
        drop(lease);
        let m = json!({"profile":profile,"job":id,"acceptEula":false});
        fs::write(
            scratch.join("download-fixture.json"),
            serde_json::to_vec_pretty(&m).unwrap(),
        )
        .unwrap();
        println!("QA_DOWNLOAD_FIXTURE={m}");
        let _ = fixture.keep();
    }

    #[test]
    #[ignore = "requires a Windows QA package matching the build's test trust key"]
    fn prepare_creation_recovery_qa() {
        let scratch = std::env::var_os("YLMCL_CREATION_QA_ROOT").unwrap();
        let package = std::env::var_os("YLMCL_CREATION_QA_SUITE").unwrap();
        let temp = tempfile::tempdir_in(scratch).unwrap();
        let profile = temp.path().join("profile");
        suite_install::install(&profile, Path::new(&package)).unwrap();
        let suite = profile.join("server-suite");
        let journal = Journal::new(&suite);
        let id = "15151515151545158515151515151515";
        let (run, owner, _) = journal
            .start(
                id,
                Some(json!({"kind":"Vanilla","version":"1.20.1","title":"隔离建服恢复验证"})),
                None,
            )
            .unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(run.enter(Phase::Publish))
            .unwrap();
        let dest = suite.join("instances").join(format!("server-{id}"));
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("server.jar"), "non-executable recovery fixture").unwrap();
        fs::write(dest.join("eula.txt"), "eula=false\n").unwrap();
        ylmcl_storage::write_atomic_blocking(
            dest.join(".ylmcl-server.json"),
            &serde_json::to_vec(&json!({
                "name":"隔离建服恢复验证","version":"1.20.1","kind":"Vanilla",
                "creation_job":id,"target":{"Jar":"server.jar"},
                "java":temp.path().join("never-launch.exe")
            }))
            .unwrap(),
        )
        .unwrap();
        // Leave the durable row as the last writer saw it: the next real
        // query discovers the expired owner and offers recovery.
        drop(owner);
        let canonical = dest.canonicalize().unwrap();
        let owner_id = hex::encode(Sha256::digest(canonical.to_string_lossy().to_lowercase()));
        let commit_gate = suite
            .join("data/servers")
            .join(owner_id)
            .join("directory-id.lease");
        println!("QA_ROOT={}", temp.path().display());
        println!("QA_REGISTER_GATE={}", commit_gate.display());
        let _ = temp.keep();
    }
}
