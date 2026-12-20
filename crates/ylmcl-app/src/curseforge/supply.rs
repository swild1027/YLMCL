//! Only manifest-pinned, file-sized artifacts are eligible. No generated CDN
//! routes, replacement versions, or writes to donor games or browser downloads.
use crate::{job::Job, source::cancellation_error, AppService};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use ylmcl_contract::{CommandError, ErrorCode, PackRequirement as Need};
use ylmcl_download::{CancelToken, DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_storage::{atomic::AtomicFile, jar_index::file_stamp, Integrity};

#[derive(Default)]
struct State {
    remaining: Vec<Need>,
    feedback: Option<String>,
    dropped: Vec<PathBuf>,
}
#[derive(Default)]
pub(crate) struct Inbox {
    inner: Mutex<State>,
    wake: tokio::sync::Notify,
}
impl Inbox {
    pub(crate) fn snapshot(&self) -> (Vec<Need>, Option<String>) {
        let state = self.inner.lock().unwrap();
        (state.remaining.clone(), state.feedback.clone())
    }
    pub(crate) fn clear(&self) {
        *self.inner.lock().unwrap() = State::default();
    }
    fn show(&self, files: &[Need], note: Option<String>) {
        let mut state = self.inner.lock().unwrap();
        state.remaining = files.to_vec();
        state.feedback = note;
    }
}
impl AppService {
    /// One explicit delivery to one live attempt. Never buffer a path for a retry.
    pub fn supply_pack_files(
        &self,
        task: &str,
        execution: &str,
        paths: Vec<PathBuf>,
    ) -> Result<(), CommandError> {
        let job = self.tasks.get(task)?;
        if !job.is_live()
            || job.is_finished()
            || job.task_summary().execution_id != execution
            || job.cancel.is_cancelled()
        {
            return Err(CommandError::invalid_argument(
                "任务已经变化，请重新打开任务。",
            ));
        }
        let mut state = job.supplies.inner.lock().unwrap();
        if state.remaining.is_empty() {
            return Err(CommandError::invalid_argument("这次安装已无需补充文件。"));
        }
        if paths.is_empty()
            || paths.len() + state.dropped.len() > 256
            || paths.iter().any(|p| !p.is_absolute())
        {
            return Err(CommandError::invalid_argument(
                "请一次选择 1 至 256 个文件。",
            ));
        }
        state.dropped.extend(paths);
        state.feedback = Some(
            if job.phase() == "awaiting_files" {
                "正在核对文件内容…"
            } else {
                "已收到文件，其他依赖下载完成后核对。"
            }
            .into(),
        );
        job.supplies.wake.notify_one();
        Ok(())
    }
}

fn failure(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("无法写入整合包文件：{e}"))
}
fn ordinary(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(m) & 0x400 != 0 {
        return false;
    }
    !m.is_symlink()
}

/// Bound enumeration to installed resource roots. Inspect names and lengths
/// before any content reads. The same bytes may have a translated filename.
fn candidates(
    data: Option<PathBuf>,
    downloads: PathBuf,
    files: &[Need],
    cancel: &CancelToken,
) -> Vec<PathBuf> {
    let mut dirs = HashSet::new();
    if let Some(data) = data {
        if let Ok(games) = crate::instances::load_registry(&data) {
            let kinds: HashSet<_> = files
                .iter()
                .filter_map(|n| n.path.split_once('/').map(|v| v.0))
                .collect();
            for game in games.instances {
                if cancel.is_cancelled() {
                    return vec![];
                }
                let Ok(loc) = crate::resource_install::ResourceDirs::for_instance(&game) else {
                    continue;
                };
                for kind in &kinds {
                    dirs.insert(loc.writable.join(kind));
                }
            }
        }
    }
    if downloads.is_absolute() {
        dirs.insert(downloads);
    }
    let sizes: HashSet<_> = files.iter().map(|n| n.size).collect();
    let mut out = vec![];
    for dir in dirs {
        if !std::fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && ordinary(&m)) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.is_cancelled() || out.len() >= 4096 {
                return out;
            }
            let path = entry.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jar" | "zip"))
            {
                continue;
            }
            if entry
                .metadata()
                .is_ok_and(|m| m.is_file() && ordinary(&m) && sizes.contains(&m.len()))
            {
                out.push(path);
            }
        }
    }
    out
}

