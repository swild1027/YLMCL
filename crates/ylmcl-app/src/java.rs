//! Java inventory and selection. External installations remain owned by the user.
use crate::{java_probe, AppConfig, AppService};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use ylmcl_contract::{CommandError, ErrorCode, JavaCandidate, JavaInventory, JavaRuntime};
use ylmcl_storage::FileLease;
pub(crate) type Selection = (PathBuf, i32, String, Vec<JavaCandidate>);

pub(crate) fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, format!("Java：{e}"))
}
pub(crate) fn root(data: &Path) -> PathBuf {
    std::path::absolute(data)
        .unwrap_or_else(|_| data.to_path_buf())
        .join("java")
}
pub(crate) fn lock(data: &Path) -> Result<FileLease, CommandError> {
    FileLease::try_acquire(&root(data).join("inventory.lease"), false)
        .map_err(error)?
        .ok_or_else(|| CommandError::invalid_argument("Java 清单正在更新，请稍后重试。"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp(Vec<(u64, u128)>);
fn stamp(path: &Path) -> Option<Stamp> {
    let home = path.parent()?.parent()?;
    let mut files = vec![path.to_path_buf(), home.join("release")];
    if cfg!(windows) {
        files.extend(
            [
                "bin/server/jvm.dll",
                "bin/client/jvm.dll",
                "jre/bin/server/jvm.dll",
            ]
            .map(|p| home.join(p)),
        );
    }
    Some(Stamp(
        files
            .iter()
            .map(|p| {
                std::fs::metadata(p)
                    .ok()
                    .and_then(|m| {
                        Some((
                            m.len(),
                            m.modified()
                                .ok()?
                                .duration_since(UNIX_EPOCH)
                                .ok()?
                                .as_nanos(),
                        ))
                    })
                    .unwrap_or((0, 0))
            })
            .collect(),
    ))
}
#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    runtime: JavaRuntime,
    stamp: Option<Stamp>,
    probe: bool,
}
#[derive(Default, Serialize, Deserialize)]
struct Index {
    entries: Vec<Entry>,
}

fn read_index(data: &Path) -> Result<Index, CommandError> {
    match std::fs::read(root(data).join("inventory.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(error),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Index::default()),
        Err(e) => Err(error(e)),
    }
}
fn save(data: &Path, index: &Index) -> Result<(), CommandError> {
    ylmcl_storage::write_atomic_blocking(
        root(data).join("inventory.json"),
        &serde_json::to_vec(index).map_err(error)?,
    )
    .map_err(error)
}
pub(crate) fn key(path: &Path) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) {
        let text = path.to_string_lossy().to_lowercase();
        // canonicalize adds a verbatim prefix on Windows. Missing paths must
        // retain the same identity, including during managed-runtime removal.
        if let Some(unc) = text.strip_prefix(r"\\?\unc\") {
            PathBuf::from(format!(r"\\{unc}"))
        } else {
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
    } else {
        path
    }
}
pub(crate) fn exe() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

fn observe(path: PathBuf, source: String, managed_id: Option<String>) -> Entry {
    let stamp = stamp(&path);
    let observation = if path.is_file() {
        java_probe::probe(&path)
    } else {
        Err("no such executable".into())
    };
    let mut runtime = JavaRuntime {
        path,
        source,
        version: None,
        major: None,
        architecture: None,
        vendor: None,
        early_access: false,
        available: false,
        diagnostic: None,
        managed_id,
    };
    match observation {
        Ok(o) => {
            runtime.version = Some(o.version);
            runtime.major = Some(o.major);
            runtime.architecture = Some(o.architecture);
            runtime.vendor = o.vendor;
            runtime.early_access = o.early_access;
            runtime.available = true;
        }
        Err(e) => runtime.diagnostic = Some(e),
    }
    Entry {
        runtime,
        stamp,
        probe: true,
    }
}
fn add_candidate(entries: &mut Vec<Entry>, path: PathBuf, source: &str) {
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let k = key(&path);
    if let Some(existing) = entries.iter_mut().find(|e| key(&e.runtime.path) == k) {
        if source == "manual" && existing.runtime.managed_id.is_none() {
            existing.runtime.source = source.into();
        }
    } else {
        entries.push(Entry {
            runtime: JavaRuntime {
                path,
                source: source.into(),
                version: None,
                major: None,
                architecture: None,
                vendor: None,
                early_access: false,
                available: false,
                diagnostic: None,
                managed_id: None,
            },
            stamp: None,
            probe: true,
        });
    }
}
fn discover(entries: &mut Vec<Entry>) {
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        add_candidate(
            entries,
            PathBuf::from(home).join("bin").join(exe()),
            "JAVA_HOME",
        );
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join(exe());
            if p.is_file() {
                add_candidate(entries, p, "PATH");
            }
        }
    }
    for root in scan_roots() {
        collect(&root, 0, entries);
    }
}
fn scan_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for env in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "USERPROFILE",
    ] {
        if let Some(base) = std::env::var_os(env).map(PathBuf::from) {
            match env {
                "LOCALAPPDATA" => out.push(base.join("Programs")),
                "USERPROFILE" => out.push(base.join(".jdks")),
                _ => {
                    for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "BellSoft"] {
                        out.push(base.join(vendor));
                    }
                }
            }
        }
    }
    out
}
fn collect(root: &Path, depth: usize, entries: &mut Vec<Entry>) {
    if entries.len() >= 64 {
        return;
    }
    let p = root.join("bin").join(exe());
    if p.is_file() {
        add_candidate(entries, p, "scan");
    }
    if depth >= 2 {
        return;
    }
    if let Ok(dirs) = std::fs::read_dir(root) {
        let mut dirs: Vec<_> = dirs
            .flatten()
            .filter_map(|e| e.file_type().ok().filter(|t| t.is_dir()).map(|_| e.path()))
            .collect();
        dirs.sort();
        for dir in dirs {
            collect(&dir, depth + 1, entries);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub release: ylmcl_contract::JavaRelease,
    pub executable: PathBuf,
}
pub(crate) struct Managed {
    pub dir: PathBuf,
    pub id: String,
    pub receipt: Result<Receipt, String>,
}
pub(crate) fn read_receipt(dir: &Path, id: &str) -> Result<Receipt, String> {
    let bytes = std::fs::read(dir.join("receipt.json")).map_err(|e| e.to_string())?;
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if receipt.release.id != id
        || receipt.executable.as_os_str().is_empty()
        || receipt
            .executable
            .components()
            .any(|p| !matches!(p, std::path::Component::Normal(_)))
    {
        return Err("收据的发行身份或可执行文件路径无效。".into());
    }
    Ok(receipt)
}
pub(crate) fn receipts(data: &Path) -> Result<Vec<Managed>, CommandError> {
    let dirs = match std::fs::read_dir(root(data).join("runtimes")) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(error(e)),
    };
    let mut out = Vec::new();
    for entry in dirs {
        let entry = entry.map_err(error)?;
        if !entry.file_type().map_err(error)?.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if crate::java_install::validate_id(&id).is_err() {
            continue;
        }
        let dir = entry.path();
        let receipt = read_receipt(&dir, &id);
        out.push(Managed { dir, id, receipt });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}
fn sync_managed(data: &Path, index: &mut Index) -> Result<(), CommandError> {
    index.entries.retain(|e| e.runtime.managed_id.is_none());
    for managed in receipts(data)? {
        let (path, diagnostic, probe) = match managed.receipt {
            Ok(r) => (managed.dir.join(r.executable), None, true),
            Err(e) => (
                managed.dir,
                Some(format!("Java 收据损坏，请卸载后重新安装：{e}")),
                false,
            ),
        };
        index.entries.push(Entry {
            runtime: JavaRuntime {
                path,
                source: "managed".into(),
                version: None,
                major: None,
                architecture: None,
                vendor: None,
                early_access: false,
                available: false,
                diagnostic,
                managed_id: Some(managed.id),
            },
            stamp: None,
            probe,
        });
    }
    Ok(())
}
pub(crate) fn inspect(path: PathBuf, id: String) -> JavaRuntime {
    observe(path, "managed".into(), Some(id)).runtime
}
fn refresh(entries: &mut [Entry], force: bool) {
    let pending: Vec<_> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.probe && (force || e.stamp != stamp(&e.runtime.path)))
        .map(|(i, e)| (i, e.runtime.clone()))
        .collect();
    // Four workers, stable output order. No thread per discovered executable.
    let cursor = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..pending.len().min(4) {
            let pending = &pending;
            let cursor = &cursor;
            let results = &results;
            scope.spawn(move || loop {
                let n = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some((i, r)) = pending.get(n) else { break };
                let e = observe(r.path.clone(), r.source.clone(), r.managed_id.clone());
                results.lock().unwrap().push((*i, e));
            });
        }
    });
    for (i, e) in results.into_inner().unwrap() {
        entries[i] = e;
    }
}
fn known(data: &Path) -> Result<Index, CommandError> {
    let mut index = read_index(data)?;
    // Reuse observations for managed runtimes whose executable identity is unchanged.
    let mut old: std::collections::HashMap<_, _> = index
        .entries
        .iter()
        .map(|entry| {
            (
                (key(&entry.runtime.path), entry.runtime.managed_id.clone()),
                entry.clone(),
            )
        })
        .collect();
    sync_managed(data, &mut index)?;
    for e in &mut index.entries {
        if e.probe {
            if let Some(cached) = old.remove(&(key(&e.runtime.path), e.runtime.managed_id.clone()))
            {
                *e = cached;
            }
        }
    }
    Ok(index)
}
pub(crate) fn inventory(
    data: &Path,
    scan: bool,
    add: Option<&Path>,
    forget: Option<&Path>,
) -> Result<JavaInventory, CommandError> {
    let _lease = lock(data)?;
    let mut index = known(data)?;
    if let Some(path) = forget {
        let k = key(path);
        index
            .entries
            .retain(|e| !(e.runtime.source == "manual" && key(&e.runtime.path) == k));
    }
    if scan {
        discover(&mut index.entries);
    }
    if let Some(path) = add {
        if !path.is_absolute() {
            return Err(CommandError::invalid_argument(
                "请选择 Java 可执行文件的绝对路径。",
            ));
        }
        let observed = observe(
            std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            "manual".into(),
            None,
        );
        if !observed.runtime.available {
            return Err(CommandError::invalid_argument(
                observed.runtime.diagnostic.unwrap_or_default(),
            ));
        }
        add_candidate(&mut index.entries, observed.runtime.path.clone(), "manual");
        if let Some(e) = index
            .entries
            .iter_mut()
            .find(|e| key(&e.runtime.path) == key(&observed.runtime.path))
        {
            let managed = e.runtime.managed_id.clone();
            *e = observed;
            e.runtime.managed_id = managed;
            if e.runtime.managed_id.is_some() {
                e.runtime.source = "managed".into();
            }
        }
    }
    refresh(&mut index.entries, scan);
    save(data, &index)?;
    Ok(JavaInventory {
        runtimes: index.entries.into_iter().map(|e| e.runtime).collect(),
    })
}

