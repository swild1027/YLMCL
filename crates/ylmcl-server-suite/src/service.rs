use crate::build_task::Build;
use crate::preferences::Preferences;
use crate::{
    backup, creation, inspect, maintenance, modpacks, plugins, registry, runtime::Runtime,
};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use ylmcl_storage::lease::FileLease;

#[cfg(test)]
#[path = "client_join_tests.rs"]
mod client_join_tests;
#[cfg(test)]
#[path = "detach_tests.rs"]
mod detach_tests;
#[cfg(test)]
#[path = "promotion_tests.rs"]
mod promotion_tests;
#[cfg(test)]
#[path = "registry_lookup_tests.rs"]
mod registry_lookup_tests;
#[cfg(test)]
#[path = "workbench_pref_tests.rs"]
mod workbench_pref_tests;
#[cfg(test)]
#[path = "world_check_tests.rs"]
mod world_check_tests;
use ylmcl_suite_ipc::creation::{Journal, Phase};

pub struct Service {
    data: PathBuf,
    registry: Mutex<()>,
    routes: registry::Lookup,
    disk: tokio::sync::Semaphore,
    // Serializes plan changes and the start of execution. Keep an in-process
    // claim while maintenance runs, without putting slow work under this lock.
    schedule: Mutex<HashSet<String>>,
    pub(crate) plan_changed: tokio::sync::Notify,
    servers: Mutex<HashMap<String, Arc<Mutex<Server>>>>,
}
#[derive(Default)]
struct Server {
    runtime: Runtime,
    lease: Option<FileLease>,
}

