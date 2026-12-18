//! Java inventory and selection.
use crate::{java_probe, AppConfig, AppService};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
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
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    runtime: JavaRuntime,
    stamp: Option<Stamp>,
    probe: bool,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Index {
    schema_version: u32,
    entries: Vec<Entry>,
    last_discovery: Option<Discovery>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            schema_version: 1,
            entries: Vec::new(),
            last_discovery: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Discovery {
    at_unix_secs: u64,
    roots: Vec<(PathBuf, Option<u128>)>,
}

impl Discovery {
    fn now(data: &Path) -> Result<Self, CommandError> {
        // Changes to search roots, the path configuration, or registered
        // game roots invalidate a cached miss. Entries deeper inside a root
        // are rediscovered at expiry or on an explicit scan.
        let mut roots = Vec::new();
        if let Some(paths) = std::env::var_os("PATH") {
            roots.extend(std::env::split_paths(&paths));
        }
        if let Some(path) = std::env::var_os("JAVA_HOME") {
            roots.push(PathBuf::from(path).join("bin"));
        }
        roots.extend(scan_roots().into_iter().map(|(root, _)| root));
        roots.extend(
            crate::version_pools::registered_paths(data)?
                .into_iter()
                .map(|root| root.join("runtime")),
        );
        Ok(Self {
            at_unix_secs: unix_duration().as_secs(),
            roots: roots
                .into_iter()
                .map(|root| {
                    let modified = std::fs::metadata(&root)
                        .ok()
                        .and_then(|metadata| metadata.modified().ok())
                        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                        .map(|age| age.as_nanos());
                    (root, modified)
                })
                .collect(),
        })
    }

    fn expired(&self, last: Option<&Self>) -> bool {
        last.is_none_or(|last| {
            self.at_unix_secs
                .checked_sub(last.at_unix_secs)
                .is_none_or(|age| age >= 60)
                || self.roots != last.roots
        })
    }
}

fn unix_duration() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn read_index(data: &Path) -> Result<Index, CommandError> {
    let path = root(data).join("inventory.json");
    match std::fs::read(&path) {
        Ok(b) => {
            let index: Index = serde_json::from_slice(&b).map_err(|cause| {
                error(format!("无法解析 Java 清单 {}：{cause}", path.display()))
            })?;
            if index.schema_version != 1 {
                return Err(error(format!(
                    "Java 清单 {} 的格式版本 {} 不受支持",
                    path.display(),
                    index.schema_version
                )));
            }
            Ok(index)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Index::default()),
        Err(e) => Err(error(format!("无法读取 Java 清单 {}：{e}", path.display()))),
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
    literal_key(&path)
}

pub(crate) fn literal_key(path: &Path) -> PathBuf {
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
        path.to_path_buf()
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
    observe_java(path, source, managed_id, false)
}
fn observe_java(
    path: PathBuf,
    source: String,
    managed_id: Option<String>,
    for_launch: bool,
) -> Entry {
    let stamp = stamp(&path);
    let observation = if path.is_file() {
        if for_launch {
            java_probe::for_launch(&path)
        } else {
            java_probe::probe(&path)
        }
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
            if runtime.managed_id.is_none() {
                if let Some(home) = o.home.as_ref().filter(|home| home.is_absolute()) {
                    let home_java = home.join("bin").join(exe());
                    let parent_jdk = home
                        .parent()
                        .filter(|parent| {
                            o.major == 8
                                && home
                                    .file_name()
                                    .is_some_and(|name| name.eq_ignore_ascii_case("jre"))
                                && parent.join("lib/tools.jar").is_file()
                        })
                        .map(|parent| parent.join("bin").join(exe()));
                    let authoritative = parent_jdk
                        .filter(|path| path.is_file())
                        .unwrap_or(home_java);
                    if authoritative.is_file() {
                        runtime.path =
                            std::fs::canonicalize(&authoritative).unwrap_or(authoritative);
                    }
                }
            }
            runtime.version = Some(o.version);
            runtime.major = Some(o.major);
            runtime.architecture = Some(o.architecture);
            runtime.vendor = o.vendor;
            runtime.early_access = o.early_access;
            runtime.available = true;
        }
        Err(e) => runtime.diagnostic = Some(e),
    }
    let stamp = self::stamp(&runtime.path).or(stamp);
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
fn discover(entries: &mut Vec<Entry>, data: Option<&Path>) -> Result<(), CommandError> {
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
    for (root, depth) in scan_roots() {
        collect(&root, depth, &mut 512, entries);
    }
    if let Some(data) = data {
        for root in crate::version_pools::registered_paths(data)? {
            collect(&root.join("runtime"), 3, &mut 512, entries);
        }
    }
    #[cfg(windows)]
    for home in crate::java_windows::registered_homes() {
        let candidate = home.join("bin").join(exe());
        if candidate.is_file() {
            add_candidate(entries, candidate, "registry");
        }
    }
    Ok(())
}
fn scan_roots() -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    for env in [
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
        "USERPROFILE",
    ] {
        if let Some(base) = std::env::var_os(env).map(PathBuf::from) {
            match env {
                "APPDATA" => out.push((base.join(".minecraft").join("runtime"), 3)),
                "LOCALAPPDATA" => out.push((base.join("Programs"), 2)),
                "USERPROFILE" => out.push((base.join(".jdks"), 2)),
                _ => {
                    for vendor in ["Java", "Eclipse Adoptium", "Microsoft", "Zulu", "BellSoft"] {
                        out.push((base.join(vendor), 2));
                    }
                }
            }
        }
    }
    out
}
fn collect(root: &Path, depth: usize, budget: &mut usize, entries: &mut Vec<Entry>) {
    if entries.len() >= 64 || *budget == 0 {
        return;
    }
    *budget -= 1;
    let p = root.join("bin").join(exe());
    if p.is_file() {
        add_candidate(entries, p, "scan");
    }
    if depth == 0 {
        return;
    }
    if let Ok(dirs) = std::fs::read_dir(root) {
        let mut dirs: Vec<_> = dirs
            .flatten()
            .filter_map(|e| e.file_type().ok().filter(|t| t.is_dir()).map(|_| e.path()))
            .collect();
        dirs.sort();
        for dir in dirs {
            collect(&dir, depth - 1, budget, entries);
            if *budget == 0 || entries.len() >= 64 {
                break;
            }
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
    let mut out = Vec::new();
    for base in crate::storage_center::roots(data, crate::storage_center::Area::Java)? {
        let dirs = match std::fs::read_dir(base.join("runtimes")) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(error(e)),
        };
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
fn sync_known(data: &Path, index: &mut Index) -> Result<(), CommandError> {
    // Reuse observations for managed runtimes whose executable identity is unchanged.
    let mut old: std::collections::HashMap<_, _> = index
        .entries
        .iter()
        .map(|entry| {
            (
                (
                    literal_key(&entry.runtime.path),
                    entry.runtime.managed_id.clone(),
                ),
                entry.clone(),
            )
        })
        .collect();
    sync_managed(data, index)?;
    for e in &mut index.entries {
        if e.probe {
            if let Some(cached) =
                old.remove(&(literal_key(&e.runtime.path), e.runtime.managed_id.clone()))
            {
                *e = cached;
            }
        }
    }
    // Receipts are the authoritative identity when a scan also finds the executable.
    index
        .entries
        .sort_by_key(|e| e.runtime.managed_id.is_none());
    Ok(())
}

fn known(data: &Path) -> Result<Index, CommandError> {
    let mut index = read_index(data)?;
    sync_known(data, &mut index)?;
    Ok(index)
}

fn snapshot(index: Index) -> JavaInventory {
    JavaInventory {
        failures: index
            .entries
            .iter()
            .filter(|e| !e.runtime.available && e.runtime.path.exists())
            .count(),
        runtimes: index.entries.into_iter().map(|e| e.runtime).collect(),
    }
}
pub(crate) fn inventory(
    data: &Path,
    scan: bool,
    add: Option<&Path>,
    forget: Option<&Path>,
) -> Result<JavaInventory, CommandError> {
    let discovery = if scan {
        Some(Discovery::now(data)?)
    } else {
        None
    };
    update_inventory(data, discovery, scan, add, forget)
}

fn update_inventory(
    data: &Path,
    discovery: Option<Discovery>,
    force: bool,
    add: Option<&Path>,
    forget: Option<&Path>,
) -> Result<JavaInventory, CommandError> {
    let mut lease = None;
    if force || add.is_some() || forget.is_some() {
        lease = Some(lock(data)?);
    }
    let mut persisted = read_index(data)?;
    let mut index = persisted.clone();
    sync_known(data, &mut index)?;
    let scan_needed = |index: &Index| {
        discovery
            .as_ref()
            .is_some_and(|next| force || next.expired(index.last_discovery.as_ref()))
    };
    if lease.is_none() {
        if !scan_needed(&index)
            && index == persisted
            && !index
                .entries
                .iter()
                .any(|e| e.probe && e.stamp != stamp(&e.runtime.path))
        {
            return Ok(snapshot(index));
        }
        lease = Some(lock(data)?);
        // Another publisher may have refreshed between our read and lease.
        persisted = read_index(data)?;
        index = persisted.clone();
        sync_known(data, &mut index)?;
    }
    let _lease = lease;
    if let Some(path) = forget {
        let k = key(path);
        index
            .entries
            .retain(|e| !(e.runtime.source == "manual" && key(&e.runtime.path) == k));
    }
    if scan_needed(&index) {
        discover(&mut index.entries, Some(data))?;
        index.last_discovery = discovery;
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
    refresh(&mut index.entries, force);
    let mut paths = std::collections::HashSet::new();
    // Receipts are the authoritative identity when a scan also finds the executable.
    index
        .entries
        .sort_by_key(|e| e.runtime.managed_id.is_none());
    index.entries.retain(|e| paths.insert(key(&e.runtime.path)));
    if index != persisted {
        save(data, &index)?;
    }
    Ok(snapshot(index))
}

#[cfg(test)]
pub(crate) fn select(
    config: &AppConfig,
    explicit: Option<&Path>,
    major: i32,
) -> Result<Selection, CommandError> {
    select_for(config, explicit, major, &[], false)
}

pub(crate) fn select_for(
    config: &AppConfig,
    explicit: Option<&Path>,
    major: i32,
    compatible: &[i32],
    force: bool,
) -> Result<Selection, CommandError> {
    let mut runtimes = if let Some(path) = explicit {
        vec![observe_java(path.to_path_buf(), "explicit --java".into(), None, true).runtime]
    } else if let Some(data) = config.data_dir.as_deref() {
        let known = inventory(data, false, None, None)?;
        if known
            .runtimes
            .iter()
            .any(|runtime| matches(runtime, major, compatible, false))
        {
            known.runtimes
        } else {
            update_inventory(data, Some(Discovery::now(data)?), false, None, None)?.runtimes
        }
    } else {
        let mut entries = Vec::new();
        discover(&mut entries, None)?;
        refresh(&mut entries, false);
        entries.into_iter().map(|e| e.runtime).collect()
    };
    let chosen = runtimes
        .iter()
        .enumerate()
        .filter(|(_, r)| matches(r, major, compatible, force))
        .min_by_key(|(_, r)| (r.major != Some(major), std::cmp::Reverse(r.major)))
        .map(|(i, _)| i);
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
        return Ok((
            r.path,
            r.major.expect("matching runtime has a version"),
            r.source,
            candidates,
        ));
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
        format!("需要 Java {major}，当前未找到匹配的运行时。{detail}"),
    ))
}
pub(crate) fn matches(r: &JavaRuntime, major: i32, compatible: &[i32], force: bool) -> bool {
    r.available
        && r.major
            .is_some_and(|actual| force || actual == major || compatible.contains(&actual))
        && r.architecture.as_deref() == Some(std::env::consts::ARCH)
        && (!r.early_access || r.source == "explicit --java")
}

pub(crate) struct JavaRuntimeLease {
    pub(crate) path: PathBuf,
    _lease: FileLease,
}

pub(crate) fn runtime_lease(
    data: Option<&Path>,
    path: &Path,
) -> Result<Option<JavaRuntimeLease>, CommandError> {
    let Some(data) = data else { return Ok(None) };
    let resolved = key(path);
    let managed = crate::storage_center::roots(data, crate::storage_center::Area::Java)?;
    let Some(relative) = managed
        .iter()
        .find_map(|base| resolved.strip_prefix(key(&base.join("runtimes"))).ok())
    else {
        let lock_path = external_lease_path(data, &resolved);
        let lease = acquire_external_lease(&lock_path, true)?;
        if !path.is_file() {
            return Err(error("Java 可执行文件已被移除，请重新选择。"));
        }
        return Ok(Some(JavaRuntimeLease {
            path: lock_path,
            _lease: lease,
        }));
    };
    let id = relative
        .components()
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .ok_or_else(|| error("无效受管路径"))?;
    crate::java_install::validate_id(id)?;
    let lock_path = crate::java_install::lease_path(data, id);
    let lease = FileLease::try_acquire(&lock_path, true)
        .map_err(error)?
        .ok_or_else(|| CommandError::invalid_argument("该 Java 正在安装或卸载，请重试。"))?;
    if !path.is_file() {
        return Err(error("Java 可执行文件已被移除，请重新选择。"));
    }
    Ok(Some(JavaRuntimeLease {
        path: lock_path,
        _lease: lease,
    }))
}

pub(crate) fn external_lease(
    data: &Path,
    executable: &Path,
    shared: bool,
) -> Result<FileLease, CommandError> {
    acquire_external_lease(&external_lease_path(data, executable), shared)
}

fn external_lease_path(data: &Path, executable: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let resolved = key(executable);
    let id = Sha256::digest(resolved.as_os_str().as_encoded_bytes());
    root(data)
        .join("leases")
        .join(format!("external-{id:x}.lease"))
}

fn acquire_external_lease(path: &Path, shared: bool) -> Result<FileLease, CommandError> {
    FileLease::try_acquire(path, shared)
        .map_err(error)?
        .ok_or_else(|| CommandError::invalid_argument("该 Java 正在使用或删除，请稍后重试。"))
}

pub(crate) fn known_runtime(data: &Path, path: &Path) -> Result<JavaRuntime, CommandError> {
    let resolved = key(path);
    known(data)?
        .entries
        .into_iter()
        .find(|e| key(&e.runtime.path) == resolved)
        .map(|e| e.runtime)
        .ok_or_else(|| CommandError::invalid_argument("此 Java 已不在清单中，请重新扫描。"))
}

pub(crate) fn current_runtimes(data: &Path) -> Result<Vec<JavaRuntime>, CommandError> {
    Ok(inventory(data, false, None, None)?.runtimes)
}

impl AppService {
    pub async fn discover_java(&self) -> Result<JavaInventory, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || {
            update_inventory(&data, Some(Discovery::now(&data)?), false, None, None)
        })
        .await
        .map_err(error)?
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_inventory_reports_its_path_and_preserves_the_file() {
        let data = tempfile::tempdir().unwrap();
        let directory = root(data.path());
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("inventory.json");
        let bytes = br#"{"entries":[]}"#;
        std::fs::write(&file, bytes).unwrap();

        let cause = inventory(data.path(), false, None, None).unwrap_err();
        assert_eq!(cause.code, ErrorCode::InstallFailed);
        assert!(cause.message.contains(&file.display().to_string()));
        assert!(cause.message.contains("missing field `schema_version`"));
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }
}
