//! Turn one reviewed Prism / MultiMC installation into an independent
//! prepared pack. A preview does not create an archive, task or instance.
//! The source is never passed to a shell, launcher or game process.
use super::{prism, LocalPack, PackFormat};
use crate::{
    job::Job,
    player,
    storage_center::{self, Area},
    version_pools::discovery,
    AppService,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use ylmcl_contract::{
    CommandError, ImportModpackRequest, ImportModpackResponse, PrismCopyPreview, PrismCopyRequest,
};
use ylmcl_core::SafeRelativePath;
use ylmcl_orchestrator::zip::{PackArchive, MAX_UNPACKED_BYTES};
use ylmcl_storage::{deployment::available_space, directory_identity};

type Result<T> = std::result::Result<T, CommandError>;
fn invalid(message: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(message.to_string())
}
fn changed() -> CommandError {
    invalid("原实例的内容或位置已改变，请返回游戏库重新预览。")
}
fn cancelled() -> CommandError {
    crate::source::cancellation_error("已取消独立副本导入。")
}

fn check_locations(data: &Path, root: &Path, destination: &Path) -> Result<()> {
    if !discovery::local_absolute(root)
        || !discovery::ordinary_path(root)
        || root
            .components()
            .any(|v| v == std::path::Component::ParentDir)
    {
        return Err(invalid(
            "请选择实际存在的本机 Prism 或 MultiMC 实例文件夹。",
        ));
    }
    let source = crate::java::literal_key(&fs::canonicalize(root).map_err(invalid)?);
    for location in [data, destination] {
        let base = existing_parent(location)?;
        let actual = fs::canonicalize(base)
            .map_err(invalid)?
            .join(location.strip_prefix(base).map_err(invalid)?);
        if crate::java::literal_key(&actual).starts_with(&source) {
            return Err(invalid(
                "YLMCL 的资料或副本位置在原实例内。请先在存储中心选择独立位置。",
            ));
        }
    }
    Ok(())
}

fn existing_parent(path: &Path) -> Result<&Path> {
    for p in path.ancestors() {
        if p.try_exists().map_err(invalid)? {
            return Ok(p);
        }
    }
    Err(invalid("副本所在磁盘不可用。"))
}

pub(crate) fn validate(data: &Path, request: &PrismCopyRequest) -> Result<()> {
    if request.name.trim().is_empty()
        || request.name.len() > 256
        || request.name.chars().any(char::is_control)
        || request.fingerprint.len() != 64
        || !request.fingerprint.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid("请重新确认副本名称和导入预览。"));
    }
    if storage_center::active(data, Area::Instances)? != request.destination {
        return Err(invalid("新游戏的存储位置已改变，请重新预览。"));
    }
    check_locations(data, &request.source, &request.destination)
}

#[derive(Default)]
struct Inventory {
    root: PathBuf,
    files: BTreeMap<String, u64>,
    // Metadata parsed for the preview must match the bytes in its digest.
    descriptors: BTreeMap<String, [u8; 32]>,
    // Existing save locks are held for the duration of each source read.
    locks: Vec<File>,
    total: u64,
    temporary: u64,
    excluded: u64,
    worlds: u64,
    mods: u64,
    contents: u64,
    groups: BTreeMap<String, (u64, u64)>,
}

fn omitted(game_path: &str) -> bool {
    let mut parts = game_path.split('/');
    let first = parts.next().unwrap_or_default().to_ascii_lowercase();
    let leaf = game_path.rsplit('/').next().unwrap_or_default();
    matches!(
        first.as_str(),
        "logs"
            | "crash-reports"
            | "natives"
            | ".ylmcl"
            | ".ylmcl-download-cache"
            | "launcher_accounts.json"
            | "launcher_accounts_microsoft_store.json"
            | "launcher_profiles.json"
            | "launcher_profiles_microsoft_store.json"
            | "accounts.json"
            | "auth.json"
            | "usercache.json"
    ) || leaf.eq_ignore_ascii_case("session.lock")
        || (first == "saves" && leaf.eq_ignore_ascii_case("session.lock_old"))
}

