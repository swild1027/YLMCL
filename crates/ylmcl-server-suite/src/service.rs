use crate::preferences::Preferences;
use crate::{
    backup, creation, inspect, maintenance, modpacks, plugins, registry, runtime::Runtime,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use ylmcl_storage::lease::FileLease;

pub struct Service {
    data: PathBuf,
    registry: Mutex<()>,
    schedule: Mutex<()>,
    servers: Mutex<HashMap<String, Arc<Mutex<Server>>>>,
}
#[derive(Default)]
struct Server {
    runtime: Runtime,
    lease: Option<FileLease>,
}

fn field<'a>(req: &'a Value, key: &str) -> Result<&'a str, String> {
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
    writeln!(file, "{entry}")
        .and_then(|_| file.sync_data())
        .map_err(|e| e.to_string())
}
fn now() -> u64 {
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
        match fs::File::options().read(true).write(true).open(lock) {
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
            data,
            registry: Mutex::new(()),
            schedule: Mutex::new(()),
            servers: Mutex::new(HashMap::new()),
        }
    }
    pub fn poll_plans(&self) -> Result<(), String> {
        for row in registry::instances(&self.data)?.as_array().unwrap() {
            let id = field(row, "id")?;
            let dir = self.data.join("servers").join(id);
            let file = dir.join("schedule.json");
            let plan = read_optional(&file)?;
            if plan["state"] != "waiting" {
                continue;
            }
            let due = plan["at"].as_u64().ok_or("无效维护日期")?;
            if due > now() {
                continue;
            }
            let request = plan["request"].clone();
            let result = if now().saturating_sub(due) > 300 {
                Err("已错过执行窗口，请重新安排".to_owned())
            } else {
                self.dispatch(request.clone())
            };
            let _guard = self.schedule.lock().map_err(|e| e.to_string())?;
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
        Ok(())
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
    pub async fn call(self: &Arc<Self>, req: Value) -> Result<Value, String> {
        if req["protocol"] != 1 {
            return Err("套件协议版本不匹配".into());
        }
        if req["op"] == "paperVersions" {
            return creation::paper_versions().await;
        }
        if req["op"] == "createManaged" || req["op"] == "createPack" {
            let java = path(&req, "java")?;
            let request_id = field(&req, "requestId")?;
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
            let _lease =
                FileLease::try_acquire(&parent.join(format!(".{request_id}.lease")), false)
                    .map_err(|e| e.to_string())?
                    .ok_or("同一个服务端正在创建")?;
            if !dest.exists() {
                let dest = registry::new_destination(&self.data, &dest)?;
                let accept = req["acceptEula"] == true;
                if req["op"] == "createPack" {
                    let pack =
                        serde_json::from_value(req["pack"].clone()).map_err(|e| e.to_string())?;
                    modpacks::install(&dest, pack, java, accept).await?;
                } else {
                    let kind = field(&req, "kind")?;
                    let version = field(&req, "version")?;
                    let stage = tempfile::tempdir_in(&parent).map_err(|e| e.to_string())?;
                    let jar = creation::core(stage.path(), kind, version).await?;
                    let name = format!(
                        "{} {version}",
                        if kind == "Vanilla" { "原版" } else { kind }
                    );
                    modpacks::finish(
                        stage.path(),
                        &dest,
                        modpacks::plain_launch(name, version.into(), kind.into(), java, jar.into()),
                        accept,
                    )?;
                }
            } else if modpacks::launch(&dest)?.is_none() {
                return Err("自动分配的目录已被占用".into());
            }
            let _lock = self.registry.lock().map_err(|e| e.to_string())?;
            return registry::register(&self.data, &dest);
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
        tokio::task::spawn_blocking(move || svc.dispatch(req))
            .await
            .map_err(|e| e.to_string())?
    }
    fn dispatch(&self, req: Value) -> Result<Value, String> {
        let op = field(&req, "op")?;
        match op {
            "hello" => {
                return Ok(
                    json!({"protocol":1,"version":env!("CARGO_PKG_VERSION"),"platform":"windows-x64"}),
                )
            }
            "inspect" => return inspect::inspect(&path(&req, "root")?),
            "list" | "register" => {
                let _lock = self.registry.lock().map_err(|e| e.to_string())?;
                return if op == "list" {
                    registry::instances(&self.data)
                } else {
                    registry::register(&self.data, &path(&req, "root")?)
                };
            }
            _ => (),
        }
        let id = field(&req, "id")?;
        let root = registry::resolve(&self.data, id)?;
        let dir = self.data.join("servers").join(id);
        let vault = dir.join("backups");
        let draft = dir.join("maintenance");
        let server = self
            .servers
            .lock()
            .map_err(|e| e.to_string())?
            .entry(id.to_owned())
            .or_default()
            .clone();
        let mut server = server.lock().map_err(|e| e.to_string())?;
        registry::resolve(&self.data, id)?;
        let status = server.runtime.status();
        let stopped = matches!(status["state"].as_str(), Some("stopped" | "failed"));
        if stopped {
            server.runtime.remember_run(&dir)?;
            server.lease = None
        }
        match op {
            "scheduleInfo" => return read_optional(&dir.join("schedule.json")),
            "schedule" | "cancelSchedule" => {
                let _guard = self.schedule.lock().map_err(|e| e.to_string())?;
                let file = dir.join("schedule.json");
                fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let old = read_optional(&file)?;
                if old["state"] == "waiting" && old["at"].as_u64().is_some_and(|at| at <= now()) {
                    return Err("计划已到执行时间，请查看结果".into());
                }
                if op == "cancelSchedule" {
                    store(&file, &Value::Null)?;
                    return Ok(Value::Null);
                }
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
                maintenance::validate(&root, &draft, revision)?;
                let token = field(&req, "requestId")?;
                if token.len() > 80 || !token.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                    return Err("无效操作编号".into());
                }
                let request = json!({"id":id,"op":"maintain","protocol":1,"requestId":token,"java":java,"jar":jar,"revision":revision,"reviewedExternal":req["reviewedExternal"]});
                let plan = json!({"at":at,"state":"waiting","request":request});
                store(&file, &plan)?;
                return Ok(plan);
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
            "handoff" => {
                let dest = registry::new_destination(&self.data, &path(&req, "destination")?)?;
                if dest.extension().and_then(|s| s.to_str()) != Some("txt") {
                    return Err("请使用新的 .txt 文件".into());
                }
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
                let mut out = tempfile::NamedTempFile::new_in(dest.parent().unwrap())
                    .map_err(|e| e.to_string())?;
                out.write_all(report.as_bytes())
                    .and_then(|_| out.as_file().sync_all())
                    .map_err(|e| e.to_string())?;
                out.persist_noclobber(&dest).map_err(|e| e.to_string())?;
                return Ok(json!({"path":dest}));
            }
            "detach" => {
                if !stopped || read_optional(&dir.join("schedule.json"))?["state"] == "waiting" {
                    return Err("请先停服并取消待执行计划".into());
                }
                let _registry = self.registry.lock().map_err(|e| e.to_string())?;
                return registry::detach(&self.data, id);
            }
            "status" => return Ok(status),
            "preferences" => {
                let mut prefs = Preferences::load(&dir)?;
                if let Some(launch) = modpacks::launch(&root)? {
                    prefs.java = prefs.java.or(Some(launch.java));
                    prefs.jar = modpacks::MANAGED_TARGET.into();
                }
                return serde_json::to_value(prefs).map_err(|e| e.to_string());
            }
            "savePreferences" => {
                let mut p: Preferences = serde_json::from_value(req["preferences"].clone())
                    .map_err(|e| e.to_string())?;
                p.save(&dir)?;
                return Ok(Value::Null);
            }
            "details" => return inspect::inspect(&root),
            "logTail" => return server.runtime.tail(&req["cursor"]),
            "logs" => return Ok(server.runtime.logs()),
            "plugins" => return plugins::list(&root),
            "backups" => return backup::list(&vault),
            "previewRollback" => {
                return crate::rollback::preview(
                    &vault,
                    field(&req, "backupId")?,
                    serde_json::from_value(req["scope"].clone()).map_err(|e| e.to_string())?,
                )
            }
            "pending" => {
                let rows = maintenance::pending(&draft)?;
                return Ok(json!({"revision":maintenance::revision(&rows),"changes":rows}));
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
            "discard" => return maintenance::discard(&draft, field(&req, "target")?),
            "history" => return read_history(&dir),
            "command" => return server.runtime.command(field(&req, "line")?),
            "note" => {
                journal(
                    &dir,
                    &json!({"time":now(),"op":"note","text":field(&req,"text")?}),
                )?;
                return Ok(Value::Null);
            }
            "stage" => return maintenance::stage(&root, &draft, &path(&req, "jar")?),
            "start" | "stop" | "backup" | "restore" | "restoreScoped" | "maintain" | "clone"
            | "promote" => (),
            _ => return Err("未知管理操作".into()),
        }
        let token = field(&req, "requestId")?;
        if token.len() > 80 || !token.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
            return Err("操作编号无效".into());
        }
        let receipts = dir.join("requests");
        fs::create_dir_all(&receipts).map_err(|e| e.to_string())?;
        let receipt = receipts.join(format!("{token}.json"));
        if receipt.exists() {
            let old: Value =
                serde_json::from_slice(&fs::read(&receipt).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if old["request"] != req {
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
        if stopped && !matches!(op, "clone" | "restore" | "promote") {
            let lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                .map_err(|e| e.to_string())?
                .ok_or("其他管理进程正在使用此服务端")?;
            let _guards = world_locks(&root)?;
            crate::rollback::recover(&root, &dir)?;
            server.lease = Some(lease)
        }
        store(&receipt, &json!({"request":req}))?;
        let result = (|| match op {
            "start" if stopped => {
                if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                    return Err("请确认测试副本的插件数据库和外部服务已隔离".into());
                }
                server.runtime.start(
                    &root,
                    &path(&req, "java")?,
                    field(&req, "jar")?,
                    &Preferences::load(&dir)?.jvm_options()?,
                    &dir,
                )
            }
            "stop" if !stopped => server.runtime.stop(),
            "backup" if stopped => {
                let _guards = world_locks(&root)?;
                backup::backup(&root, &vault)
            }
            "restore" => backup::restore(
                &vault,
                field(&req, "backupId")?,
                &registry::new_destination(&self.data, &path(&req, "destination")?)?,
                None,
            ),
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
            "clone" => {
                let backup_id = field(&req, "backupId")?;
                let registry_guard = self.registry.lock().map_err(|e| e.to_string())?;
                let dest = registry::new_destination(&self.data, &path(&req, "destination")?)?;
                let port = req["port"]
                    .as_u64()
                    .and_then(|n| u16::try_from(n).ok())
                    .filter(|&p| p > 0)
                    .ok_or("测试端口无效")?;
                if inspect::inspect(&root)?["port"] == port {
                    return Err("测试服需要独立端口".into());
                }
                let _probe = std::net::TcpListener::bind(("127.0.0.1", port))
                    .map_err(|e| format!("端口无法使用：{e}"))?;
                backup::restore(&vault, backup_id, &dest, Some(port))?;
                let row = registry::register(&self.data, &dest)?;
                let clone_dir = self.data.join("servers").join(row["id"].as_str().unwrap());
                fs::create_dir_all(&clone_dir).map_err(|e| e.to_string())?;
                store(
                    &clone_dir.join("clone.json"),
                    &json!({"source":id,"backupId":backup_id}),
                )?;
                drop(registry_guard);
                Ok(row)
            }
            "promote" => {
                let clone = field(&req, "cloneId")?;
                let src = registry::resolve(&self.data, clone)?;
                let origin =
                    read_optional(&self.data.join("servers").join(clone).join("clone.json"))?;
                if origin["source"] != id {
                    return Err("请选择这台正式服创建的测试副本".into());
                }
                let target = field(&req, "target")?;
                let backup_id = field(&origin, "backupId")?;
                let snapshot = vault.join(backup_id).join("files");
                if let Some(name) = target
                    .strip_prefix("plugins/")
                    .filter(|n| inspect::filename(n) && n.to_lowercase().ends_with(".jar"))
                {
                    inspect::plain(&src.join("plugins"))?;
                    let jar = src.join(target);
                    let proposed = plugins::describe(&jar)?;
                    let items = plugins::list(&root)?;
                    let actual = items
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|p| {
                            p["name"].as_str().is_some_and(|n| {
                                n.eq_ignore_ascii_case(proposed["name"].as_str().unwrap_or(""))
                            })
                        })
                        .and_then(|p| p["file"].as_str())
                        .unwrap_or(name);
                    if maintenance::optional_hash(&snapshot.join("plugins").join(actual))?
                        != maintenance::optional_hash(&root.join("plugins").join(actual))?
                    {
                        return Err("正式服插件在创建副本后已改变".into());
                    }
                    maintenance::stage(&root, &draft, &jar)
                } else {
                    if target == "server.properties" {
                        return Err("副本端口和绑定地址只用于本机，请在正式服编辑服务端配置".into());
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
                if dir.join("clone.json").is_file() && req["reviewedExternal"] != true {
                    return Err("请确认测试副本外部依赖已隔离".into());
                }
                let java = path(&req, "java")?;
                let jar = field(&req, "jar")?;
                let revision = field(&req, "revision")?;
                maintenance::validate(&root, &draft, revision)?;
                if !stopped {
                    server.runtime.command("say 服务端即将停服维护。")?;
                    server.runtime.stop()?;
                    server.runtime.remember_run(&dir)?;
                }
                let snapshot = {
                    let _guards = world_locks(&root)?;
                    backup::snapshot(&root, &vault, "beforeMaintenance")?
                };
                journal(
                    &dir,
                    &json!({"time":now(),"op":"backup","id":snapshot["id"]}),
                )?;
                maintenance::apply(&root, &draft, revision)?;
                server.runtime.start(
                    &root,
                    &java,
                    jar,
                    &Preferences::load(&dir)?.jvm_options()?,
                    &dir,
                )?;
                server.runtime.await_ready()
            }
            _ => Err("此操作与当前运行状态冲突，请在服务器停止后创建备份".into()),
        })();
        if matches!(
            server.runtime.status()["state"].as_str(),
            Some("stopped" | "failed")
        ) {
            server.runtime.remember_run(&dir)?;
            server.lease = None
        }
        let record = match &result {
            Ok(v) => json!({"request":req,"value":v}),
            Err(e) => json!({"request":req,"error":e}),
        };
        store(&receipt, &record)?;
        journal(
            &dir,
            &json!({"time":now(),"op":op,"requestId":token,"success":result.is_ok(),"error":result.as_ref().err()}),
        )?;
        result
    }
}

pub(crate) fn store(path: &Path, record: &Value) -> Result<(), String> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut tmp, record).map_err(|e| e.to_string())?;
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn read_optional(path: &Path) -> Result<Value, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(e.to_string()),
    }
}