pub(crate) fn field<'a>(req: &'a Value, key: &str) -> Result<&'a str, String> {
    req[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("缺少参数 {key}"))
}
fn path(req: &Value, key: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(field(req, key)?);
    if !p.is_absolute() {
        return Err(format!("{key} 需要绝对路径"));
    }
    Ok(p)
}
fn journal(dir: &Path, entry: &Value) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(dir.join("history.jsonl"))
        .map_err(|e| e.to_string())?;
    let _guard =
        FileLease::acquire_exclusive(&dir.join("history.lease")).map_err(|e| e.to_string())?;
    writeln!(file, "{entry}")
        .and_then(|_| file.sync_data())
        .map_err(|e| e.to_string())
}
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn read_history(dir: &Path) -> Result<Value, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = match fs::File::open(dir.join("history.jsonl")) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(json!([])),
        Err(e) => return Err(e.to_string()),
    };
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(131072)))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    Ok(Value::Array(
        bytes
            .rsplit(|b| *b == b'\n')
            .filter_map(|l| serde_json::from_slice(l).ok())
            .take(200)
            .collect(),
    ))
}
fn world_locks(root: &Path) -> Result<Vec<fs::File>, String> {
    let mut guards = Vec::new();
    let facts = inspect::inspect(root)?;
    for world in facts["worlds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        inspect::plain(&root.join(world))?;
        let lock = root.join(world).join("session.lock");
        if fs::symlink_metadata(&lock).is_ok() {
            inspect::plain(&lock)?;
        }
        let existing_world = root.join(world).join("level.dat").is_file();
        match fs::File::options()
            .read(true)
            .write(true)
            .create(existing_world)
            .truncate(false)
            .open(lock)
        {
            Ok(f) => {
                f.try_lock()
                    .map_err(|_| format!("世界 {world} 正在使用中"))?;
                guards.push(f);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(guards)
}
impl Service {
    pub fn new(data: PathBuf) -> Self {
        Self {
            routes: registry::Lookup::new(&data),
            data,
            registry: Mutex::new(()),
            disk: tokio::sync::Semaphore::new(2),
            schedule: Mutex::new(HashSet::new()),
            plan_changed: tokio::sync::Notify::new(),
            servers: Mutex::new(HashMap::new()),
        }
    }
    pub fn poll_plans(&self) -> Result<Option<u64>, String> {
        let mut next_due: Option<u64> = None;
        for row in registry::instances(&self.data)?.as_array().unwrap() {
            let id = field(row, "id")?;
            let dir = self.data.join("servers").join(id);
            let file = dir.join("schedule.json");
            let (plan, due) = {
                let mut executing = self.schedule.lock().map_err(|e| e.to_string())?;
                let plan = read_optional(&file)?;
                if plan["state"] != "waiting" || executing.contains(id) {
                    continue;
                }
                let due = plan["at"].as_u64().ok_or("无效维护日期")?;
                if due > now() {
                    next_due = Some(next_due.map_or(due, |other| other.min(due)));
                    continue;
                }
                executing.insert(id.to_owned());
                (plan, due)
            };
            let request = plan["request"].clone();
            let result = if now().saturating_sub(due) > 300 {
                Err("已错过执行窗口，请重新安排".to_owned())
            } else {
                self.dispatch(request.clone())
            };
            let mut executing = self.schedule.lock().map_err(|e| e.to_string())?;
            executing.remove(id);
            if result.as_ref().err().is_some_and(|e| e == DISK_BUSY) {
                let retry = now().saturating_add(5);
                next_due = Some(next_due.map_or(retry, |other| other.min(retry)));
                continue;
            }
            if read_optional(&file)? == plan {
                let state = if result.is_ok() { "done" } else { "failed" };
                let error = result.err();
                store(
                    &file,
                    &json!({"at":due,"state":state,"error":error,"request":request}),
                )?;
                journal(
                    &dir,
                    &json!({"time":now(),"op":"schedule","success":state=="done","error":error}),
                )?;
            }
        }
        Ok(next_due)
    }
    pub fn idle(&self) -> bool {
        self.servers.lock().is_ok_and(|map| {
            map.values().all(|s| {
                s.try_lock().is_ok_and(|mut v| {
                    matches!(
                        v.runtime.status()["state"].as_str(),
                        Some("stopped" | "failed")
                    )
                })
            })
        })
    }
    pub fn can_retire(&self) -> Result<(), String> {
        if !self.idle() {
            return Err("还有服务器在运行。请保存并停服后再试。".into());
        }
        let build_queue = Journal::new(self.data.parent().ok_or("缺少套件目录")?);
        if build_queue.list()?.iter().any(|row| row.status.live()) {
            return Err("还有建服任务在处理。请在建服任务结束或停止后再试。".into());
        }
        for row in registry::instances(&self.data)?.as_array().unwrap() {
            let id = field(row, "id")?;
            let file = self.data.join("servers").join(id).join("schedule.json");
            if read_optional(&file)?["state"] == "waiting" {
                return Err(format!(
                    "「{}」有待执行的维护计划。请在插件与维护中取消计划后再试。",
                    field(row, "name")?
                ));
            }
        }
        Ok(())
    }
    async fn install_server(&self, req: &Value, build: &Build) -> Result<Value, String> {
        let request_id = field(req, "requestId")?;
        if request_id.len() != 32 || !request_id.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("创建任务编号无效".into());
        }
        let parent = self
            .data
            .parent()
            .ok_or("缺少服务端保存位置")?
            .join("instances");
        fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
        inspect::plain(&parent)?;
        let dest = parent.join(format!("server-{request_id}"));
        let _lease = FileLease::try_acquire(&parent.join(format!(".{request_id}.lease")), false)
            .map_err(|e| e.to_string())?
            .ok_or("同一个服务端正在创建")?;
        if !dest.exists() {
            if req["recoverOnly"] == true {
                return Err("已保存的目录不再存在，请重试创建。".into());
            }
            let java = path(req, "java")?;
            let dest = registry::new_destination(&self.data, &dest)?;
            let accept = req["acceptEula"] == true;
            if req["op"] == "createPack" {
                let pack =
                    serde_json::from_value(req["pack"].clone()).map_err(|e| e.to_string())?;
                let clients = if build.id().is_some() {
                    modpacks::client_roots(&self.data, &req["clientPackIds"])
                } else {
                    Vec::new()
                };
                modpacks::install(build, &dest, pack, java, accept, clients).await?;
            } else {
                let kind = field(req, "kind")?;
                let version = field(req, "version")?;
                let stage = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
                let jar = creation::core(build, stage.path(), kind, version).await?;
                let name = format!(
                    "{} {version}",
                    if kind == "Vanilla" { "原版" } else { kind }
                );
                let mut launch =
                    modpacks::plain_launch(name, version.into(), kind.into(), java, jar.into());
                launch.creation_job = build.id().map(str::to_owned);
                build.phase(Phase::Publish).await?;
                modpacks::finish(stage.path(), &dest, launch, accept)?;
            }
        } else {
            let launch = modpacks::launch(&dest)?.ok_or("自动分配的目录已被占用")?;
            if build.id().is_some() && launch.creation_job.as_deref() != build.id() {
                return Err("已有目录不属于这项建服任务，未接入或改写。".into());
            }
            build.phase(Phase::Publish).await?;
        }
        let _lock = self.registry.lock().map_err(|e| e.to_string())?;
        registry::register(&self.data, &dest)
    }
    pub async fn call(self: &Arc<Self>, req: Value) -> Result<Value, String> {
        if req["protocol"] != 1 {
            return Err("套件协议版本不匹配".into());
        }
        if matches!(
            req["op"].as_str(),
            Some(
                "panelDiscover"
                    | "panelConnect"
                    | "panelStatus"
                    | "panelLog"
                    | "panelPower"
                    | "panelBackupReceipt"
                    | "panelBackupList"
                    | "panelCreateBackup"
                    | "panelForget"
                    | "panelConfig"
                    | "panelSaveConfig"
            )
        ) {
            return crate::panel::dispatch(&self.data, &req).await;
        }
        if req["op"] == "publishedCreation" {
            let id = field(&req, "requestId")?;
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("无效建服编号".into());
            }
            let dest = self
                .data
                .parent()
                .ok_or("缺少套件目录")?
                .join("instances")
                .join(format!("server-{id}"));
            if !dest.try_exists().map_err(|e| e.to_string())? {
                return Ok(Value::Null);
            }
            inspect::plain(&dest)?;
            if modpacks::launch(&dest)?
                .and_then(|l| l.creation_job)
                .as_deref()
                != Some(id)
            {
                return Err("目录属于其他来源，未改动。".into());
            }
            return Ok(json!(true));
        }
        if req["op"] == "creationProtocol" {
            return Ok(if req["describe"] == true {
                json!({"version":1,"detachedAdmission":true})
            } else {
                json!(1)
            });
        }
        if req["op"] == "paperVersions" {
            return creation::paper_versions().await;
        }
        if req["op"] == "createManaged" || req["op"] == "createPack" {
            let acknowledge = req["ackAfterAdmission"] == true;
            let tracked = if let Some(attempt) = req["creationAttempt"].as_u64() {
                let journal = Journal::new(self.data.parent().ok_or("缺少套件目录")?);
                Some(journal.attach(field(&req, "requestId")?, attempt)?)
            } else {
                None
            };
            if acknowledge {
                let Some(tracked) = tracked else {
                    return Err("缺少可接管的建服任务".into());
                };
                let service = self.clone();
                tokio::spawn(async move {
                    // Admission already moved the worker lease to this task.
                    // The journal, not a long-lived RPC, carries its result.
                    let _ = service.finish_install(&req, Some(tracked)).await;
                });
                return Ok(json!({"admitted":true}));
            }
            return self.finish_install(&req, tracked).await;
        }
        if req["op"] == "create" {
            let dest = registry::new_destination(&self.data, &path(&req, "root")?)?;
            creation::create(
                &dest,
                field(&req, "kind")?,
                field(&req, "version")?,
                req["acceptEula"] == true,
            )
            .await?;
            let _lock = self.registry.lock().map_err(|e| e.to_string())?;
            return registry::register(&self.data, &dest);
        }
        let svc = self.clone();
        tokio::task::spawn_blocking(move || {
            if matches!(
                req["op"].as_str(),
                Some("createWorldPoint" | "createOnlinePoint")
            ) {
                let id = field(&req, "id")?;
                svc.routes.resolve(id)?;
                let dir = svc.data.join("servers").join(id);
                return crate::worldpoints::activity::track(&dir, &req, || {
                    svc.dispatch(req.clone())
                });
            }
            svc.dispatch(req)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn finish_install(
        &self,
        req: &Value,
        tracked: Option<(ylmcl_suite_ipc::creation::Run, FileLease)>,
    ) -> Result<Value, String> {
        let monitor = tracked.as_ref().map(|(run, _)| run.monitor());
        let result = async {
            let build = Build::new(
                tracked.as_ref().map(|(run, _)| run.clone()),
                monitor
                    .as_ref()
                    .map(|m| m.token.clone())
                    .unwrap_or_default(),
            )?;
            self.install_server(req, &build).await
        }
        .await;
        if let Some((run, _lease)) = tracked {
            run.finish(&result).map_err(|e| {
                ylmcl_storage::diagnostic!("无法保存建服任务 {} 的结果：{e}", run.id());
                e
            })?;
        }
        result
    }
    // The caller holds the registry writer lock; the original JVM remains independently available.
    fn trial(&self, dir: &Path, req: &Value) -> Result<Value, String> {
        let id = field(req, "id")?;
        let token = field(req, "requestId")?;
        let backup_id = field(req, "backupId")?;
        let wanted = if req.get("destination").is_some() {
            path(req, "destination")?
        } else {
            let parent = self.data.parent().ok_or("缺少副本目录")?.join("trials");
            fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
            parent.join(format!("试恢复-{token}"))
        };
        let dest = registry::new_destination(&self.data, &wanted)?;
        let port = match req.get("port") {
            None => 0,
            Some(v) => v
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or("测试端口无效")?,
        };
        let probe = std::net::TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("端口无法使用：{e}"))?;
        let port = probe.local_addr().map_err(|e| e.to_string())?.port();
        for row in registry::instances(&self.data)?.as_array().unwrap() {
            if let Some(path) = row["root"].as_str() {
                if inspect::inspect(Path::new(path)).is_ok_and(|facts| facts["port"] == port) {
                    return Err("测试服需要独立端口".into());
                }
            }
        }
        backup::restore(&dir.join("backups"), backup_id, &dest, Some(port))?;
        let clone_dir = self
            .data
            .join("servers")
            .join(registry::id_for_root(&self.data, &dest)?);
        fs::create_dir_all(&clone_dir).map_err(|e| e.to_string())?;
        store(
            &clone_dir.join("clone.json"),
            &json!({"source":id,"backupId":backup_id,"port":port,"preparedAt":now()}),
        )?;
        let mut prefs = Preferences::load(dir)?;
        prefs.save(&clone_dir)?;
        // Snapshot current operator intent, not a historical property of the backup.
        let rules = crate::player_checks::saved_rules(id, dir);
        if let Ok(Some(mut copy)) = rules {
            copy["serverId"] = json!(clone_dir
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("副本编号无效")?);
            store(&clone_dir.join("server-requirements.json"), &copy)?;
        }
        let row = registry::register(&self.data, &dest)?;
        Ok(row)
    }
    fn dispatch(&self, req: Value) -> Result<Value, String> {
        let op = field(&req, "op")?;
        match op {
            "hello" => {
                return Ok(
                    json!({"protocol":1,"version":env!("CARGO_PKG_VERSION"),"platform":"windows-x64"}),
                )
            }
            "inspect" => return registry::inspect_for_registration(&path(&req, "root")?),
            "list" => {
                let mut rows = registry::instances(&self.data)?;
                rows.as_array_mut()
                    .ok_or("本机实例索引无效")?
                    .extend(crate::panel::list(&self.data)?);
                return Ok(rows);
            }
            "register" => {
                let _lock = self.registry.lock().map_err(|e| e.to_string())?;
                let expected = req
                    .get("registrationProof")
                    .map(|v| v.as_str().ok_or("请重新识别服务端目录。"))
                    .transpose()?;
                return registry::register_reviewed(&self.data, &path(&req, "root")?, expected);
            }
            _ => (),
        }
        let id = field(&req, "id")?;
        let root = self.routes.resolve(id)?;
        let dir = self.data.join("servers").join(id);
        let vault = dir.join("backups");
        let draft = dir.join("maintenance");
        #[cfg(feature = "forge-capture-preview")]
        if matches!(op, "forgeCaptureSession" | "ingestForgePoint") {
            let _scope = FileLease::try_acquire(&dir.join("registration.lease"), true)
                .map_err(|e| e.to_string())?
                .ok_or("这台服正在解除管理")?;
            self.routes.recheck(id, &root)?;
            if op == "forgeCaptureSession" {
                return Ok(json!({"session":crate::worldpoints::forge_preview::session(&dir)?}));
            }
            let _disk = self.disk.try_acquire().map_err(|_| DISK_BUSY)?;
            return crate::worldpoints::forge_preview::ingest(&dir, &root, &req);
        }
        // Published snapshots and receipts have atomic, immutable or replace-on-write contents.
        // Reading these must not queue behind a world copy or the JVM restart wait.
        let _disk = if matches!(
            op,
            "verifyBackup"
                | "extensionEnvironment"
                | "createOnlinePoint"
                | "applyWorldPoint"
                | "createWorldPoint"
                | "restoreWorldPoint"
                | "exportWorldHistory"
                | "compactWorldPoints"
                | "saveBackupFile"
                | "saveWorldCard"
                | "checkWorldCard"
                | "restore"
                | "clone"
                | "exportMaterials"
                | "saveMaterial"
                | "backup"
                | "maintain"
                | "restoreScoped"
        ) {
            Some(self.disk.try_acquire().map_err(|_| DISK_BUSY)?)
        } else {
            None
        };
        if matches!(
            op,
            "exportWorldHistory"
                | "worldHistoryRecoveryKeys"
                | "addWorldHistoryRecoveryKey"
                | "removeWorldHistoryRecoveryKey"
        ) {
            // Never give this secret-bearing request to the durable receipt
            // mechanism, which serializes the entire incoming request.
            let _scope = FileLease::try_acquire(&dir.join("registration.lease"), true)
                .map_err(|e| e.to_string())?
                .ok_or("这台服正在解除管理")?;
            self.routes.recheck(id, &root)?;
            match op {
                "worldHistoryRecoveryKeys" => return crate::worldpoints::recovery_keys(&dir),
                "addWorldHistoryRecoveryKey" => {
                    return crate::worldpoints::add_recovery_key(&dir, field(&req, "password")?);
                }
                "removeWorldHistoryRecoveryKey" => {
                    return crate::worldpoints::remove_recovery_key(&dir, field(&req, "key")?);
                }
                _ => {}
            }
            let dest = {
                let _registry = self.registry.lock().map_err(|e| e.to_string())?;
                registry::new_destination(&self.data, &path(&req, "destination")?)?
            };
            return crate::worldpoints::export_history(&dir, &dest, field(&req, "password")?);
        }
        if op == "setOnlinePoints" && req["enabled"].as_bool() == Some(false) {
            let _scope = FileLease::try_acquire(&dir.join("registration.lease"), true)
                .map_err(|e| e.to_string())?
                .ok_or("这台服正在解除管理")?;
            self.routes.recheck(id, &root)?;
            // Closing admission needs neither the JVM nor the live world.
            return with_receipt(&dir, &req, || {
                crate::worldpoints::online::configure(&dir, &root, false)
            });
        }
        if matches!(
            op,
            "restore"
                | "clone"
                | "exportMaterials"
                | "saveMaterial"
                | "saveBackupFile"
                | "restoreWorldPoint"
                | "forgetWorldPoint"
                | "compactWorldPoints"
        ) {
            let _scope = FileLease::try_acquire(&dir.join("registration.lease"), true)
                .map_err(|e| e.to_string())?
                .ok_or("这台服正在解除管理")?;
            self.routes.recheck(id, &root)?;
            return with_receipt(&dir, &req, || {
                if op == "forgetWorldPoint" {
                    return crate::worldpoints::forget(&dir, &req);
                }
                if op == "compactWorldPoints" {
                    return crate::worldpoints::compact(&dir);
                }
                if op == "saveMaterial" {
                    return crate::inventory::add_material(&dir, &req);
                }
                let _registry = self.registry.lock().map_err(|e| e.to_string())?;
                if op == "clone" {
                    return self.trial(&dir, &req);
                }
                let dest = registry::new_destination(&self.data, &path(&req, "destination")?)?;
                if op == "restoreWorldPoint" {
                    return crate::worldpoints::restore(&dir, &req, &dest);
                }
                if op == "saveBackupFile" {
                    return crate::inventory::save_file(&dir, &req, &dest);
                }
                if op == "exportMaterials" {
                    crate::inventory::export(&dir, &req, &dest)
                } else {
                    backup::restore(&vault, field(&req, "backupId")?, &dest, None)
                }
            });
        }
        match op {
            "pointActivity" => return crate::worldpoints::activity::read(&dir),
            "extensionEnvironment" => {
                let _guard = registry::guard(&self.data, id, &root)?;
                return crate::environment::observe(&root);
            }
            "extensionInventory" => {
                let _guard = registry::guard(&self.data, id, &root)?;
                return crate::extension_inventory::inventory(&root, Some(&dir.join("cache/jars")));
            }
            "worldPoints" => return crate::worldpoints::list(&dir),
            "worldPointRestoreOptions" => {
                let _guard = registry::guard(&self.data, id, &root)?;
                return crate::worldpoints::restore_options(&dir, &root, &req);
            }
            "worldPointAssetSettings" => {
                let _guard = registry::guard(&self.data, id, &root)?;
                return crate::worldpoints::current_asset_settings(&root);
            }
            "backups" => return backup::list(&vault),
            "latestBackup" => return backup::latest(&vault),
            "pendingSummary" => {
                return Ok(json!({"count":maintenance::pending(&draft)?.as_array().unwrap().len()}))
            }
            "maintenanceRecord" => return crate::duty::read_record(&dir, req["recordId"].as_str()),
            "previewBackupFile" => return crate::inventory::preview_file(&dir, &req),
            "backupInventory" => return crate::inventory::page(&dir, &req),
            "verifyBackup" => return crate::inventory::verify(&dir, &req),
            "worldCards" => return crate::player_checks::list(&dir),
            "serverRequirements" => return crate::player_checks::requirements(&dir),
            "notebook" => return crate::notebook::list(&dir, &req),
            "bookmarkPhoto" => return crate::notebook::photo(&dir, &req),
            _ => (),
        }
        let server = self
            .servers
            .lock()
            .map_err(|e| e.to_string())?
            .entry(id.to_owned())
            .or_default()
            .clone();
        let mut server = server.lock().map_err(|e| e.to_string())?;
        self.routes.recheck(id, &root)?;
        let _directory = if matches!(
            op,
            "start"
                | "setOnlinePoints"
                | "discardOnlinePoint"
                | "createOnlinePoint"
                | "applyWorldPoint"
                | "createWorldPoint"
                | "maintain"
                | "schedule"
                | "backup"
                | "restoreScoped"
                | "promote"
                | "config"
                | "stageConfig"
                | "toggleExtension"
                | "stageLocalExtension"
                | "stageCatalogFile"
                | "stageHangarFile"
                | "stage"
                | "disable"
                | "loadTemplate"
                | "details"
                | "plugins"
                | "previewMaintenance"
                | "permissions"
                | "confirmWorldCheck"
                | "clientJoinTarget"
                | "clientReview"
        ) {
            Some(registry::guard(&self.data, id, &root)?)
        } else {
            None
        };
        let cursor = (op == "status").then(|| req.get("logCursor")).flatten();
        let status = server.runtime.observe(cursor);
        let stopped = matches!(status["state"].as_str(), Some("stopped" | "failed"));
        if stopped {
            server.runtime.remember_run(&dir);
            server.lease = None
        }
        match op {
            "createWorldPoint" => {
                if !stopped {
                    return Err("请先保存并停服，再创建世界回退点。".into());
                }
                let _registration = FileLease::try_acquire(&dir.join("registration.lease"), true)
                    .map_err(|e| e.to_string())?
                    .ok_or("这台服正在解除管理")?;
                return with_receipt(&dir, &req, || {
                    let _lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                        .map_err(|e| e.to_string())?
                        .ok_or("其他管理进程正在使用此服务端")?;
                    let _worlds = world_locks(&root)?;
                    crate::rollback::recover(&root, &dir)?;
                    drop(server);
                    crate::worldpoints::capture(&dir, &root, &req)
                });
            }
            "onlinePointMode" => {
                return crate::worldpoints::online::mode(
                    &dir,
                    &root,
                    server.runtime.capture_generation,
                    &status["state"],
                )
            }
            "createOnlinePoint" => {
                let active = server.runtime.capture_generation;
                let _scope = FileLease::try_acquire(&dir.join("registration.lease"), true)
                    .map_err(|e| e.to_string())?
                    .ok_or("这台服正在解除管理")?;
                drop(server);
                return crate::worldpoints::online::take(
                    &dir,
                    &root,
                    &req,
                    active,
                    status["state"] == "running",
                );
            }
            "checkWorldCard" => {
                if !stopped {
                    return Err("请先正常停下试恢复副本。".into());
                }
                let _directory = registry::guard(&self.data, id, &root)?;
                let _lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                    .map_err(|e| e.to_string())?
                    .ok_or("副本仍在运行")?;
                let _worlds = world_locks(&root)?;
                return crate::player_checks::compare(&self.data, &dir, &root, &req);
            }
            "previewMaintenance" => {
                let mut report = crate::duty::preview(&root, &dir, &req)?;
                report["observedRun"] =
                    json!({"stopped":stopped,"generation":status["generation"]});
                return Ok(report);
            }
            "permissions" => {
                let probe = server.runtime.permission_query(&root, &req, &status)?;
                drop(server);
                return Ok(probe.finish(id));
            }
            "runEvidence" => return crate::duty::run_evidence(&dir),
            "clientJoinTarget" | "clientReview" => {
                let client = field(&req, "client")?;
                if !Preferences::load(&dir)?
                    .clients
                    .iter()
                    .any(|id| id == client)
                {
                    return Err("此客户端已不再关联这台服务器。".into());
                }
                if op == "clientReview" {
                    return Ok(crate::player_checks::client_review(id, &dir));
                }
                let generation = field(&req, "generation")?;
                if status["state"] != "running" || status["generation"] != generation {
                    return Err("这次服务端运行已结束或已变化，请重新选择连接。".into());
                }
                let port = status["localPort"]
                    .as_u64()
                    .ok_or("无法确认本次启动的本机端口。")?;
                if port == 0 || port > u64::from(u16::MAX) || req["port"].as_u64() != Some(port) {
                    return Err(format!(
                        "实际启动端口为 {port}，与刚才看到的端口不同；请先核对服务器设置。"
                    ));
                }
                #[cfg(windows)]
                crate::local_join::confirm(
                    status["pid"].as_u64().ok_or("缺少本次进程信息")? as u32,
                    port as u16,
                )?;
                let mut endpoint = json!({"port":port,"version":status["runIdentity"]["version"],"generation":generation});
                if req["review"] == true {
                    endpoint["review"] = crate::player_checks::client_review(id, &dir);
                }
                return Ok(endpoint);
            }
            "trialCopies" => return crate::duty::copies(&self.data, id, field(&req, "backupId")?),
            "linkedTarget" => return crate::notebook::target(&dir, &root, &req["target"]),
            "scheduleInfo" => return read_optional(&dir.join("schedule.json")),
            "schedule" | "cancelSchedule" => {
                let save = || {
                    let executing = self.schedule.lock().map_err(|e| e.to_string())?;
                    if executing.contains(id) {
                        return Err("预约正在执行，请查看执行结果".into());
                    }
                    let file = dir.join("schedule.json");
                    let old = read_optional(&file)?;
                    if op == "cancelSchedule" {
                        let request = crate::duty::key(field(&req, "scheduledRequest")?)?;
                        if old.is_null() {
                            return Err("没有可取消的预约，请刷新状态".into());
                        }
                        if old["request"]["requestId"].as_str() != Some(request) {
                            return Err("预约已更换，请刷新后再取消".into());
                        }
                        if old["state"] != "waiting" {
                            return Err("预约已不再等待执行，请查看结果".into());
                        }
                        let at = old["at"]
                            .as_u64()
                            .ok_or("无法确认预约执行时间，请刷新状态")?;
                        if at <= now() {
                            return Err("计划已到执行时间，请查看结果".into());
                        }
                        store(&file, &Value::Null)?;
                        self.plan_changed.notify_one();
                        return Ok(Value::Null);
                    }
                    if old["state"] == "waiting" && old["at"].as_u64().is_some_and(|at| at <= now())
                    {
                        return Err("计划已到执行时间，请查看结果".into());
                    }
                    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let at = req["at"]
                        .as_u64()
                        .filter(|t| *t > now())
                        .ok_or("请选择未来的执行时间")?;
                    let java = path(&req, "java")?;
                    let jar = field(&req, "jar")?;
                    let revision = field(&req, "revision")?;
                    if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                        return Err("请先确认副本外部服务已隔离".into());
                    }
                    let token = field(&req, "requestId")?;
                    if token.len() > 80
                        || !token.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
                    {
                        return Err("无效操作编号".into());
                    }
                    use sha2::{Digest, Sha256};
                    let job = hex::encode(Sha256::digest(format!("schedule/{token}")));
                    let request = json!({"id":id,"op":"maintain","protocol":1,"requestId":job,"java":java,"jar":jar,"revision":revision,"reviewedExternal":req["reviewedExternal"]});
                    let mut request = request;
                    request["settingsToken"] =
                        crate::duty::preview(&root, &dir, &request)?["settingsToken"].clone();
                    if req.get("settingsToken").is_some()
                        && req["settingsToken"] != request["settingsToken"]
                    {
                        return Err("启动设置在预览后已改变".into());
                    }
                    let plan = json!({"at":at,"state":"waiting","request":request});
                    store(&file, &plan)?;
                    self.plan_changed.notify_one();
                    Ok(plan)
                };
                return if op == "schedule" {
                    with_receipt(&dir, &req, save)
                } else {
                    save()
                };
            }
            "confirmWorldCheck" => {
                let generation = crate::duty::key(field(&req, "generation")?)?;
                let record = crate::duty::run_evidence(&dir)?;
                if !dir.join("clone.json").is_file()
                    || record["generation"] != generation
                    || record["readyAt"].as_u64().is_none()
                {
                    return Err("请选择这份副本已就绪的实际运行记录".into());
                }
                let note = crate::notebook::text(&req, "note", 300)?;
                let prior = &record["checkedInGame"];
                if req["expectUnchecked"] == true && !prior.is_null() {
                    return if prior["note"] == note {
                        Ok(prior.clone())
                    } else {
                        Err("这次运行已有人工核对记录，已保留原记录。".into())
                    };
                }
                let result = json!({"time":now(),"note":note});
                store(
                    &dir.join("output")
                        .join(format!("{generation}-checked.json")),
                    &result,
                )?;
                return Ok(result);
            }
            "lineage" => return read_optional(&dir.join("clone.json")),
            "templates" => {
                return Ok(json!(maintenance::templates(&draft)?
                    .as_object()
                    .ok_or("模板记录损坏")?
                    .keys()
                    .collect::<Vec<_>>()))
            }
            "saveTemplate" => return maintenance::save_template(&draft, field(&req, "name")?),
            "loadTemplate" => {
                return maintenance::load_template(&root, &draft, field(&req, "name")?)
            }
            "diagnose" => return server.runtime.diagnose(&dir),
            "handoff" | "previewHandoff" => {
                let facts = inspect::inspect(&root)?;
                let rows = plugins::list(&root)?;
                let notes = read_history(&dir)?;
                let mut report = format!(
                    "{} · 服主交接\n核心 {}\n端口 {}\n世界 {}\n\n安装的插件\n",
                    facts["name"], facts["kind"], facts["port"], facts["worlds"]
                );
                for p in rows.as_array().unwrap() {
                    report.push_str(&format!("{} {} ({})\n", p["name"], p["version"], p["file"]));
                }
                let backups = backup::list(&vault)?;
                report.push_str(&format!(
                    "\n备份 {} 份\n",
                    backups.as_array().unwrap().len()
                ));
                for h in notes.as_array().unwrap() {
                    report.push_str(&format!(
                        "{}　{}　{}\n",
                        h["time"],
                        h["op"],
                        h["text"].as_str().or(h["error"].as_str()).unwrap_or("")
                    ));
                }
                let mut offset = 0;
                loop {
                    let todos =
                        crate::notebook::list(&dir, &json!({"section":"todos","offset":offset}))?;
                    for task in todos["items"].as_array().unwrap() {
                        report.push_str(&format!(
                            "{}　{}　{}\n",
                            if task["completedAt"].is_null() {
                                "待办"
                            } else {
                                "已完成"
                            },
                            task["title"].as_str().unwrap_or(""),
                            task["result"].as_str().unwrap_or("")
                        ));
                    }
                    if report.len() > 48000 {
                        report.truncate(
                            report
                                .char_indices()
                                .take_while(|(n, _)| *n < 47000)
                                .last()
                                .map_or(0, |(n, _)| n),
                        );
                        report.push_str("\n其余条目见本机服务日志。\n");
                        break;
                    }
                    match todos["next"].as_u64() {
                        Some(next) => offset = next,
                        None => break,
                    }
                }
                if op == "previewHandoff" {
                    return Ok(json!(report));
                }
                let dest = registry::new_destination(&self.data, &path(&req, "destination")?)?;
                if dest.extension().and_then(|s| s.to_str()) != Some("txt") {
                    return Err("请使用新的 .txt 文件".into());
                }
                let report = req["text"].as_str().unwrap_or(&report);
                let mut out = tempfile::NamedTempFile::new_in(dest.parent().unwrap())
                    .map_err(|e| e.to_string())?;
                out.write_all(report.as_bytes())
                    .and_then(|_| out.as_file().sync_all())
                    .map_err(|e| e.to_string())?;
                ylmcl_storage::atomic::publish_new_file(out, &dest).map_err(|e| e.to_string())?;
                return Ok(json!({"path":dest}));
            }
            "detach" => {
                if !stopped || read_optional(&dir.join("schedule.json"))?["state"] == "waiting" {
                    return Err("请先停服并取消待执行计划".into());
                }
                let _registry = self.registry.lock().map_err(|e| e.to_string())?;
                let _scope = FileLease::try_acquire(&dir.join("registration.lease"), false)
                    .map_err(|e| e.to_string())?
                    .ok_or("这台服正在准备副本或移交材料")?;
                return registry::detach(&self.data, id);
            }
            "status" => {
                let mut status = status;
                // Only the visible trial overview requests this projection. Keep
                // evidence read errors independent of the process's actual state.
                if req["includeTrialEvidence"] == true {
                    let evidence = crate::duty::run_evidence(&dir).map(|r| {
                        if r.is_null() {
                            r
                        } else {
                            json!({"generation":r["generation"],"startedAt":r["startedAt"],
                                "readyAt":r["readyAt"],"checkedInGame":r["checkedInGame"]})
                        }
                    });
                    status["trialEvidence"] = json!(evidence);
                }
                return Ok(status);
            }
            "preferences" => {
                let mut prefs = Preferences::load(&dir)?;
                prefs.apply_launch(modpacks::launch(&root)?);
                // Editor-only projection: generic reads must round-trip the
                // stored policy, not persist today's inherited pack limit.
                if req["jvmEditor"] == true {
                    prefs.jvm_args = Some(prefs.editor_args(&root));
                }
                return serde_json::to_value(prefs).map_err(|e| e.to_string());
            }
            "savePreferences" => {
                if req["resetOverviewDisplay"] == true {
                    let mut prefs = Preferences::load(&dir)?;
                    prefs.reset_overview();
                    prefs.save(&dir)?;
                    return Ok(Value::Null);
                }
                if let Some(expected) = req.get("expectedCommands") {
                    let expected: Vec<String> =
                        serde_json::from_value(expected.clone()).map_err(|_| "快捷命令基线无效")?;
                    let next: Vec<String> =
                        serde_json::from_value(req["preferences"]["commands"].clone())
                            .map_err(|_| "快捷命令清单无效")?;
                    let mut prefs = Preferences::load(&dir)?;
                    if prefs.commands != expected {
                        return Err("快捷命令已在别处更改，请重新读取后再编辑。".into());
                    }
                    prefs.commands = next;
                    prefs.save(&dir)?;
                    return Ok(Value::Null);
                }
                if let Some(expected) = req.get("expectedClients") {
                    let expected: Vec<String> = serde_json::from_value(expected.clone())
                        .map_err(|_| "关联客户端基线无效")?;
                    let next: Vec<String> =
                        serde_json::from_value(req["preferences"]["clients"].clone())
                            .map_err(|_| "关联客户端清单无效")?;
                    let mut p = Preferences::load(&dir)?;
                    if p.clients != expected {
                        return Err("关联的客户端已在别处更改。请核对已保存内容后重新编辑。".into());
                    }
                    p.clients = next;
                    p.save(&dir)?;
                    return Ok(Value::Null);
                }
                if let Some(expected) = req.get("expectedJvmArgs") {
                    let expected = expected.as_str().ok_or("JVM 基线格式无效")?;
                    let next = req["preferences"]["jvmArgs"]
                        .as_str()
                        .ok_or("缺少 JVM 参数")?;
                    // This branch runs under the registered server's dispatch
                    // mutex. Check and change only the edited field.
                    let mut p = Preferences::load(&dir)?;
                    if let Some(policy) = req.get("expectedJvmPolicy") {
                        if policy != &json!(p.jvm_policy) {
                            return Err("启动策略已在别处更改，请重新读取。".into());
                        }
                        p.jvm_policy =
                            serde_json::from_value(req["preferences"]["jvmPolicy"].clone())
                                .map_err(|_| "启动策略格式无效")?;
                    }
                    let baseline = if req.get("expectedJvmPolicy").is_some() {
                        p.editor_args(&root)
                    } else {
                        p.jvm_args.clone().unwrap_or_else(|| "-Xmx1024M".into())
                    };
                    if baseline != expected {
                        return Err(
                            "这台服务器的 JVM 参数已在别处保存；请重新读取后再修改。".into()
                        );
                    }
                    if next != expected {
                        p.explicit_heap = true;
                        p.jvm_args = Some(next.into());
                    }
                    p.save(&dir)?;
                    return Ok(Value::Null);
                }
                let mut p: Preferences = serde_json::from_value(req["preferences"].clone())
                    .map_err(|e| e.to_string())?;
                if modpacks::launch(&root)?.is_some() {
                    if !p.jar.is_empty() && p.jar != modpacks::MANAGED_TARGET {
                        return Err("受管整合包按安装记录启动，不能单独更换 JAR。".into());
                    }
                    p.jar = modpacks::MANAGED_TARGET.into();
                }
                p.save(&dir)?;
                return Ok(Value::Null);
            }
            "details" if req["includeOverview"] == true => {
                let (mut facts, launch) = inspect::inspect_with_launch(&root)?;
                let mut prefs = Preferences::load(&dir)?;
                prefs.apply_launch(launch);
                let lineage = read_optional(&dir.join("clone.json"))?;
                // These two immutable summaries have always been independent
                // of the process lock. Never hold up commands behind the vault.
                drop(_directory);
                drop(server);
                let backup = if prefs.show_backups {
                    backup::latest(&vault).map(|mut row| {
                        if row.is_null() {
                            Value::Null
                        } else {
                            json!({"createdAt":row.get_mut("createdAt").map(Value::take)})
                        }
                    })
                } else {
                    Ok(Value::Null)
                };
                let pending = if prefs.show_maintenance {
                    maintenance::pending(&draft)
                        .map(|rows| rows.as_array().expect("validated changes").len())
                } else {
                    Ok(0)
                };
                self.routes.recheck(id, &root)?;
                facts["overview"] = json!({
                    "preferences":{"java":prefs.java,"jar":prefs.jar,"order":prefs.order,
                       "showWorlds":prefs.show_worlds,"showBackups":prefs.show_backups,
                       "showMaintenance":prefs.show_maintenance,"clients":prefs.clients,"commands":prefs.commands},
                    "lineage":lineage,"latestBackup":backup,"pending":pending
                });
                return Ok(facts);
            }
            "details" => return inspect::inspect(&root),
            "logTail" => return server.runtime.tail(&req["cursor"]),
            "logs" => return Ok(server.runtime.logs()),
            "plugins" => return plugins::list(&root),
            "stageLocalExtension" => {
                return crate::mod_draft::stage_local(&root, &draft, &path(&req, "jar")?)
            }
            "toggleExtension" => {
                return crate::extension_inventory::stage_toggle(&root, &draft, &req)
            }
            "previewRollback" => {
                return crate::rollback::preview(
                    &root,
                    &vault,
                    field(&req, "backupId")?,
                    serde_json::from_value(req["scope"].clone()).map_err(|e| e.to_string())?,
                )
            }
            "pending" => return maintenance::pending_plan(&draft),
            "promotionDraft" => {
                // A distinct read lets a new client fail closed with older suites
                // that accept promote but do not enforce draftRevision.
                return Ok(json!({"revision": maintenance::pending_plan(&draft)?["revision"]}));
            }
            "config" => return maintenance::config(&root, field(&req, "target")?),
            "stageConfig" => {
                return maintenance::stage_config(
                    &root,
                    &draft,
                    field(&req, "target")?,
                    req["text"].as_str().ok_or("缺少配置内容")?,
                    field(&req, "baseline")?,
                )
            }
            "disable" => return maintenance::disable(&root, &draft, field(&req, "target")?),
            "discard" => {
                if req.get("revision").is_some()
                    && req["revision"] != maintenance::pending_plan(&draft)?["revision"]
                {
                    return Err("清单已变化，请刷新后再撤回。".into());
                }
                return maintenance::discard(&draft, field(&req, "target")?);
            }
            "history" => return read_history(&dir),
            "command" => return server.runtime.command(field(&req, "line")?),
            "note" => {
                journal(
                    &dir,
                    &json!({"time":now(),"op":"note","text":field(&req,"text")?}),
                )?;
                return Ok(Value::Null);
            }
            "stageHangarFile" => {
                let choice: ylmcl_contract::HangarSavedExtension =
                    serde_json::from_value(req["choice"].clone()).map_err(|e| e.to_string())?;
                return maintenance::stage_hangar_file(&root, &draft, &path(&req, "jar")?, &choice);
            }
            "stageCatalogFile" => {
                return crate::mod_draft::stage(
                    &root,
                    &draft,
                    &path(&req, "jar")?,
                    serde_json::from_value(req["choice"].clone()).map_err(|e| e.to_string())?,
                )
            }
            "stage" => {
                if let Some(review) = req.get("bridgeReview") {
                    let observed = inspect::inspect(&root)?;
                    if review["serverId"] != id
                        || review["canStage"] != true
                        || review["kind"] != observed["kind"]
                        || review["version"] != observed["version"]
                        || review["draftRevision"] != maintenance::pending_plan(&draft)?["revision"]
                    {
                        return Err("服务器或维护草稿已变化，请重新核对查询插件。".into());
                    }
                }
                return maintenance::stage(&root, &draft, &path(&req, "jar")?);
            }
            "start"
            | "stop"
            | "setOnlinePoints"
            | "discardOnlinePoint"
            | "backup"
            | "applyWorldPoint"
            | "restoreScoped"
            | "maintain"
            | "promote"
            | "saveBookmark"
            | "saveTodo"
            | "saveWorldCard"
            | "saveServerRequirements" => (),
            _ => return Err("未知管理操作".into()),
        }
        let token = crate::duty::key(field(&req, "requestId")?)?;
        with_receipt(&dir, &req, || {
            if stopped
                && matches!(
                    op,
                    "start"
                        | "setOnlinePoints"
                        | "discardOnlinePoint"
                        | "stop"
                        | "maintain"
                        | "backup"
                        | "restoreScoped"
                        | "applyWorldPoint"
                )
            {
                let lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                    .map_err(|e| e.to_string())?
                    .ok_or("其他管理进程正在使用此服务端")?;
                let _guards = world_locks(&root)?;
                crate::rollback::recover(&root, &dir)?;
                server.lease = Some(lease)
            }
            let result = (|| match op {
                "discardOnlinePoint" if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::online::discard(&dir, field(&req, "task")?)
                }
                "discardOnlinePoint" => {
                    Err("请先正常停服，让游戏结束写入，再丢弃临时文件。".into())
                }
                "setOnlinePoints" if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::online::configure(
                        &dir,
                        &root,
                        req["enabled"].as_bool().ok_or("请指定是否启用")?,
                    )
                }
                "setOnlinePoints" => Err("请先正常停服，再更改游戏侧组件。".into()),
                "saveWorldCard" => crate::player_checks::save_card(id, &dir, &req),
                "saveServerRequirements" => crate::player_checks::save_requirements(id, &dir, &req),
                "saveBookmark" | "saveTodo" => crate::notebook::save(&dir, &root, &req),
                "start" if stopped => {
                    if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                        return Err("请确认测试副本的插件数据库和外部服务已隔离".into());
                    }
                    server.runtime.start(
                        &root,
                        &path(&req, "java")?,
                        field(&req, "jar")?,
                        &Preferences::load(&dir)?,
                        &dir,
                    )
                }
                "stop" if !stopped => server.runtime.stop(),
                "applyWorldPoint" if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::worldpoints::apply(&dir, &root, &req)
                }
                "applyWorldPoint" => Err("请保存并停服后再回退世界。".into()),
                "backup" if stopped => {
                    let _guards = world_locks(&root)?;
                    backup::backup(&root, &vault)
                }
                "restoreScoped" if stopped => {
                    let _guards = world_locks(&root)?;
                    crate::rollback::apply(
                        &root,
                        &dir,
                        &vault,
                        field(&req, "backupId")?,
                        serde_json::from_value(req["scope"].clone()).map_err(|e| e.to_string())?,
                        field(&req, "planToken")?,
                    )
                }
                "restoreScoped" => Err("请保存并停止服务器后再恢复".into()),
                "promote" => {
                    let clone = field(&req, "cloneId")?;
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
                    let target = field(&req, "target")?;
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
                "maintain" => {
                    if req.get("observedRun").is_some_and(|expected| {
                        expected != &json!({"stopped":stopped,"generation":status["generation"]})
                    }) {
                        return Err("服务器运行状态已改变，请重新预览后再维护。".into());
                    }
                    if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                        return Err("请确认测试副本外部依赖已隔离".into());
                    }
                    let java = path(&req, "java")?;
                    let jar = field(&req, "jar")?;
                    let revision = field(&req, "revision")?;
                    let preview = crate::duty::preview(&root, &dir, &req)?;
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

const DISK_BUSY: &str = "另有两项磁盘任务正在执行，请稍后再试";
fn with_receipt(
    dir: &Path,
    req: &Value,
    action: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    let token = crate::duty::key(field(req, "requestId")?)?;
    let receipts = dir.join("requests");
    let _guard = FileLease::try_acquire(&receipts.join(format!("{token}.lease")), false)
        .map_err(|e| e.to_string())?
        .ok_or("此请求正在执行，请稍后查看回执")?;
    let file = receipts.join(format!("{token}.json"));
    let old = read_optional(&file)?;
    if !old.is_null() {
        if old["request"] != *req {
            return Err("这个操作编号已被其他请求使用".into());
        }
        if let Some(result) = old.get("value") {
            return Ok(result.clone());
        }
        return Err(old["error"]
            .as_str()
            .unwrap_or("上次操作中断，请先核对现场")
            .into());
    }
    store(&file, &json!({"request":req}))?;
    let result = action();
    let entry = match &result {
        Ok(v) => json!({"request":req,"value":v}),
        Err(e) => json!({"request":req,"error":e}),
    };
    store(&file, &entry)
        .map_err(|error| format!("操作回执未能保存，请先核对实际状态，不要重复提交：{error}"))?;
    // The action's response is already durable and is what replay returns.
    // The activity feed cannot undo that receipt or report a different result.
    if let Err(error) = journal(
        dir,
        &json!({"time":now(),"op":req["op"],"requestId":token,"success":result.is_ok(),"error":result.as_ref().err()}),
    ) {
        ylmcl_storage::diagnostic!(
            "server receipt {token} was saved; history append failed: {error}"
        );
    }
    result
}

pub(crate) fn store(path: &Path, record: &Value) -> Result<(), String> {
    ylmcl_storage::write_json_atomic_blocking(path, record).map_err(|e| e.to_string())
}

pub(crate) fn read_optional(path: &Path) -> Result<Value, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn cancel_only_clears_the_exact_future_waiting_plan() {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("manager");
        let root = temp.path().join("server");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("server.properties"), "server-port=25565").unwrap();

        let svc = Service::new(data.clone());
        let registered = registry::register(&data, &root).unwrap();
        let id = registered["id"].as_str().unwrap();
        let dir = data.join("servers").join(id);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("schedule.json");
        let first = "ab".repeat(32);
        let second = "ef".repeat(32);
        let plan = |state, at, request: &str| json!({"state":state,"at":at,"request":{"requestId":request}});
        let cancel = |request: &str| {
            svc.dispatch(json!({"op":"cancelSchedule","id":id,"scheduledRequest":request}))
        };

        let future = now() + 3600;
        for state in ["executing", "done", "failed"] {
            let original = plan(state, future, &first);
            store(&file, &original).unwrap();
            assert!(cancel(&first).is_err(), "must keep {state}");
            assert_eq!(read_optional(&file).unwrap(), original);
        }
        let due = plan("waiting", now(), &first);
        store(&file, &due).unwrap();
        assert!(cancel(&first).unwrap_err().contains("已到"));
        assert_eq!(read_optional(&file).unwrap(), due);
        let unknown = json!({"state":"waiting","at":null,"request":{"requestId":first}});
        store(&file, &unknown).unwrap();
        assert!(cancel(&first).is_err());
        assert_eq!(read_optional(&file).unwrap(), unknown);

        let waiting = plan("waiting", future, &second);
        store(&file, &waiting).unwrap();
        assert!(cancel(&first).unwrap_err().contains("已更换"));
        assert!(svc
            .dispatch(json!({"op":"cancelSchedule","id":id}))
            .is_err());
        assert_eq!(read_optional(&file).unwrap(), waiting);

        // The manager has already claimed this request. Even a later wall
        // clock observation that makes it appear future again cannot cancel.
        svc.schedule.lock().unwrap().insert(id.to_owned());
        assert!(cancel(&second).unwrap_err().contains("正在执行"));
        assert_eq!(read_optional(&file).unwrap(), waiting);
        svc.schedule.lock().unwrap().remove(id);

        assert_eq!(cancel(&second).unwrap(), Value::Null);
        assert_eq!(read_optional(&file).unwrap(), Value::Null);
        assert!(cancel(&second).is_err());
        assert_eq!(read_optional(&file).unwrap(), Value::Null);
    }

    #[test]
    fn empty_clock_parks_and_waiting_clock_uses_the_earliest_deadline() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("manager");
        fs::create_dir_all(&data).unwrap();
        let svc = Service::new(data.clone());
        assert_eq!(svc.poll_plans().unwrap(), None);
        let times = [now() + 800, now() + 400];
        for (i, at) in times.iter().enumerate() {
            let root = tmp.path().join(format!("server-{i}"));
            fs::create_dir_all(&root).unwrap();
            fs::write(root.join("server.properties"), "server-port=25565").unwrap();
            let registered = registry::register(&data, &root).unwrap();
            let dir = data
                .join("servers")
                .join(registered["id"].as_str().unwrap());
            fs::create_dir_all(&dir).unwrap();
            store(
                &dir.join("schedule.json"),
                &json!({"state":"waiting","at":at}),
            )
            .unwrap();
        }
        assert_eq!(svc.poll_plans().unwrap(), Some(times[1]));
    }
}

#[cfg(test)]
mod jvm_preference_tests {
    use super::*;

    #[test]
    fn jvm_preference_patch_keeps_other_fields_and_rejects_a_stale_editor() {
        let fixture = tempfile::tempdir().unwrap();
        let data = fixture.path().join("manager");
        let root = fixture.path().join("local-server");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("server.properties"), "server-port=25565").unwrap();
        let svc = Service::new(data);
        let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
        let id = &row["id"];
        let mut latest = svc.dispatch(json!({"op":"preferences","id":id})).unwrap();
        let base = latest["jvmArgs"].clone();
        let mut draft = latest.clone();
        latest["showBackups"] = false.into();
        svc.dispatch(json!({"op":"savePreferences","id":id,"preferences":latest}))
            .unwrap();
        draft["jvmArgs"] = "-Xmx4097M -Dscope=isolated-fixture".into();
        let old_policy = draft["jvmPolicy"].clone();
        draft["jvmPolicy"] = json!({"smart":true,"priority":"below_normal"});
        let save = json!({"op":"savePreferences","id":id,"expectedJvmArgs":base,"expectedJvmPolicy":old_policy,"preferences":draft});
        svc.dispatch(save.clone()).unwrap();
        let actual = svc.dispatch(json!({"op":"preferences","id":id})).unwrap();
        assert_eq!(actual["jvmArgs"], draft["jvmArgs"]);
        assert_eq!(actual["jvmPolicy"], draft["jvmPolicy"]);
        let mut stale = save.clone();
        stale["expectedJvmArgs"] = actual["jvmArgs"].clone();
        assert!(svc.dispatch(stale).is_err());
        assert_eq!(actual["showBackups"], false);
        assert!(svc.dispatch(save).is_err());
        assert_eq!(
            svc.dispatch(json!({"op":"preferences","id":id})).unwrap(),
            actual
        );
        assert_eq!(
            svc.dispatch(json!({"op":"status","id":id})).unwrap()["state"],
            "stopped"
        );
    }
}

#[cfg(test)]
#[path = "receipt_tests.rs"]
mod receipt_tests;

#[cfg(test)]
mod detached_creation_tests {
    use super::*;
    use std::time::Duration;
    use ylmcl_suite_ipc::creation::Status;

    #[tokio::test]
    async fn detached_creation_recovery_owns_the_job_after_the_desktop_lease_ends() {
        let tmp = tempfile::tempdir().unwrap();
        let suite = tmp.path().join("server-suite");
        let data = suite.join("data");
        fs::create_dir_all(&data).unwrap();
        let journal = Journal::new(&suite);
        let id = "15151515151545158515151515151515";
        let (before, host, _) = journal
            .start(id, Some(json!({"version":"1.20.1"})), None)
            .unwrap();
        before.enter(Phase::Publish).await.unwrap();
        let parent = suite.join("instances");
        fs::create_dir_all(&parent).unwrap();
        let dest = parent.join(format!("server-{id}"));
        let stage = tempfile::tempdir_in(&parent).unwrap();
        let jar = b"fixture only; never started";
        fs::write(stage.path().join("server.jar"), jar).unwrap();
        let mut launch = modpacks::plain_launch(
            "恢复建服回执".into(),
            "1.20.1".into(),
            "Vanilla".into(),
            tmp.path().join("not-run.exe"),
            "server.jar".into(),
        );
        launch.creation_job = Some(id.into());
        modpacks::finish(stage.path(), &dest, launch, false).unwrap();
        drop(host);
        assert_eq!(journal.list().unwrap()[0].status, Status::Interrupted);

        let service = Arc::new(Service::new(data.clone()));
        assert_eq!(
            service
                .call(json!({"protocol":1,"op":"creationProtocol"}))
                .await
                .unwrap(),
            json!(1)
        );
        assert_eq!(
            service
                .call(json!({"protocol":1,"op":"creationProtocol","describe":true}))
                .await
                .unwrap(),
            json!({"version":1,"detachedAdmission":true})
        );
        let (retry, host, _) = journal.start(id, None, Some(1)).unwrap();
        retry.enter(Phase::Handoff).await.unwrap();
        let request = json!({
            "protocol":1,"op":"createManaged","recoverOnly":true,
            "requestId":id,"creationAttempt":2,"ackAfterAdmission":true
        });
        assert_eq!(
            service.call(request.clone()).await.unwrap(),
            json!({"admitted":true})
        );
        drop(host);
        assert_eq!(journal.list().unwrap()[0].status, Status::Running);
        assert!(service.can_retire().unwrap_err().contains("建服任务"));
        assert!(
            service.call(request).await.is_err(),
            "duplicate admission must not start a worker"
        );
        let final_row = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let row = journal.list().unwrap().remove(0);
                if !row.status.live() {
                    return row;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(final_row.status, Status::Done, "{:?}", final_row.error);
        assert_eq!(final_row.attempt, 2);
        let entries = registry::instances(&data).unwrap();
        let entries = entries.as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0]["id"], final_row.result.unwrap()["id"]);
        assert_eq!(fs::read(dest.join("server.jar")).unwrap(), jar);
        assert_eq!(
            fs::read_to_string(dest.join("eula.txt")).unwrap(),
            "eula=false\n"
        );
        assert!(service.can_retire().is_ok());
    }

    #[test]
    fn general_preferences_never_pin_the_inherited_server_heap() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("server");
        let data = t.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let file = "libraries/net/minecraftforge/forge/1.20.1-47.4.0/win_args.txt";
        fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        fs::write(root.join(file), "fixture").unwrap();
        fs::write(root.join("server.properties"), "server-port=25565").unwrap();
        fs::write(
            root.join("run.bat"),
            format!("@echo off\njava @user_jvm_args.txt @{file} %*\npause\n"),
        )
        .unwrap();
        fs::write(root.join("user_jvm_args.txt"), "-Xmx4G").unwrap();
        let svc = Service::new(data);
        let id = svc.dispatch(json!({"op":"register","root":root})).unwrap()["id"].clone();
        let get = |editor: bool| {
            svc.dispatch(json!({"op":"preferences","id":id,"jvmEditor":editor}))
                .unwrap()
        };
        let save = |p: Value| {
            svc.dispatch(json!({"op":"savePreferences","id":id,"preferences":p}))
                .unwrap()
        };
        let mut p = get(false);
        p["jar"] = json!("forge-1.20.1-47.4.0");
        save(p);
        assert_eq!(get(true)["jvmArgs"], "-Xmx4G");
        let mut p = get(false);
        p["showBackups"] = json!(false);
        save(p);
        fs::write(root.join("user_jvm_args.txt"), "-Xmx5G").unwrap();
        assert_eq!(get(true)["jvmArgs"], "-Xmx5G");
        let prefs: Preferences = serde_json::from_value(get(false)).unwrap();
        let plan = crate::jvm::plan(&root, &prefs.jar, &prefs).unwrap();
        assert_eq!(crate::duty::heap(&plan.options), Some("5G"));
    }
}