impl Inventory {
    fn collect(root: &Path, check: &impl Fn() -> Result<()>) -> Result<Self> {
        let mut result = Self {
            root: root.to_owned(),
            temporary: 4096,
            ..Default::default()
        };
        let mut folders = vec![String::new()];
        let mut game = None;
        let mut names = BTreeSet::new();
        while let Some(folder) = folders.pop() {
            check()?;
            let path = player::checked_under(root, Path::new(&folder))?;
            for entry in fs::read_dir(&path).map_err(invalid)? {
                check()?;
                let entry = entry.map_err(invalid)?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| invalid("有无法表示的文件名，未创建副本。"))?;
                let relative = if folder.is_empty() {
                    if matches!(
                        name.to_ascii_lowercase().as_str(),
                        "minecraft" | ".minecraft" | "patches" | "libraries"
                    ) && name != name.to_ascii_lowercase()
                    {
                        return Err(invalid("实例文件夹的大小写与原启动器格式不同。为防止漏掉游戏内容，请用原启动器导出。"));
                    }
                    if !matches!(
                        name.as_str(),
                        "mmc-pack.json"
                            | "instance.cfg"
                            | "minecraft"
                            | ".minecraft"
                            | "patches"
                            | "libraries"
                    ) && !name.ends_with(".png")
                    {
                        result.excluded += 1;
                        continue;
                    }
                    name
                } else {
                    format!("{folder}/{name}")
                };
                let game_path = relative
                    .strip_prefix("minecraft/")
                    .or_else(|| relative.strip_prefix(".minecraft/"));
                if game_path.is_some_and(omitted) {
                    result.excluded += 1;
                    continue;
                }
                SafeRelativePath::parse(&relative).map_err(invalid)?;
                if relative.len() > u16::MAX as usize || !names.insert(relative.to_lowercase()) {
                    return Err(invalid("副本中有重名或过长的路径。"));
                }
                // Bound central-directory memory just like the personal ZIP exporter.
                if names.len() > 250_000 {
                    return Err(invalid(
                        "源文件和文件夹超过 250,000 项，请先分开导出大世界。",
                    ));
                }
                let metadata = fs::symlink_metadata(entry.path()).map_err(invalid)?;
                if !discovery::ordinary(&metadata) {
                    return Err(invalid(format!(
                        "「{relative}」是链接或云端占位文件，无法确认独立副本的内容。"
                    )));
                }
                if metadata.is_dir() {
                    if matches!(relative.as_str(), "minecraft" | ".minecraft")
                        && game.replace(relative.clone()).is_some()
                    {
                        return Err(invalid("实例里同时有 minecraft 和 .minecraft，无法确定使用哪一份。请从原启动器导出。"));
                    }
                    if game_path
                        .and_then(|p| p.split_once('/'))
                        .is_some_and(|(section, slot)| {
                            section.eq_ignore_ascii_case("saves") && !slot.contains('/')
                        })
                    {
                        if let Some(lock) = player::world_lock(&entry.path())? {
                            result.locks.push(lock);
                        }
                    }
                    folders.push(relative);
                    continue;
                }
                if matches!(
                    relative.as_str(),
                    "minecraft" | ".minecraft" | "patches" | "libraries"
                ) {
                    return Err(invalid(
                        "原实例的游戏或组件路径不是文件夹，请核对原启动器目录。",
                    ));
                }
                if !metadata.is_file() {
                    return Err(invalid(format!("无法复制非常规文件「{relative}」。")));
                }
                result.total = result
                    .total
                    .checked_add(metadata.len())
                    .filter(|b| *b <= MAX_UNPACKED_BYTES)
                    .ok_or_else(|| {
                        invalid("这份实例超过当前整合包导入的 16 GiB 上限。原文件没有改动。")
                    })?;
                result.temporary += metadata.len() + 512 + 2 * relative.len() as u64;
                let group = match game_path
                    .map(|p| p.split('/').next().unwrap_or_default().to_ascii_lowercase())
                    .as_deref()
                {
                    None => "版本、加载器与图标",
                    Some("mods") => "模组",
                    Some("saves") => "世界与进度",
                    Some("screenshots") => "截图",
                    Some("resourcepacks" | "shaderpacks") => "资源包与光影",
                    Some("config" | "defaultconfigs" | "scripts" | "kubejs" | "options.txt") => {
                        "配置与脚本"
                    }
                    Some(_) => "其他游戏文件",
                };
                let part = result.groups.entry(group.to_owned()).or_default();
                part.0 += 1;
                part.1 += metadata.len();
                if let Some(path) = game_path {
                    let path = path.to_ascii_lowercase();
                    result.contents += 1;
                    if path.starts_with("saves/")
                        && path.ends_with("/level.dat")
                        && path.split('/').count() == 3
                    {
                        result.worlds += 1;
                    }
                    if path.starts_with("mods/") && path.ends_with(".jar") {
                        result.mods += 1;
                    }
                }
                result.files.insert(relative, metadata.len());
            }
        }
        Ok(result)
    }

    fn open(&self, name: &str) -> Result<File> {
        let path = player::checked_under(&self.root, Path::new(name))?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.custom_flags(0x0020_0000).share_mode(1);
        }
        let file = options
            .open(path)
            .map_err(|e| invalid(format!("无法读取「{name}」。请先关闭使用它的游戏。{e}")))?;
        let meta = file.metadata().map_err(invalid)?;
        if !meta.is_file()
            || !discovery::ordinary(&meta)
            || self.files.get(name) != Some(&meta.len())
        {
            return Err(changed());
        }
        Ok(file)
    }

    fn plan(&mut self, data: &Path) -> Result<LocalPack> {
        let plan =
            prism::identify(self)?.ok_or_else(|| invalid("缺少 Prism 或 MultiMC 的组件清单。"))?;
        let policy = crate::instances::launcher_isolation_policy(data)?;
        super::check_import_layout(policy, plan.plan.loader.is_some(), false).map_err(|_| {
            invalid("当前版本隔离方式无法保留这份实例的原有布局。请先核对启动器里的版本隔离设置。")
        })?;
        Ok(plan)
    }
}

