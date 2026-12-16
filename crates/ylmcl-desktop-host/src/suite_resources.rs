//! Offline downloads belong to the optional suite, never to a player instance.
use crate::{suite::relay, suite_install};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use ylmcl_app::{AppService, ExtensionTransferControl};
use ylmcl_contract::{
    HangarPluginSelection, HangarSavedExtension, ServerExtensionChoice, ServerShelfChoice,
};
use ylmcl_storage::{sha1_file, FileLease};

#[derive(Default)]
pub struct CatalogTransfers {
    state: std::sync::Mutex<TransferState>,
    activity: tokio::sync::watch::Sender<()>,
}
#[derive(Default)]
struct TransferState {
    sequence: u64,
    active: std::collections::BTreeMap<String, Progress>,
    last_failure: Option<(String, String)>,
}
struct Progress {
    task: u64,
    control: ExtensionTransferControl,
    name: String,
    downloaded: u64,
    total: Option<u64>,
    phase: &'static str,
}
struct Transfer<'a> {
    owner: &'a CatalogTransfers,
    control: ExtensionTransferControl,
    key: String,
}
impl Transfer<'_> {
    // Publication and user commands have a single, ordered cutoff.
    async fn seal(&self) -> Result<(), String> {
        loop {
            if !self.control.ready().await {
                return Err("下载已取消".into());
            }
            let mut state = self.owner.state.lock().map_err(err)?;
            let row = state.active.get_mut(&self.key).ok_or("任务已结束")?;
            if !row.control.is_paused() && !row.control.is_cancelled() {
                row.phase = "saving";
                drop(state);
                self.owner.activity.send_replace(());
                return Ok(());
            }
        }
    }

    fn update(&self, f: impl FnOnce(&mut Progress)) {
        let Ok(mut state) = self.owner.state.lock() else {
            return;
        };
        let Some(row) = state.active.get_mut(&self.key) else {
            return;
        };
        f(row);
        drop(state);
        self.owner.activity.send_replace(());
    }
}
impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.owner.state.lock() {
            state.active.remove(&self.key);
            drop(state);
            self.owner.activity.send_replace(());
        }
    }
}
impl CatalogTransfers {
    /// Views may observe changes without periodically scanning the download
    /// shelf or tying the transfer's lifetime to a tab.
    pub fn observe_activity(&self) -> tokio::sync::watch::Receiver<()> {
        self.activity.subscribe()
    }

    fn begin(&self, choice: &ServerExtensionChoice) -> Result<Transfer<'_>, String> {
        self.begin_key(key_for(choice)?, choice.file_name.clone())
    }

    fn begin_key(&self, key: String, name: String) -> Result<Transfer<'_>, String> {
        let mut state = self.state.lock().map_err(err)?;
        if state.active.contains_key(&key) {
            return Err("这份文件正在处理，可在已下载中查看进度。".into());
        }
        state.sequence += 1;
        let task = state.sequence;
        let control = ExtensionTransferControl::default();
        state.active.insert(
            key.clone(),
            Progress {
                task,
                control: control.clone(),
                name,
                downloaded: 0,
                total: None,
                phase: "checking",
            },
        );
        if state.last_failure.as_ref().is_some_and(|(k, _)| k == &key) {
            state.last_failure = None;
        }
        drop(state);
        self.activity.send_replace(());
        Ok(Transfer {
            owner: self,
            key,
            control,
        })
    }
    fn command(&self, key: &str, task: u64, action: &str) -> Result<(), String> {
        let state = self.state.lock().map_err(err)?;
        let row = state
            .active
            .get(key)
            .filter(|r| r.task == task)
            .ok_or("该次下载已结束，请查看已下载文件。")?;
        if matches!(row.phase, "saving" | "staging") {
            return Err("文件已校验，正在保存。保存后可移除下载或撤回待安装项。".into());
        }
        if row.control.is_cancelled() {
            return Err("正在取消该次下载。".into());
        }
        match action {
            "pause" => row.control.set_paused(true),
            "resume" => row.control.set_paused(false),
            "cancel" => row.control.cancel(),
            _ => return Err("未知的下载控制".into()),
        }
        drop(state);
        self.activity.send_replace(());
        Ok(())
    }
    fn annotate(&self, rows: &mut Value) -> Result<(), String> {
        let state = self.state.lock().map_err(err)?;
        rows["active"] = json!(state.active.iter().map(|(key, p)| {
            let phase = if p.control.is_cancelled() { "cancelling" } else if p.control.is_paused() { "paused" } else { p.phase };
            json!({"key":key,"task":p.task,"name":p.name,"downloaded":p.downloaded,"total":p.total,"phase":phase})
        }).collect::<Vec<_>>());
        rows["lastFailure"] = json!(state.last_failure.as_ref().map(|(_, e)| e));
        Ok(())
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn library(data: &Path) -> PathBuf {
    data.join("server-suite/downloads")
}
fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit())
}
fn key_for(choice: &ServerExtensionChoice) -> Result<String, String> {
    Ok(hex::encode(Sha256::digest(
        serde_json::to_vec(choice).map_err(err)?,
    )))
}
fn hangar_key(selection: &HangarPluginSelection) -> Result<String, String> {
    let bytes = serde_json::to_vec(selection).map_err(err)?;
    Ok(hex::encode(
        Sha256::new()
            .chain_update(b"hangar-paper\0")
            .chain_update(bytes)
            .finalize(),
    ))
}

