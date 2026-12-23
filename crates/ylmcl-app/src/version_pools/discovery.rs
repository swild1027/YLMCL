//! Explicit discovery reads evidence but never registers, fixes, imports or
//! starts a game. Older refresh requests share only the directory walker.
mod probe;
mod quick;
#[cfg(test)]
mod tests;
mod walk;

use super::{
    fixed_drives, invalid_argument, read_document, CommandError, GameLocation, GameSearchRequest,
    ScanTask, VersionPoolIssue, VersionScanState,
};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Mutex,
    },
    time::Instant,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OriginId {
    Versions(
        ylmcl_storage::deployment::Identity,
        ylmcl_storage::deployment::Identity,
    ),
    Prism(ylmcl_storage::deployment::Identity),
}

pub(super) fn origin_id(dir: &Path, layout: ylmcl_contract::GameLayout) -> Option<OriginId> {
    use ylmcl_contract::GameLayout::*;
    match layout {
        Versions => Some(OriginId::Versions(
            ylmcl_storage::directory_identity(dir).ok()??,
            ylmcl_storage::directory_identity(&dir.join("versions")).ok()??,
        )),
        Prism => Some(OriginId::Prism(
            ylmcl_storage::directory_identity(dir).ok()??,
        )),
        _ => None,
    }
}

impl ScanTask {
    pub(crate) fn check_location(
        &self,
        dir: &Path,
        layout: ylmcl_contract::GameLayout,
    ) -> Result<(), CommandError> {
        let saved = self.progress.lock().unwrap().identities.get(dir).copied();
        if saved.is_none() || !ordinary_path(dir) || origin_id(dir, layout) != saved {
            return Err(invalid_argument(
                "游戏目录已移动、被替换或无法核对。请重新查找，或手动选择实际目录。",
            ));
        }
        Ok(())
    }
}

// Compare extended Windows paths and ordinary selections as the same
// boundary without changing the legacy ids in the registration document.
fn path_key(path: &Path) -> String {
    let key = super::path_key(path);
    #[cfg(windows)]
    if let Some(value) = key.strip_prefix(r"\\?\") {
        return value.to_owned();
    }
    key
}

pub(crate) fn validate(request: GameSearchRequest) -> Result<GameSearchRequest, CommandError> {
    match request {
        GameSearchRequest::Common => Ok(request),
        GameSearchRequest::Disks { roots } => {
            if roots.is_empty() {
                return Err(invalid_argument("请先选择要查找的磁盘。"));
            }
            let offered = fixed_drives();
            let mut disks = Vec::new();
            for path in roots {
                let Some(root) = offered
                    .iter()
                    .find(|r| r.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
                else {
                    return Err(invalid_argument(
                        "所选磁盘已断开或不是本机固定盘，请重新选择。",
                    ));
                };
                if !disks.contains(root) {
                    disks.push(root.clone());
                }
            }
            Ok(GameSearchRequest::Disks { roots: disks })
        }
        GameSearchRequest::Folder { ref root } => {
            if !local_absolute(root) || root.components().any(|p| p == Component::ParentDir) {
                return Err(invalid_argument("请选一个本机文件夹。"));
            }
            if !ordinary_path(root) {
                return Err(invalid_argument(
                    "请选可读取的本地文件夹。快捷方式、链接或云端占位目录需要改选实际位置。",
                ));
            }
            Ok(request)
        }
    }
}

pub(crate) fn local_absolute(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::Prefix;
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
            return false;
        };
        // A drive letter can name a remote share. Never probe one implicitly.
        if !matches!(super::drive_kind(letter), 2 | 3 | 6) {
            return false;
        }
    }
    path.is_absolute()
}

pub(crate) fn ordinary(meta: &fs::Metadata) -> bool {
    if crate::player::is_link(meta) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // OFFLINE, RECALL_ON_OPEN and RECALL_ON_DATA_ACCESS. A search
        // should not hydrate a cloud library just to test a filename.
        if meta.file_attributes() & (0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
    }
    true
}
pub(crate) fn ordinary_path(path: &Path) -> bool {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        if matches!(component, Component::Normal(_))
            && !fs::symlink_metadata(&current).is_ok_and(|m| m.is_dir() && ordinary(&m))
        {
            return false;
        }
    }
    true
}

/// Check ancestry only at the entry to a tree. Inside, enumeration never
/// descends through a link. Only boundary names can end a newly blocked path.
#[derive(Default)]
struct Boundaries {
    names: HashSet<String>,
    paths: HashSet<String>,
}
impl Boundaries {
    fn insert(&mut self, path: &Path) {
        if let Some(name) = path.file_name() {
            self.names.insert(name.to_string_lossy().to_lowercase());
        }
        self.paths
            .insert(path_key(path).trim_end_matches('\\').to_owned());
    }
    fn contains(&self, path: &Path) -> bool {
        if self.paths.is_empty() {
            return false;
        }
        if let Some(name) = path.file_name() {
            let plain = name.to_string_lossy();
            if !self.names.contains(plain.as_ref())
                && (!plain.chars().any(char::is_uppercase)
                    || !self.names.contains(&plain.to_lowercase()))
            {
                return false;
            }
        }
        self.paths.contains(path_key(path).trim_end_matches('\\'))
    }
    fn covers(&self, path: &Path) -> bool {
        path.ancestors().any(|p| self.contains(p))
    }
}