impl prism::Input for Inventory {
    fn names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
    fn contains(&self, name: &str) -> bool {
        self.files.contains_key(name)
    }
    fn read_optional(
        &mut self,
        name: &str,
        limit: usize,
    ) -> std::result::Result<Option<Vec<u8>>, String> {
        let Some(&size) = self.files.get(name) else {
            return Ok(None);
        };
        if size > limit as u64 {
            return Err(format!("「{name}」超过元数据大小限制。"));
        }
        let mut bytes = Vec::with_capacity(size as usize);
        self.open(name)
            .map_err(|e| e.message)?
            .take(size + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 != size {
            return Err(changed().message);
        }
        self.descriptors
            .insert(name.to_string(), Sha256::digest(&bytes).into());
        Ok(Some(bytes))
    }
}

fn available(destination: &Path) -> Option<u64> {
    available_space(existing_parent(destination).ok()?)
        .ok()
        .flatten()
}

impl Inventory {
    /// Bind the preview to logical source bytes. During confirmation hash the
    /// very same stream that goes into the private, uncompressed snapshot.
    fn transfer(
        &self,
        destination: &Path,
        mut output: Option<&mut zip::ZipWriter<File>>,
        mut progress: impl FnMut(u64),
        check: &impl Fn() -> Result<()>,
    ) -> Result<String> {
        let mut digest = Sha256::new();
        let root_id = directory_identity(&self.root)
            .map_err(invalid)?
            .ok_or_else(changed)?;
        digest.update(
            serde_json::to_vec(&("prism-copy-v1", &self.root, root_id, destination))
                .map_err(invalid)?,
        );
        let mut buf = vec![0u8; 256 * 1024];
        let mut total = 0;
        for (name, &size) in &self.files {
            check()?;
            let mut source = self.open(name)?;
            if let Some(out) = output.as_deref_mut() {
                let opt = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .last_modified_time(zip::DateTime::default())
                    .large_file(size >= u32::MAX as u64);
                out.start_file(name, opt).map_err(invalid)?;
            }
            let mut hash = Sha256::new();
            let mut copied = 0;
            loop {
                check()?;
                let n = source.read(&mut buf).map_err(invalid)?;
                if n == 0 {
                    break;
                }
                copied += n as u64;
                total += n as u64;
                if copied > size {
                    return Err(changed());
                }
                hash.update(&buf[..n]);
                if let Some(out) = output.as_deref_mut() {
                    out.write_all(&buf[..n]).map_err(invalid)?;
                    progress(total);
                }
            }
            let sum: [u8; 32] = hash.finalize().into();
            if copied != size
                || self
                    .descriptors
                    .get(name)
                    .is_some_and(|known| *known != sum)
            {
                return Err(changed());
            }
            digest.update((name.len() as u64).to_le_bytes());
            digest.update(name.as_bytes());
            digest.update(size.to_le_bytes());
            digest.update(sum);
        }
        if directory_identity(&self.root).map_err(invalid)? != Some(root_id) {
            return Err(changed());
        }
        Ok(hex::encode(digest.finalize()))
    }