fn shelf_key(choice: &ServerShelfChoice) -> Result<String, String> {
    match choice {
        ServerShelfChoice::Legacy(choice) => key_for(choice),
        ServerShelfChoice::Hangar(choice) => hangar_key(&choice.hangar),
    }
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            #[cfg(windows)]
            let link = {
                use std::os::windows::fs::MetadataExt;
                m.file_attributes() & 0x400 != 0
            };
            #[cfg(not(windows))]
            let link = m.file_type().is_symlink();
            if link {
                Err("下载库中的链接不作为本地资源使用".into())
            } else {
                Ok(Some(m))
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(err(e)),
    }
}
fn receipt(root: &Path, key: &str) -> Result<(Value, PathBuf), String> {
    if !valid_key(key) {
        return Err("无效的下载记录".into());
    }
    metadata(root)?;
    let dir = root.join(key);
    metadata(&dir)?;
    if metadata(&dir.join("receipt.json"))?.is_none_or(|m| !m.is_file() || m.len() > 65536) {
        return Err("无效的本机下载回执".into());
    }
    let row: Value =
        serde_json::from_slice(&fs::read(dir.join("receipt.json")).map_err(err)?).map_err(err)?;
    let choice: ServerShelfChoice = serde_json::from_value(row["choice"].clone()).map_err(err)?;
    if shelf_key(&choice)? != key
        || row["key"] != key
        || !matches!(
            Path::new(choice.file_name())
                .components()
                .collect::<Vec<_>>()
                .as_slice(),
            [std::path::Component::Normal(_)]
        )
        || choice.file_name().contains(['/', '\\', ':'])
    {
        return Err("下载记录与文件不符".into());
    }
    let path = dir.join(choice.file_name());
    if metadata(&path)?.is_some_and(|m| !m.is_file()) {
        return Err("下载记录不指向普通文件".into());
    }
    Ok((row, path))
}
fn records(root: &Path) -> Result<Value, String> {
    if metadata(root)?.is_none() {
        return Ok(json!({"items":[],"issues":[]}));
    }
    let mut rows = Vec::new();
    let mut issues = Vec::new();
    for entry in fs::read_dir(root).map_err(err)? {
        let name = entry.map_err(err)?.file_name();
        let key = name.to_string_lossy();
        if valid_key(&key) {
            match receipt(root, &key) {
                Ok((mut row, path)) => {
                    row["available"] = json!(path.is_file());
                    rows.push(row);
                }
                Err(e) => issues.push(e),
            }
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r["at"].as_u64().unwrap_or(0)));
    Ok(json!({"items":rows,"issues":issues}))
}
pub async fn handle(
    service: &AppService,
    transfers: &CatalogTransfers,
    data: PathBuf,
    req: Value,
) -> Result<Value, String> {
    suite_install::current(&data)?;
    let root = library(&data);
    match req["op"].as_str() {
        Some("extensionLabels") => {
            let ids: Vec<String> = serde_json::from_value(req["ids"].clone()).map_err(err)?;
            let source = req
                .get("source")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(err)?
                .unwrap_or_default();
            serde_json::to_value(
                service
                    .server_dependency_titles(&ids, source)
                    .await
                    .map_err(err)?,
            )
            .map_err(err)
        }
        Some("extensionSearch") => serde_json::to_value(
            service
                .search_server_extensions(
                    serde_json::from_value(req["query"].clone()).map_err(err)?,
                )
                .await
                .map_err(err)?,
        )
        .map_err(err),
        Some("extensionFiles") => {
            let (title, files) = service
                .server_extension_files(
                    serde_json::from_value(req["query"].clone()).map_err(err)?,
                    req["pin"].as_str(),
                )
                .await
                .map_err(err)?;
            let mut result = serde_json::to_value(files).map_err(err)?;
            result["title"] = json!(title);
            Ok(result)
        }
        Some("extensionControl") => {
            transfers.command(
                req["key"].as_str().ok_or("缺少下载编号")?,
                req["task"].as_u64().ok_or("缺少任务编号")?,
                req["action"].as_str().ok_or("缺少操作")?,
            )?;
            let mut result = json!({});
            transfers.annotate(&mut result)?;
            Ok(result)
        }
        Some("extensionActivity") => {
            let mut result = json!({});
            transfers.annotate(&mut result)?;
            Ok(result)
        }
        Some("extensionLibrary") => {
            let mut rows = tokio::task::spawn_blocking(move || records(&root))
                .await
                .map_err(err)??;
            // Older WebView builds only know the original shelf receipt shape.
            if let Some(items) = rows["items"]
                .as_array_mut()
                .filter(|_| req["includeHangar"] != true)
            {
                items.retain(|row| row["choice"].get("hangar").is_none());
            }
            transfers.annotate(&mut rows)?;
            Ok(rows)
        }
        Some("extensionAcquireHangar") => {
            let selection: HangarPluginSelection =
                serde_json::from_value(req["selection"].clone()).map_err(err)?;
            let key = hangar_key(&selection)?;
            let transfer = transfers.begin_key(
                key.clone(),
                format!("{} · {}", selection.project_id, selection.version),
            )?;
            let result = async {
                let _lease = item_lease(&root, &key).await?;
                let row = acquire_hangar(service, &root, selection, &transfer).await?;
                if req["stage"] == true {
                    transfer.update(|p| p.phase = "staging");
                    let (_, path) = receipt(&root, &key)?;
                    let saved = serde_json::from_value(row["choice"].clone()).map_err(err)?;
                    stage_hangar(service, data, req["id"].clone(), saved, path)
                        .await
                        .map_err(|e| format!("文件已下载，但未加入维护：{e}"))?;
                }
                Ok::<Value, String>(row)
            }
            .await;
            if transfer.control.is_cancelled() {
                return Ok(json!({"cancelled":true}));
            }
            if let Err(e) = &result {
                transfers.state.lock().map_err(err)?.last_failure = Some((key, e.clone()));
            }
            result
        }
        Some("extensionAcquire") => {
            let choice: ServerExtensionChoice =
                serde_json::from_value(req["choice"].clone()).map_err(err)?;
            let transfer = transfers.begin(&choice)?;
            let name = choice.file_name.clone();
            let result = async {
                let _lease = item_lease(&root, &transfer.key).await?;
                let row = acquire(service, &root, choice, &transfer).await?;
                if req["stage"] == true {
                    transfer.update(|p| p.phase = "staging");
                    let path = receipt(&root, row["key"].as_str().ok_or("无效下载回执")?)?.1;
                    stage(data, req["id"].clone(), row["choice"].clone(), path)
                        .await
                        .map_err(|e| format!("文件已下载，但未加入维护：{e}"))?;
                }
                Ok::<Value, String>(row)
            }
            .await;
            if transfer.control.is_cancelled() {
                return Ok(json!({"cancelled":true}));
            }
            if let Err(e) = &result {
                transfers.state.lock().map_err(err)?.last_failure =
                    Some((transfer.key.clone(), format!("{name}：{e}")));
            }
            result
        }
        Some("extensionStage" | "extensionRemove") => {
            let key = req["key"].as_str().ok_or("缺少下载编号")?;
            let _lease = item_lease(&root, key).await?;
            let (row, path) = receipt(&root, key)?;
            if req["op"] == "extensionRemove" {
                remove_download(&root, key, &row, &path).await?;
                return Ok(Value::Null);
            }
            let choice: ServerShelfChoice =
                serde_json::from_value(row["choice"].clone()).map_err(err)?;
            let mut choice = match choice {
                ServerShelfChoice::Hangar(choice) => {
                    if req["game"].as_str().is_none()
                        || req["game"].as_str() != choice.hangar.game_version.as_deref()
                    {
                        return Err("此 Hangar 记录没有核对过目标 Minecraft 版本，请在发现资源中按目标版本重新选择。".into());
                    }
                    return stage_hangar(service, data, req["id"].clone(), choice, path).await;
                }
                ServerShelfChoice::Legacy(choice) => choice,
            };
            if let Some(game) = req["game"].as_str().filter(|v| *v != choice.game_version) {
                choice.game_version = game.to_owned();
                service
                    .check_saved_extension_target(&choice)
                    .await
                    .map_err(|e| {
                        format!("未能确认这个文件支持 Minecraft {game}，没有改动服务器：{e}")
                    })?;
            }
            stage(data, req["id"].clone(), json!(choice), path).await
        }
        _ => Err("未知的资源操作".into()),
    }
}