pub(crate) fn select(
    config: &AppConfig,
    explicit: Option<&Path>,
    major: i32,
) -> Result<Selection, CommandError> {
    let mut runtimes = if let Some(path) = explicit {
        vec![observe(path.to_path_buf(), "explicit --java".into(), None).runtime]
    } else if let Some(data) = config.data_dir.as_deref() {
        let mut index = known(data)?;
        refresh(&mut index.entries, false);
        if index.entries.iter().any(|e| matches(&e.runtime, major)) {
            index.entries.into_iter().map(|e| e.runtime).collect()
        } else {
            inventory(data, true, None, None)?.runtimes
        }
    } else {
        let mut entries = Vec::new();
        discover(&mut entries);
        refresh(&mut entries, false);
        entries.into_iter().map(|e| e.runtime).collect()
    };
    let chosen = runtimes.iter().position(|r| matches(r, major));
    let selected = chosen.map(|i| runtimes[i].clone());
    let candidates = runtimes
        .drain(..)
        .map(|r| JavaCandidate {
            path: r.path,
            source: r.source,
            major: r.major,
            note: r.diagnostic.unwrap_or_else(|| {
                format!(
                    "Java {}, architecture {}",
                    r.version.unwrap_or_default(),
                    r.architecture.unwrap_or_default()
                )
            }),
        })
        .collect::<Vec<_>>();
    if let Some(r) = selected {
        return Ok((r.path, major, r.source, candidates));
    }
    let detail = candidates
        .iter()
        .take(8)
        .map(|r| format!("{} ({}: {})", r.path.display(), r.source, r.note))
        .collect::<Vec<_>>()
        .join("; ");
    Err(CommandError::new(
        if explicit.is_some() {
            ErrorCode::InvalidArgument
        } else {
            ErrorCode::JavaNotFound
        },
        format!("no Java {major} runtime answered; inspect: {detail}"),
    ))
}
fn matches(r: &JavaRuntime, major: i32) -> bool {
    r.available
        && r.major == Some(major)
        && r.architecture.as_deref() == Some(std::env::consts::ARCH)
        && (!r.early_access || r.source == "explicit --java")
}