    fn space(&self, free: Option<u64>) -> Result<()> {
        if free.is_some_and(|bytes| bytes < self.total + self.temporary) {
            return Err(invalid(
                "副本和临时文件所需空间超过当前可用容量。可在存储中心调整新游戏的位置。",
            ));
        }
        Ok(())
    }
}

pub(crate) fn preview(data: &Path, root: &Path, stop: &AtomicBool) -> Result<PrismCopyPreview> {
    let destination = storage_center::active(data, Area::Instances)?;
    check_locations(data, root, &destination)?;
    let checkpoint = || {
        if stop.load(Ordering::Relaxed) {
            Err(cancelled())
        } else {
            Ok(())
        }
    };
    let mut tree = Inventory::collect(root, &checkpoint)?;
    let free = available(&destination);
    let mut view = PrismCopyPreview {
        name: root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Minecraft")
            .to_owned(),
        minecraft: None,
        loader: None,
        files: tree.files.len() as u64,
        bytes: tree.total,
        worlds: tree.worlds,
        mods: tree.mods,
        excluded: tree.excluded,
        groups: tree.groups.clone(),
        temporary_bytes: tree.temporary,
        available_bytes: free,
        problem: None,
        warnings: Vec::new(),
        request: None,
    };
    let plan = match tree.plan(data) {
        Ok(pack) => pack,
        Err(e) => {
            view.problem = Some(e.message);
            return Ok(view);
        }
    };
    if let Some(name) = plan
        .name
        .filter(|v| !v.trim().is_empty() && v.len() < 196 && !v.chars().any(char::is_control))
    {
        view.name = name;
    }
    view.minecraft = Some(plan.plan.minecraft);
    view.loader = plan.plan.loader.map(|l| format!("{} {}", l.id, l.version));
    if let Some(skipped) = plan.overrides.skipped_launch {
        view.warnings.push(skipped.notice());
    }
    if plan.overrides.prism_patch.is_some() {
        view.warnings
            .push("有本地启动补丁，副本会沿用兼容的组件定义。请在启动前核实来源。".into());
    }
    if tree.contents == 0 {
        view.warnings
            .push("只发现版本定义，未发现游戏目录中的文件。".into());
    }
    if let Err(e) = tree.space(free) {
        view.problem = Some(e.message);
        return Ok(view);
    }
    let fingerprint = tree.transfer(&destination, None, |_| {}, &checkpoint)?;
    view.request = Some(PrismCopyRequest {
        source: root.to_owned(),
        destination,
        name: format!("{} · 副本", view.name),
        fingerprint,
    });
    Ok(view)
}

/// Only the confirmed task creates a temporary file. The OS removes it when
/// the private handle closes, also on early return or process exit.
fn take_snapshot(data: &Path, request: &PrismCopyRequest, job: &Job) -> Result<PackArchive> {
    let storage = job.pack_root(data)?;
    let target = storage.pack_root(data)?;
    if target != request.destination {
        return Err(changed());
    }
    check_locations(data, &request.source, target)?;
    let rt = tokio::runtime::Handle::current();
    let checkpoint = || {
        if job.cancel.is_paused() {
            rt.block_on(job.checkpoint())?;
        }
        if job.cancel.is_cancelled() {
            return Err(cancelled());
        }
        Ok(())
    };
    let mut tree = Inventory::collect(&request.source, &checkpoint)?;
    tree.plan(data)?;
    tree.space(available(target))?;
    checkpoint()?;
    let temporary = tempfile::tempfile_in(target).map_err(invalid)?;
    let mut writer = zip::ZipWriter::new(temporary);
    job.byte_progress("reading_manifest", 0, Some(tree.total));
    let fingerprint = tree.transfer(
        target,
        Some(&mut writer),
        |n| job.byte_progress("reading_manifest", n, Some(tree.total)),
        &checkpoint,
    )?;
    if request.fingerprint != fingerprint {
        return Err(changed());
    }
    checkpoint()?;
    let file = writer.finish().map_err(invalid)?;
    drop(tree);
    PackArchive::from_snapshot(file).map_err(invalid)
}

pub(crate) async fn import(
    service: &AppService,
    job: &Arc<Job>,
    request: PrismCopyRequest,
) -> Result<ImportModpackResponse> {
    let data = service.require_data_dir()?.to_owned();
    let source = request.clone();
    let work = job.clone();
    job.set_phase("reading_manifest");
    let (archive, pack) = tokio::task::spawn_blocking(move || {
        let mut archive = take_snapshot(&data, &source, &work)?;
        let pack = prism::identify(&mut archive)?.ok_or_else(changed)?;
        Ok::<_, CommandError>((archive, pack))
    })
    .await
    .map_err(invalid)??;
    job.checkpoint().await?;
    job.finish_stage("reading_manifest");
    let pack_request = ImportModpackRequest {
        path: request.source,
        name: Some(request.name),
        keep_repair_materials: Some(false),
        java: None,
        update_from: None,
    };
    super::import_plan(
        service,
        job,
        service.require_data_dir()?,
        pack_request,
        Some(archive),
        pack,
        PackFormat::Prism,
    )
    .await
}

#[cfg(test)]
mod tests;