/// Validate the indexed receipt without having a platform-neutral transfer
/// routine open a desktop shell. Hold the item lease through dispatch.
pub struct RevealItem {
    path: PathBuf,
    _lease: FileLease,
}

impl RevealItem {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub async fn reveal(data: PathBuf, key: String) -> Result<RevealItem, String> {
    suite_install::current(&data)?;
    let root = library(&data);
    let lease = item_lease(&root, &key).await?;
    tokio::task::spawn_blocking(move || {
        Ok(RevealItem {
            path: receipt(&root, &key)?.1,
            _lease: lease,
        })
    })
    .await
    .map_err(err)?
}

async fn stage(data: PathBuf, id: Value, choice: Value, path: PathBuf) -> Result<Value, String> {
    tokio::task::spawn_blocking(move || {
        let _lease = FileLease::try_acquire(&suite_install::lease_path(&data), true)
            .map_err(err)?
            .ok_or("套件正在切换")?;
        relay(
            &data,
            json!({"op":"stageCatalogFile","id":id,"jar":path,"choice":choice}),
        )
    })
    .await
    .map_err(err)?
}
async fn stage_hangar(
    service: &AppService,
    data: PathBuf,
    id: Value,
    choice: HangarSavedExtension,
    path: PathBuf,
) -> Result<Value, String> {
    service
        .check_hangar_shelf_choice(&choice)
        .await
        .map_err(err)?;
    tokio::task::spawn_blocking(move || {
        let _lease = FileLease::try_acquire(&suite_install::lease_path(&data), true)
            .map_err(err)?
            .ok_or("套件正在切换")?;
        relay(
            &data,
            json!({"op":"stageHangarFile","id":id,"jar":path,"choice":choice}),
        )
    })
    .await
    .map_err(err)?
}

async fn acquire_hangar(
    service: &AppService,
    root: &Path,
    selection: HangarPluginSelection,
    transfer: &Transfer<'_>,
) -> Result<Value, String> {
    let key = &transfer.key;
    let original = if root.join(key).exists() {
        Some(receipt(root, key)?)
    } else {
        None
    };
    if let Some((row, path)) = &original {
        if path.try_exists().map_err(err)? {
            let digest = ylmcl_storage::hash_file(path, ylmcl_storage::HashAlgorithm::Sha256)
                .await
                .map_err(err)?;
            if row["choice"]["sha256"] != digest.value || row["choice"]["sha1"] != digest.sha1 {
                return Err("文件已被修改，未使用。请先移走损坏文件。".into());
            }
            transfer.seal().await?;
            return Ok(row.clone());
        }
    }
    let tmp = tempfile::tempdir_in(root).map_err(err)?;
    let (tx, mut rx) = ylmcl_app::download_progress_channel();
    let work = service.fetch_hangar_plugin(&selection, tmp.path(), tx, transfer.control.clone());
    tokio::pin!(work);
    let mut published: Option<std::time::Instant> = None;
    let saved = loop {
        tokio::select! {
            result = &mut work => break result.map_err(err)?,
            Some(update) = rx.recv() => {
                if update.total != Some(update.downloaded) && published.is_some_and(|at| at.elapsed().as_millis() < 150) {
                    continue;
                }
                published = Some(std::time::Instant::now());
                transfer.update(|p| {
                    p.downloaded = update.downloaded;
                    p.total = update.total.or(p.total);
                    p.phase = "downloading";
                });
            }
        }
    };
    transfer.seal().await?;
    if let Some((row, path)) = original {
        if row["choice"]["sha256"] != saved.sha256 || row["choice"]["file_name"] != saved.file_name
        {
            return Err("Hangar 的原发行文件已变化，不会覆盖原下载回执。".into());
        }
        ylmcl_storage::atomic::publish_new_path(
            tempfile::TempPath::try_from_path(tmp.path().join(&saved.file_name)).map_err(err)?,
            &path,
        )
        .map_err(err)?;
        return Ok(row);
    }
    let row = json!({
        "key":key, "title":format!("{} · {}", selection.project_id, selection.version),
        "choice":saved, "at":SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_secs()
    });
    fs::write(
        tmp.path().join("receipt.json"),
        serde_json::to_vec(&row).map_err(err)?,
    )
    .map_err(err)?;
    fs::rename(tmp.path(), root.join(key)).map_err(err)?;
    Ok(row)
}

async fn fetch_file(
    service: &AppService,
    choice: &ServerExtensionChoice,
    directory: &Path,
    transfer: &Transfer<'_>,
) -> Result<(String, PathBuf, Option<String>), String> {
    let (tx, mut rx) = ylmcl_app::download_progress_channel();
    let work =
        service.fetch_server_extension_with_art(choice, directory, tx, transfer.control.clone());
    tokio::pin!(work);
    let mut published: Option<std::time::Instant> = None;
    loop {
        tokio::select! {
            result=&mut work=>return result.map_err(err),
            Some(update)=rx.recv()=>{
                if update.total!=Some(update.downloaded) && published.is_some_and(|at|at.elapsed().as_millis()<150){continue;}
                published=Some(std::time::Instant::now());
                transfer.update(|p|{
                p.downloaded=update.downloaded;
                p.total=update.total.or(p.total);
                p.phase=if p.total==Some(p.downloaded){"checking"}else{"downloading"};
            });}
        }
    }
}
async fn acquire(
    service: &AppService,
    root: &Path,
    choice: ServerExtensionChoice,
    transfer: &Transfer<'_>,
) -> Result<Value, String> {
    let key = key_for(&choice)?;
    if root.join(&key).exists() {
        let (row, path) = receipt(root, &key)?;
        if !path.try_exists().map_err(err)? {
            let repair = tempfile::tempdir_in(root).map_err(err)?;
            let (_, verified, _) = fetch_file(service, &choice, repair.path(), transfer).await?;
            transfer.seal().await?;
            ylmcl_storage::atomic::publish_new_path(
                tempfile::TempPath::try_from_path(verified).map_err(err)?,
                &path,
            )
            .map_err(err)?;
        }
        if sha1_file(&path).await.map_err(err)? != choice.sha1 {
            return Err(
                "这份文件已被修改，未使用。请在「已下载」定位并移走原文件，然后重新下载".into(),
            );
        }
        transfer.seal().await?;
        return Ok(row);
    }
    let temp = tempfile::tempdir_in(root).map_err(err)?;
    let (title, _, icon_url) = fetch_file(service, &choice, temp.path(), transfer).await?;
    transfer.seal().await?;
    let row = json!({"key":key,"title":title,"iconUrl":icon_url,"choice":choice,"at":SystemTime::now().duration_since(UNIX_EPOCH).map_err(err)?.as_secs()});
    fs::write(
        temp.path().join("receipt.json"),
        serde_json::to_vec(&row).map_err(err)?,
    )
    .map_err(err)?;
    fs::rename(temp.path(), root.join(&key)).map_err(err)?;
    Ok(row)
}

async fn item_lease(root: &Path, key: &str) -> Result<FileLease, String> {
    if !valid_key(key) {
        return Err("无效的下载编号".into());
    }
    fs::create_dir_all(root).map_err(err)?;
    metadata(root)?;
    metadata(&root.join(".locks"))?;
    metadata(&root.join(".locks").join(key))?;
    FileLease::try_acquire_async(&root.join(".locks").join(key), false)
        .await
        .map_err(err)?
        .ok_or_else(|| "这份文件正在处理，请稍后重试。".into())
}

async fn remove_download(root: &Path, key: &str, row: &Value, path: &Path) -> Result<(), String> {
    // Move only the files named by our receipt, never recursively delete a user's folder.
    let dir = root.join(key);
    let has_file = path.try_exists().map_err(err)?;
    if has_file && row["choice"]["sha1"] != sha1_file(path).await.map_err(err)? {
        return Err("文件已被修改，未移除。请定位文件并自行保留或移走。".into());
    }
    if fs::read_dir(&dir).map_err(err)?.count() > 1 + usize::from(has_file) {
        return Err("下载目录含有其他文件，未移除。请先定位并移走这些文件。".into());
    }
    let tmp = tempfile::tempdir_in(root).map_err(err)?;
    let payload = tmp.path().join("payload");
    if has_file {
        fs::rename(path, &payload).map_err(err)?;
    }
    if let Err(e) = fs::rename(dir.join("receipt.json"), tmp.path().join("record")) {
        if has_file {
            if let Err(rollback) = fs::rename(&payload, path) {
                let saved = tmp.keep();
                return Err(format!(
                    "移除未完成（{e}）；还原失败（{rollback}），文件保留在 {}",
                    saved.display()
                ));
            }
        }
        return Err(err(e));
    }
    fs::remove_dir(dir).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> ServerExtensionChoice {
        ServerExtensionChoice {
            source: Default::default(),
            project_id: "p".into(),
            file_id: "v".into(),
            game_version: "1.20.1".into(),
            loader: "fabric".into(),
            sha1: "a".repeat(40),
            file_name: "one.jar".into(),
        }
    }

    /// Optional signed, online host → suite acceptance. Never starts the fixture server.
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires a matching signed package, CurseForge credential and network"]
    async fn signed_server_catalog_pages_beyond_109_and_stages_curseforge_mod_and_plugin() {
        use std::io::Write;
        let package =
            PathBuf::from(std::env::var_os("YLMCL_CATALOG_TEST_PACKAGE").expect("signed package"));
        let parent = std::env::var_os("YLMCL_CATALOG_TEST_EVIDENCE");
        let temp = if let Some(path) = &parent {
            tempfile::tempdir_in(path)
        } else {
            tempfile::tempdir()
        }
        .unwrap();
        let data = temp.path().join("data");
        suite_install::install(&data, &package).unwrap();
        let service = AppService::new(ylmcl_app::AppConfig {
            data_dir: Some(data.clone()),
            ..Default::default()
        })
        .unwrap();
        let transfers = CatalogTransfers::default();
        let call = |req| handle(&service, &transfers, data.clone(), req);
        for source in ["modrinth-v2", "curseforge-v1"] {
            let mut seen = std::collections::HashSet::new();
            for offset in (0..=120).step_by(12) {
                let page=call(json!({"op":"extensionSearch","query":{"source":source,"category":"mod","loader":"paper","page":{"offset":offset,"limit":12}}})).await.unwrap();
                if parent.is_some() {
                    fs::write(
                        temp.path().join(format!("{source}-{offset}.json")),
                        serde_json::to_vec(&page).unwrap(),
                    )
                    .unwrap();
                }
                assert_eq!(page["page"]["offset"], offset);
                assert_eq!(page["page"]["has_more"], true);
                for p in page["items"].as_array().unwrap() {
                    seen.insert(p["project_id"].as_str().unwrap().to_owned());
                }
                if offset == 120 {
                    println!(
                        "{source}: {} unique plugins, advertised total {}",
                        seen.len(),
                        page["page"]["total"]
                    );
                }
            }
            assert!(seen.len() > 120);
        }
        for (loader, main_class, term, exact_title, folder) in [
            (
                "fabric",
                "net.fabricmc.installer.ServerLauncher",
                "FerriteCore",
                "FerriteCore (Fabric)",
                "mods",
            ),
            (
                "paper",
                "io.papermc.paperclip.Main",
                "WorldEdit",
                "WorldEdit for Bukkit",
                "plugins",
            ),
        ] {
            let root = temp.path().join(loader);
            fs::create_dir(&root).unwrap();
            let mut jar = zip::ZipWriter::new(fs::File::create(root.join("server.jar")).unwrap());
            for (name, bytes) in [
                (
                    "META-INF/MANIFEST.MF",
                    format!("Main-Class: {main_class}\n").as_str(),
                ),
                (
                    "install.properties",
                    "game-version=1.20.1\nfabric-loader-version=0.16.0\n",
                ),
                ("version.json", r#"{"id":"1.20.1"}"#),
            ] {
                if name == "install.properties" && loader != "fabric" {
                    continue;
                }
                jar.start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                jar.write_all(bytes.as_bytes()).unwrap();
            }
            jar.finish().unwrap();
            let id = relay(&data, json!({"op":"register","root":root})).unwrap()["id"].clone();
            let group = json!({"op":"extensionSearch","query":{"source":"curseforge-v1","category":"mod","search":term,"game_version":"1.20.1","loader":loader}});
            let page = call(group).await.unwrap();
            let project = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["title"] == exact_title)
                .unwrap();
            let files = call(json!({"op":"extensionFiles","query":{"source":"curseforge-v1","project_id":project["project_id"],"game_version":"1.20.1","loader":loader}})).await.unwrap();
            let file = files["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["availability"] == "compatibility_unknown")
                .unwrap();
            let choice = json!({"source":"curseforge-v1","project_id":project["project_id"],"file_id":file["file_id"],"file_name":file["file_name"],"game_version":"1.20.1","loader":loader,"sha1":file["checksum"]["value"]});
            let saved = call(json!({"op":"extensionAcquire","choice":choice,"id":id,"stage":true}))
                .await
                .unwrap();
            let shelf = call(json!({"op":"extensionLibrary"})).await.unwrap();
            assert!(shelf["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["key"] == saved["key"]));
            let pending = relay(&data, json!({"op":"pending","id":id})).unwrap();
            assert_eq!(pending["changes"][0]["choice"], choice);
            assert!(!root
                .join(folder)
                .join(choice["file_name"].as_str().unwrap())
                .exists());
            println!(
                "signed {loader}: {} staged without applying",
                file["file_name"]
            );
        }
        if parent.is_some() {
            println!(
                "isolated signed catalog evidence: {}",
                temp.keep().display()
            );
        }
    }

    #[test]
    fn original_receipt_keys_stay_readable_and_sources_cannot_collide() {
        let raw = r#"{"project_id":"p","file_id":"v","game_version":"1.20.1","loader":"fabric","sha1":"a","file_name":"one.jar"}"#;
        let mut choice: ServerExtensionChoice = serde_json::from_str(raw).unwrap();
        let old_key = hex::encode(Sha256::digest(raw.as_bytes()));
        assert_eq!(key_for(&choice).unwrap(), old_key);
        choice.source = ylmcl_contract::ResourceSource::CurseForge;
        assert_ne!(key_for(&choice).unwrap(), old_key);
    }

    #[tokio::test]
    async fn controls_are_per_attempt_and_cannot_overtake_publication() {
        let state = CatalogTransfers::default();
        let choice = example();
        let first = state.begin(&choice).unwrap();
        state.command(&first.key, 1, "pause").unwrap();
        assert!(first.control.is_paused());
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(25), first.seal())
                .await
                .is_err()
        );
        state.command(&first.key, 1, "resume").unwrap();
        assert!(first.control.ready().await);
        state.command(&first.key, 1, "pause").unwrap();
        state.command(&first.key, 1, "cancel").unwrap();
        assert!(first.seal().await.is_err());
        drop(first);
        let retry = state.begin(&choice).unwrap();
        assert!(state.command(&retry.key, 1, "cancel").is_err());
        retry.seal().await.unwrap();
        assert!(state.command(&retry.key, 2, "cancel").is_err());
        assert!(!retry.control.is_cancelled());
    }

    #[tokio::test]
    async fn removal_only_affects_the_verified_library_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("library");
        let mut choice = example();
        choice.sha1 = ylmcl_storage::sha1_hex(b"sample");
        let key = key_for(&choice).unwrap();
        let dir = root.join(&key);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(&choice.file_name);
        let row = json!({"key":key,"choice":choice,"title":"One"});
        fs::write(dir.join("receipt.json"), row.to_string()).unwrap();
        let installed = tmp.path().join("installed.jar");
        fs::write(&installed, "sample").unwrap();
        fs::write(&path, "edited").unwrap();
        assert!(remove_download(&root, &key, &row, &path).await.is_err());
        assert!(receipt(&root, &key).is_ok());
        fs::write(&path, "sample").unwrap();
        let extra = dir.join("notes.txt");
        fs::write(&extra, "keep").unwrap();
        assert!(remove_download(&root, &key, &row, &path).await.is_err());
        fs::remove_file(extra).unwrap();
        remove_download(&root, &key, &row, &path).await.unwrap();
        assert!(!dir.exists());
        assert_eq!(fs::read(installed).unwrap(), b"sample");
    }

    #[test]
    fn active_state_and_receipts_are_separate_from_live_server_files() {
        let choice = example();
        let state = CatalogTransfers::default();
        let mut activity = state.observe_activity();
        assert!(!activity.has_changed().unwrap());
        let lock = state.begin(&choice).unwrap();
        assert!(activity.has_changed().unwrap());
        activity.borrow_and_update();
        assert!(state.begin(&choice).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let key = key_for(&choice).unwrap();
        let dir = tmp.path().join(&key);
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("receipt.json"),
            json!({"key":key,"choice":choice,"title":"One"}).to_string(),
        )
        .unwrap();
        let mut list = records(tmp.path()).unwrap();
        state.annotate(&mut list).unwrap();
        assert_eq!(list["items"][0]["available"], false);
        assert_eq!(list["active"][0]["name"], "one.jar");
        drop(lock);
        assert!(activity.has_changed().unwrap());
        fs::write(dir.join("one.jar"), "test").unwrap();
        let mut list = records(tmp.path()).unwrap();
        state.annotate(&mut list).unwrap();
        assert_eq!(list["active"], json!([]));
        assert_eq!(list["items"][0]["available"], true);
        assert!(receipt(tmp.path(), "../other").is_err());
    }
}