struct Visit<'a> {
    task: &'a ScanTask,
    blocked: Boundaries,
    // Choosing a folder is a direct request to inspect that location, even
    // when a test harness has kept a receipt there. User exclusions still win.
    explicit_folder: bool,
    reported: Mutex<HashSet<String>>,
    visited: AtomicU64,
    unreadable: AtomicU64,
    links: AtomicU64,
    pruned: AtomicU64,
    start: Instant,
    notified: AtomicU64,
}

impl<'a> Visit<'a> {
    fn new(task: &'a ScanTask, blocked: Vec<PathBuf>, visited: u64) -> Self {
        let mut boundaries = Boundaries::default();
        for p in blocked {
            boundaries.insert(&p);
        }
        #[cfg(windows)]
        {
            if let Some(s) = std::env::var_os("SystemRoot") {
                boundaries.insert(Path::new(&s));
            }
            if let Some(data) = std::env::var_os("LOCALAPPDATA") {
                let builds = PathBuf::from(data).join("YLMCL/dev-builds");
                boundaries.insert(&builds);
            }
        }
        Self {
            task,
            blocked: boundaries,
            explicit_folder: false,
            reported: Mutex::default(),
            visited: AtomicU64::new(visited),
            unreadable: AtomicU64::new(0),
            links: AtomicU64::new(0),
            pruned: AtomicU64::new(0),
            start: Instant::now(),
            notified: AtomicU64::new(0),
        }
    }
    fn count(&self, path: &Path) {
        let index = self.visited.fetch_add(1, Relaxed);
        if index.is_multiple_of(128) {
            let now = self.start.elapsed().as_millis() as u64 + 1;
            let last = self.notified.load(Relaxed);
            if (last == 0 || now.saturating_sub(last) >= 125)
                && self
                    .notified
                    .compare_exchange(last, now, Relaxed, Relaxed)
                    .is_ok()
            {
                self.task.set_current(path, index + 1);
            }
        }
    }
    fn found(&self, found: GameLocation) {
        if !self.task.cancelled() && self.reported.lock().unwrap().insert(path_key(&found.root)) {
            self.task.push_candidate(found);
        }
    }
    fn finish(&self) -> u64 {
        let mut p = self.task.progress.lock().unwrap();
        p.report.unreadable = self.unreadable.load(Relaxed);
        p.report.links_skipped = self.links.load(Relaxed);
        p.report.pruned = self.pruned.load(Relaxed);
        self.visited.load(Relaxed)
    }
    fn inaccessible(&self, path: &Path, top: bool, error: std::io::Error) {
        self.unreadable.fetch_add(1, Relaxed);
        if top {
            self.task.push_issue(VersionPoolIssue {
                path: path.to_owned(),
                message: format!("无法读取所选位置。{error}"),
            });
        }
    }
}

pub(super) fn volumes(
    task: &ScanTask,
    roots: Vec<PathBuf>,
    blocked: Vec<PathBuf>,
    visited: u64,
) -> u64 {
    let mut visit = Visit::new(task, blocked, visited);
    quick::pass(&mut visit, Some(&roots));
    walk::all(&visit, roots, walk::workers(task.worker_limit));
    visit.finish()
}

pub(super) fn search(
    task: &ScanTask,
    data: &Path,
    managed: Vec<(String, String, PathBuf)>,
    request: GameSearchRequest,
) {
    let document = match read_document(data) {
        Ok(doc) => doc,
        Err(error) => {
            task.finish(VersionScanState::Failed, Some(error.message), 0);
            return;
        }
    };
    let mut blocked = document.excluded_roots;
    blocked.extend(document.roots.into_iter().map(|r| r.path));
    blocked.extend(managed.into_iter().map(|(_, _, p)| p));
    blocked.push(data.to_owned());
    let visited = match request {
        GameSearchRequest::Common => {
            let mut visit = Visit::new(task, blocked, 0);
            quick::pass(&mut visit, None);
            visit.finish()
        }
        GameSearchRequest::Disks { roots } => volumes(task, roots, blocked, 0),
        GameSearchRequest::Folder { root } => {
            let mut visit = Visit::new(task, blocked, 0);
            visit.explicit_folder = true;
            if visit.blocked.covers(&root) {
                task.finish(
                    VersionScanState::Failed,
                    Some("所选文件夹已接入、已排除或属于受保护的目录。请在游戏库确认范围。".into()),
                    0,
                );
                return;
            }
            walk::all(&visit, vec![root], walk::workers(task.worker_limit));
            visit.finish()
        }
    };
    let state = if task.cancelled() {
        VersionScanState::Cancelled
    } else if visited == 0 && !task.progress.lock().unwrap().issues.is_empty() {
        VersionScanState::Failed
    } else {
        VersionScanState::Completed
    };
    task.finish(state, None, visited);
}