pub(crate) fn runtime_lease(
    data: Option<&Path>,
    path: &Path,
) -> Result<Option<FileLease>, CommandError> {
    let Some(data) = data else { return Ok(None) };
    let managed_root = key(&root(data).join("runtimes"));
    let resolved = key(path);
    let Ok(relative) = resolved.strip_prefix(&managed_root) else {
        return Ok(None);
    };
    let id = relative
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .ok_or_else(|| error("无效受管路径"))?;
    crate::java_install::validate_id(id)?;
    let lease = FileLease::try_acquire(&crate::java_install::lease_path(data, id), true)
        .map_err(error)?
        .ok_or_else(|| CommandError::invalid_argument("该 Java 正在安装或卸载，请重试。"))?;
    if !path.is_file() {
        return Err(error("Java 可执行文件已被移除，请重新选择。"));
    }
    Ok(Some(lease))
}

impl AppService {
    pub async fn java_inventory(&self, scan: bool) -> Result<JavaInventory, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || inventory(&data, scan, None, None))
            .await
            .map_err(error)?
    }
    pub async fn add_java(&self, path: PathBuf) -> Result<JavaInventory, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || inventory(&data, false, Some(&path), None))
            .await
            .map_err(error)?
    }
    pub async fn forget_java(&self, path: PathBuf) -> Result<JavaInventory, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || inventory(&data, false, None, Some(&path)))
            .await
            .map_err(error)?
    }
}