pub(crate) struct Delivery<'a> {
    pub service: &'a AppService,
    pub job: &'a Job,
    pub cancel: &'a CancelToken,
    pub cache: Option<&'a Path>,
    pub game: &'a Path,
    pub download: &'a DownloadManager,
}
impl Delivery<'_> {
    async fn check(&self) -> Result<(), CommandError> {
        if self.cancel.ready().await {
            Ok(())
        } else {
            Err(cancellation_error("while checking pack files"))
        }
    }
    // Verify again on the atomic copy. Replacing a file during a scan
    // cannot put different bytes into the candidate.
    async fn accept(&self, n: &Need, source: &Path, remember: bool) -> Result<bool, CommandError> {
        self.check().await?;
        if !tokio::fs::symlink_metadata(source)
            .await
            .is_ok_and(|m| m.is_file() && ordinary(&m) && m.len() == n.size)
        {
            return Ok(false);
        }
        let Ok(input) = tokio::fs::File::open(source).await else {
            return Ok(false);
        };
        use tokio::io::AsyncReadExt;
        let target = self.game.join(&n.path);
        let mut output = AtomicFile::create(
            &target,
            Integrity::sha1(&n.sha1, Some(n.size)).map_err(failure)?,
        )
        .await
        .map_err(failure)?;
        let mut input = input.take(n.size.saturating_add(1));
        tokio::select! {
            _=self.cancel.wait()=>return Err(cancellation_error("while copying a pack file")),
            result=output.copy_from(&mut input)=>{result.map_err(failure)?;}
        }
        self.check().await?;
        output.commit().await.map_err(failure)?;
        if remember {
            if let Some(cache) = self.cache {
                // The imported copy is already verified. Cache admission is optional.
                let _ = self
                    .download
                    .admit_local_fingerprint(
                        cache,
                        &target,
                        &n.sha1,
                        n.size,
                        self.cancel,
                        self.service.config.cache_lock_timeout,
                    )
                    .await;
            }
        }
        Ok(true)
    }
    async fn match_files(
        &self,
        needs: &mut Vec<Need>,
        paths: Vec<PathBuf>,
        seen: &mut BTreeMap<PathBuf, String>,
    ) -> Result<(), CommandError> {
        for path in paths {
            if needs.is_empty() {
                break;
            }
            self.check().await?;
            let Ok(meta) = tokio::fs::symlink_metadata(&path).await else {
                continue;
            };
            if !ordinary(&meta) || !meta.is_file() || !needs.iter().any(|n| n.size == meta.len()) {
                continue;
            }
            let stamp = file_stamp(&path);
            if stamp.is_some() && seen.get(&path) == stamp.as_ref() {
                continue;
            }
            let Ok(actual) = ylmcl_storage::sha1_file(&path).await else {
                continue;
            };
            if let Some(stamp) = stamp {
                seen.insert(path.clone(), stamp);
            }
            for i in (0..needs.len()).rev() {
                if needs[i].sha1 == actual && self.accept(&needs[i], &path, true).await? {
                    needs.remove(i);
                }
            }
        }
        Ok(())
    }
    pub(crate) async fn automatic(&self, mut needs: Vec<Need>) -> Result<Vec<Need>, CommandError> {
        if needs.is_empty() {
            return Ok(needs);
        }
        // An archive may already include the pinned file as an override.
        for i in (0..needs.len()).rev() {
            self.check().await?;
            let n = &needs[i];
            let path = self.game.join(&n.path);
            if tokio::fs::symlink_metadata(&path)
                .await
                .is_ok_and(|m| ordinary(&m) && m.is_file() && m.len() == n.size)
                && ylmcl_storage::sha1_file(&path)
                    .await
                    .is_ok_and(|h| h == n.sha1)
            {
                needs.remove(i);
            }
        }
        if let Some(cache) = self.cache.filter(|_| !needs.is_empty()) {
            let lease = ylmcl_download::hold_cache_use(cache, self.cancel)
                .await
                .map_err(failure)?;
            for i in (0..needs.len()).rev() {
                self.check().await?;
                let n = &needs[i];
                if let Some(blob) = self
                    .download
                    .verified_cache_hit(&lease, &n.sha1, Some(n.size))
                    .await
                {
                    if self.accept(n, blob.path(), false).await? {
                        needs.remove(i);
                    }
                }
            }
        }
        if !needs.is_empty() {
            let data = self.service.config.data_dir.clone();
            let downloads = self.service.config.pack_inbox.clone().unwrap_or_default();
            let files = needs.clone();
            let cancel = self.cancel.clone();
            let paths =
                tokio::task::spawn_blocking(move || candidates(data, downloads, &files, &cancel))
                    .await
                    .map_err(failure)?;
            self.match_files(&mut needs, paths, &mut BTreeMap::new())
                .await?;
        }
        if !needs.is_empty() {
            // Only public digests supplied by CurseForge leave the computer.
            let wanted = needs.iter().map(|n| (n.sha1.clone(), n.size)).collect();
            let urls = tokio::select! {
                _=self.cancel.wait()=>return Err(cancellation_error("while looking up pack files")),
                res=tokio::time::timeout(Duration::from_secs(10),crate::managed_sharing::lookup_modrinth_artifacts(self.service,&wanted))=>res.ok().and_then(Result::ok).unwrap_or_default()
            };
            for i in (0..needs.len()).rev() {
                self.check().await?;
                let n = &needs[i];
                let Some(url) = urls.get(&n.sha1) else {
                    continue;
                };
                let spec = DownloadSpec::new([url.as_str()], &n.sha1, Some(n.size));
                let target = self.game.join(&n.path);
                let opts = DownloadOptions {
                    cancel: Some(self.cancel.clone()),
                    max_bytes: Some(n.size),
                    ..Default::default()
                };
                let ok = if let Some(cache) = self.cache {
                    self.download
                        .copy_cached(
                            cache,
                            &spec,
                            &target,
                            opts,
                            self.service.config.cache_lock_timeout,
                            self.service.config.keep_resumable_parts,
                        )
                        .await
                        .is_ok()
                } else {
                    self.download.download(&spec, &target, opts).await.is_ok()
                };
                if ok {
                    needs.remove(i);
                }
            }
        }
        self.check().await?;
        self.job.supplies.show(&needs, None);
        self.job.notify_control_change();
        Ok(needs)
    }

    pub(crate) async fn wait(
        &self,
        mut needs: Vec<Need>,
        total: usize,
    ) -> Result<(), CommandError> {
        if needs.is_empty() {
            return Ok(());
        }
        let Some(dir) = self.service.config.pack_inbox.as_ref() else {
            return Err(CommandError::invalid_argument("需要手动补齐整合包文件。"));
        };
        let inbox = &self.job.supplies;
        let initial = needs.len();
        self.job.set_phase("awaiting_files");
        self.job.notify_control_change();
        let mut seen = BTreeMap::new();
        // Keep only exact expected paths. One bounded blocking dispatch per
        // check, independent of the number of missing files. A quiet tick
        // must not recreate the UI list, feedback or stage strings.
        let watched = |files: &[Need]| {
            files
                .iter()
                .filter_map(|n| Path::new(&n.path).file_name().map(|name| dir.join(name)))
                .collect::<Vec<_>>()
        };
        let mut watch = if dir.is_absolute() {
            watched(&needs)
        } else {
            Vec::new()
        };
        self.job.stage_count(
            "processing_files",
            (total - initial) as u64,
            total as u64,
            "files",
        );
        self.job
            .stage_count("awaiting_files", 0, initial as u64, "files");
        loop {
            self.check().await?;
            let before = needs.len();
            let mut paths = std::mem::take(&mut inbox.inner.lock().unwrap().dropped);
            let explicit = !paths.is_empty();
            if explicit {
                seen.clear();
            } else if !watch.is_empty() {
                let token = self.cancel.clone();
                (watch, paths) = tokio::task::spawn_blocking(move || {
                    let found = watch
                        .iter()
                        .take_while(|_| !token.is_cancelled())
                        .filter(|p| {
                            std::fs::symlink_metadata(p).is_ok_and(|m| ordinary(&m) && m.is_file())
                        })
                        .cloned()
                        .collect();
                    (watch, found)
                })
                .await
                .map_err(failure)?;
            }
            let previously_checked = seen.len();
            self.match_files(&mut needs, paths, &mut seen).await?;
            if needs.len() != before {
                if dir.is_absolute() {
                    watch = watched(&needs);
                }
                inbox.show(
                    &needs,
                    Some(format!("已核对 {} 个文件。", initial - needs.len())),
                );
                self.job.stage_count(
                    "processing_files",
                    (total - needs.len()) as u64,
                    total as u64,
                    "files",
                );
                self.job.stage_count(
                    "awaiting_files",
                    (initial - needs.len()) as u64,
                    initial as u64,
                    "files",
                );
                self.job.notify_control_change();
                if needs.is_empty() {
                    return Ok(());
                }
            } else if explicit || seen.len() > previously_checked {
                inbox.inner.lock().unwrap().feedback =
                    Some("文件与清单不符或还没下载完。请核对版本，文件名可以不同。".into());
                self.job.notify_control_change();
            }
            tokio::select! {
                _=self.cancel.wait()=>return Err(cancellation_error("while waiting for pack files")),
                _=inbox.wake.notified()=>{},
                _=tokio::time::sleep(Duration::from_secs(3)),if dir.is_absolute()=>{}
            }
        }
    }
}
