//! Optional selection over the existing private and Prism archive paths.
//! Plans contain only relative names. Neither permissions nor confirmed bytes travel in a plan.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ylmcl_contract::InstanceSummary;
use ylmcl_orchestrator::zip::{PackArchive, MAX_UNPACKED_BYTES};
use ylmcl_storage::copy_hash::sha256_file_bytes;
#[path = "selection/restore.rs"]
mod restore;
pub use restore::Restore;

type Result<T> = std::result::Result<T, CommandError>;
fn bad(e: impl std::fmt::Display) -> CommandError {
    invalid_argument(e.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Share,
    Private,
    Personal,
    Custom,
}
impl Preset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Share => "分享整合包",
            Self::Private => "私人迁移",
            Self::Personal => "个人资料",
            Self::Custom => "从空白选择",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Publisher,
    Added,
    Modified,
    Unknown,
}
impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Publisher => "发行预置",
            Self::Added => "玩家新增",
            Self::Modified => "本地修改",
            Self::Unknown => "未知",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub group: &'static str,
    pub section: String,
    pub size: u64,
    pub origin: Origin,
    pub private: bool,
    pub blocked: Option<&'static str>,
    pub directory: bool,
    modified: Option<std::time::SystemTime>,
}
impl Item {
    pub fn reason(&self, preset: Preset) -> Option<&'static str> {
        self.blocked
            .or_else(|| (preset == Preset::Share && self.private).then_some("仅限私人迁移"))
    }
    fn default_for(&self, p: Preset) -> bool {
        self.reason(p).is_none()
            && match p {
                Preset::Share => {
                    !matches!(self.group, "游戏设置" | "额外资料")
                        && self.section != "禁用 Mod"
                        && !crate::modpack::review_only(&self.path)
                        && self.origin == Origin::Publisher
                }
                Preset::Private => true,
                Preset::Personal => {
                    self.private
                        || self.group == "游戏设置"
                        || matches!(self.origin, Origin::Added | Origin::Modified)
                }
                Preset::Custom => false,
            }
    }
    pub fn matches(&self, query: &str) -> bool {
        path_filter(query)(self)
    }
}

/// Compile the search words once per list, reusing scratch space for the
/// common ASCII paths. Preserve Unicode lowercase and the original glob rules.
pub fn path_filter(query: &str) -> impl FnMut(&Item) -> bool {
    let terms: Vec<_> = query
        .split_whitespace()
        .map(|word| {
            let (neg, word) = word.strip_prefix('!').map_or((false, word), |s| (true, s));
            (neg, word.to_lowercase())
        })
        .collect();
    let mut scratch = String::new();
    move |item| {
        if terms.is_empty() {
            return true;
        }
        if item.path.is_ascii() {
            scratch.clear();
            scratch.push_str(&item.path);
            scratch.make_ascii_lowercase();
        } else {
            scratch = item.path.to_lowercase();
        }
        terms.iter().all(|(neg, word)| {
            let hit = if word.starts_with("*.") {
                scratch.ends_with(&word[1..])
            } else if let Some(prefix) = word.strip_suffix('*') {
                scratch.starts_with(prefix)
            } else {
                scratch.contains(word)
            };
            hit != *neg
        })
    }
}
#[derive(Clone, Default)]
pub struct Catalog {
    pub items: Vec<Item>,
    pub extra: Vec<String>,
    pub warnings: Vec<String>,
    root: PathBuf,
    id: String,
    components: Vec<ylmcl_contract::InstanceComponent>,
    expanded: BTreeSet<String>,
    world: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub preset: Preset,
    pub files: BTreeSet<String>,
    pub extra: BTreeSet<String>,
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub origin: Option<Origin>,
}
impl Catalog {
    /// The scanner orders entries by the same relative paths as the plan.
    /// Merge for display only. Publication rechecks the files independently.
    pub fn selections<'a>(&'a self, plan: &'a Plan) -> impl Iterator<Item = (&'a Item, bool)> {
        let mut selected = plan.files.iter().peekable();
        self.items.iter().map(move |item| {
            while selected.next_if(|p| *p < &item.path).is_some() {}
            let on = selected.peek().is_some_and(|p| *p == &item.path);
            (item, on)
        })
    }
}

const PLAN_LIMIT: u64 = 32 * 1024 * 1024;
impl Plan {
    pub fn new(c: &Catalog, preset: Preset) -> Self {
        Self {
            preset,
            files: c
                .items
                .iter()
                .filter(|i| i.default_for(preset))
                .map(|i| i.path.clone())
                .collect(),
            extra: c.expanded.clone(),
            filter: String::new(),
            origin: None,
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&json!({"format":"ylmcl-selection/1","plan":self}))
            .map_err(bad)?;
        if bytes.len() as u64 > PLAN_LIMIT {
            return Err(bad("方案超过 32 MiB"));
        }
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| bad("需要保存目录"))?)
                .map_err(bad)?;
        std::io::Write::write_all(&mut file, &bytes).map_err(bad)?;
        publish_export(file, path, false)
    }
    pub fn load(path: &Path) -> Result<Self> {
        use std::io::Read;
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            format: String,
            plan: Plan,
        }
        if !plain(path)?.is_file() {
            return Err(bad("请选择普通方案文件"));
        }
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(bad)?
            .take(PLAN_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(bad)?;
        if bytes.len() as u64 > PLAN_LIMIT {
            return Err(bad("方案过大"));
        }
        let doc: Document = serde_json::from_slice(&bytes).map_err(bad)?;
        let plan = doc.plan;
        if doc.format != "ylmcl-selection/1"
            || plan.files.len() >= MAX_ENTRIES
            || plan.filter.len() > 1024
            || plan.extra.len() > MAX_ENTRIES
            || plan.files.iter().any(|p| !valid(p))
        {
            return Err(bad("方案版本、数量或相对路径无效"));
        }
        extra_directories(&plan.extra.iter().cloned().collect::<Vec<_>>())?;
        Ok(plan)
    }
}
fn valid(p: &str) -> bool {
    !p.is_empty()
        && p.split('/')
            .all(|n| crate::resource_source::checked_file_name(n).is_ok_and(|s| s == n))
}
fn classify(path: &str) -> (&'static str, String, bool) {
    let p = path.to_ascii_lowercase();
    let top = p.split('/').next().unwrap_or_default();
    let second = path.split('/').nth(1).unwrap_or_default();
    let (group, section, private) = match top {
        "mods" if p.ends_with(".disabled") || p.ends_with(".old") => ("Mod", "禁用 Mod", false),
        "mods" if p.ends_with(".jar") || p.ends_with(".zip") => ("Mod", "启用 Mod", false),
        "mods" => ("Mod", "其他文件", false),
        "config" if p.contains("jei") && (p.contains("bookmark") || p.contains("favorit")) => {
            ("个人修改", "JEI 收藏", true)
        }
        "config" if p.contains("patchouli") => ("个人修改", "手册记录", true),
        "config" if p.contains("xaero") || p.contains("journeymap") => {
            ("地图资料", "地图配置", true)
        }
        "config" => ("配置", "Mod 设置", false),
        "defaultconfigs" => ("配置", "默认配置", false),
        "scripts" | "kubejs"
            if p.starts_with("kubejs/assets/") || p.starts_with("kubejs/data/") =>
        {
            ("整合包重要数据", "内置资源与数据", false)
        }
        "scripts" | "kubejs" => ("脚本", top, false),
        "resources" | "global_packs" | "datapacks" | "openloader" | "patchouli_books"
        | "configdefaults" | "crafttweaker" => ("整合包重要数据", top, false),
        "options.txt" | "optionsof.txt" | "optionsshaders.txt" => {
            ("游戏设置", "按键、视频和音量", false)
        }
        "hotbar.nbt" | "command_history.txt" | "patchouli_data.json" | "usercache.json" => {
            ("个人修改", "快捷栏与个人记录", true)
        }
        "xaeroworldmap" | "xaerominimap" | "journeymap" | "voxelmap" | "xaero" | "ftbchunks" => {
            ("地图资料", top, true)
        }
        "resourcepacks" => (
            "资源包",
            if path.matches('/').count() > 1 {
                second
            } else {
                "压缩包"
            },
            false,
        ),
        "shaderpacks" => (
            "光影",
            if path.matches('/').count() > 1 {
                second
            } else {
                "光影文件"
            },
            false,
        ),
        "screenshots" => ("截图", "游戏截图", true),
        "saves" => ("世界", second, true),
        "servers.dat" | "servers.dat_old" => ("服务器列表", "多人游戏", true),
        _ => ("额外资料", path.split('/').next().unwrap_or_default(), true),
    };
    (group, section.to_owned(), private)
}
const EXTRA_KNOWN: &[&str] = &[
    "resources",
    "global_packs",
    "datapacks",
    "openloader",
    "patchouli_books",
    "configdefaults",
    "crafttweaker",
    "xaeroworldmap",
    "xaerominimap",
    "journeymap",
    "voxelmap",
    "xaero",
    "ftbchunks",
];
fn protected(name: &str, top: bool) -> bool {
    let n = name.to_ascii_lowercase();
    (top && n == "logs")
        || n.starts_with(".ylmcl")
        || matches!(
            n.as_str(),
            ".git"
                | ".ssh"
                | ".env"
                | "accounts"
                | "launcher_accounts.json"
                | "launcher_profiles.json"
                | "authlib-injector.json"
                | "usercache.json"
                | "profilekeys"
                | "session.lock"
                | "access_tokens.json"
                | "credentials.json"
                | "tokens.json"
                | "crash-reports"
                | "webcache"
        )
        || n.ends_with(".key")
        || n.ends_with(".pem")
        || n.ends_with(".pfx")
}
fn root_kind(n: &str) -> Option<bool> {
    if DIRECTORIES.contains(&n) || EXTRA_KNOWN.contains(&n) {
        Some(true)
    } else if FILES.contains(&n) || matches!(n, "command_history.txt" | "patchouli_data.json") {
        Some(false)
    } else {
        None
    }
}
#[derive(Default)]
struct Evidence {
    release: BTreeMap<String, String>,
    local: BTreeMap<String, BTreeSet<String>>,
}
impl Evidence {
    fn identify(&self, path: &str, file: &Path) -> Result<Origin> {
        let enabled = path.strip_suffix(".disabled").unwrap_or(path);
        let upstream = self.release.get(path).or_else(|| self.release.get(enabled));
        let local = self.local.get(path).or_else(|| self.local.get(enabled));
        if local.is_none() && upstream.is_none() {
            return Ok(Origin::Unknown);
        }
        let hash = ylmcl_storage::sha1_file_blocking(file).map_err(bad)?;
        Ok(match (upstream, local) {
            (Some(base), _) if *base == hash => Origin::Publisher,
            (Some(_), _) if self.release.contains_key(path) => Origin::Modified,
            (None, Some(hashes)) if hashes.contains(&hash) => Origin::Added,
            _ => Origin::Unknown,
        })
    }
}
pub(crate) fn source_root(app: &AppService, id: &str) -> Result<crate::game_files::GameDirs> {
    checked_dirs(crate::game_files::GameDirs::load(
        app.require_data_dir()?,
        id,
    )?)
}

pub(crate) fn checked_dirs(
    dirs: crate::game_files::GameDirs,
) -> Result<crate::game_files::GameDirs> {
    dirs.require_isolation()?;
    plain(&dirs.root)?;
    let rel = dirs.writable.strip_prefix(&dirs.root).map_err(bad)?;
    let mut dir = dirs.root.clone();
    for part in rel.components() {
        dir.push(part);
        plain(&dir)?;
    }
    Ok(dirs)
}
// The catalog must read current metadata even for hard links. A directory
// entry's cached size and timestamps may describe a different link.
fn inspected(path: &Path) -> Result<(bool, u64, Option<std::time::SystemTime>)> {
    #[cfg(windows)]
    if let Some((dir, len, modified)) = ylmcl_storage::review_metadata(path) {
        return Ok((dir, if dir { 0 } else { len }, Some(modified)));
    }
    let meta = plain(path)?;
    Ok((
        meta.is_dir(),
        if meta.is_dir() { 0 } else { meta.len() },
        meta.modified().ok(),
    ))
}

impl AppService {
    pub fn export_catalog(&self, id: &str, extra: &BTreeSet<String>) -> Result<Catalog> {
        self.scan_export(id, extra, None, None)
    }
    pub(crate) fn export_world_catalog(&self, id: &str, world: &str) -> Result<Catalog> {
        self.scan_export(id, &BTreeSet::new(), Some(world), None)
    }
    fn scan_export(
        &self,
        id: &str,
        extra: &BTreeSet<String>,
        world: Option<&str>,
        expected: Option<&[Item]>,
    ) -> Result<Catalog> {
        let data = self.require_data_dir()?;
        let instance = instances::load(data, id)?;
        let dirs = checked_dirs(crate::game_files::GameDirs::for_instance(&instance)?)?;
        let mut c = Catalog {
            world: world.map(str::to_owned),
            root: dirs.writable.clone(),
            id: id.into(),
            components: instance.document.components.clone(),
            expanded: extra.clone(),
            ..Default::default()
        };
        let mut ev = Evidence::default();
        if world.is_none() {
            match crate::modpack::export_members(&instance) {
                Ok(map) => ev.release = map,
                Err(_) => c.warnings.push("发行清单无法核对，未推断发行归属。".into()),
            }
            match crate::addons::export_members(&dirs.root) {
                Ok(map) => {
                    for (p, h) in map {
                        if let Ok(name) = dirs.root.join(p).strip_prefix(&dirs.writable) {
                            ev.local.entry(zip_name(name)).or_default().insert(h);
                        }
                    }
                }
                Err(_) => c.warnings.push("附加内容记录不可用。".into()),
            }
            for receipt in crate::resource_install::instance_receipts(data, id, &dirs.root) {
                if let Ok(p) = dirs
                    .root
                    .join(receipt.relative_path)
                    .strip_prefix(&dirs.writable)
                {
                    ev.local
                        .entry(zip_name(p))
                        .or_default()
                        .insert(receipt.sha1);
                }
            }
        }
        extra_directories(&extra.iter().cloned().collect::<Vec<_>>())?;
        // The world page only needs the requested subtree. Do not fingerprint
        // unrelated mods or enumerate other players' worlds for this operation.
        let start = if let Some(name) = world {
            if crate::resource_source::safe_file_name(name)? != name {
                return Err(bad("世界路径无效"));
            }
            let dir = Path::new("saves").join(name);
            checked(&dirs.writable, &zip_name(&dir), true)?;
            dir
        } else {
            PathBuf::new()
        };
        let mut todo = vec![start];
        // During review the first catalog is immutable and sorted. Compare
        // records in read_dir order and detect additions, duplicates and
        // removals without retaining a second tree of path strings.
        let changed = || bad("文件或归属发生变化，请重新扫描");
        let mut checked_items = expected.map_or_else(Vec::new, |items| vec![false; items.len()]);
        let mut count = 0;
        let mut visited = 0;
        let mut emit = |item: Item, items: &mut Vec<Item>| -> Result<()> {
            if let Some(expected) = expected {
                let i = expected
                    .binary_search_by(|e| e.path.cmp(&item.path))
                    .map_err(|_| changed())?;
                if expected[i] != item || std::mem::replace(&mut checked_items[i], true) {
                    return Err(changed());
                }
            } else {
                items.push(item);
            }
            Ok(())
        };
        while let Some(rel) = todo.pop() {
            let folder = dirs.writable.join(&rel);
            if !inspected(&folder)?.0 {
                return Err(changed());
            }
            // Only one spelling of a directory is traversed. A case clash
            // between valid descendants must first clash among siblings.
            let mut seen = std::collections::HashSet::new();
            let mut empty = true;
            for entry in fs::read_dir(&folder).map_err(bad)? {
                empty = false;
                let entry = entry.map_err(bad)?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| bad("存在无法无损表示的文件名"))?;
                let sub = rel.join(&name);
                let path = zip_name(&sub);
                let lower = name.to_ascii_lowercase();
                let top = rel.as_os_str().is_empty();
                let meta = inspected(&entry.path()).ok();
                let (directory, size, modified) = meta.unwrap_or((false, 0, None));
                let mut blocked = None;
                let unique = valid(&path) && seen.insert(name.to_lowercase());
                if !unique {
                    blocked = Some("文件名无效或大小写冲突")
                } else if protected(&name, top)
                    || crate::managed_sharing::is_deployment_stage(&name)
                    || (top && (MANAGED_ROOTS.contains(&lower.as_str()) || name.starts_with('.')))
                {
                    blocked = Some("凭据、运行环境或临时数据")
                } else if meta.is_none() {
                    blocked = Some("链接、特殊文件或不可读取")
                } else if top {
                    match root_kind(&lower) {
                        Some(expected) if expected != directory => {
                            blocked = Some("文件与目录类型不符")
                        }
                        None if directory => {
                            c.extra.push(name.clone());
                            if !extra.contains(&name) {
                                blocked = Some("额外目录未授权")
                            }
                        }
                        None => blocked = Some("不属于已支持的资料类型"),
                        _ => {}
                    }
                }
                if unique {
                    visited += 1;
                }
                if visited + count > 2 * MAX_ENTRIES {
                    return Err(bad("资料过多，请缩小选择范围"));
                }
                if directory && blocked.is_none() {
                    todo.push(sub);
                    continue;
                }
                let (group, section, private) =
                    if blocked.is_some() && blocked != Some("额外目录未授权") {
                        ("未收录项", "不可选".to_owned(), true)
                    } else {
                        classify(&path)
                    };
                let origin = if blocked.is_none() {
                    ev.identify(&path, &entry.path())?
                } else {
                    Origin::Unknown
                };
                count += 1;
                emit(
                    Item {
                        path,
                        group,
                        section,
                        private,
                        directory,
                        origin,
                        blocked,
                        size,
                        modified,
                    },
                    &mut c.items,
                )?;
            }
            if empty && !rel.as_os_str().is_empty() {
                let path = zip_name(&rel);
                let (group, section, private) = classify(&path);
                count += 1;
                emit(
                    Item {
                        path,
                        group,
                        section,
                        private,
                        directory: true,
                        origin: Origin::Unknown,
                        blocked: None,
                        size: 0,
                        modified: None,
                    },
                    &mut c.items,
                )?;
            }
        }
        if expected.is_some_and(|items| items.len() != count) {
            return Err(changed());
        }
        c.items.shrink_to_fit();
        c.items.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        c.extra.sort();
        Ok(c)
    }
}

pub struct Review {
    id: String,
    root: PathBuf,
    components: Vec<ylmcl_contract::InstanceComponent>,
    selected: Vec<(String, Option<[u8; 32]>)>,
    whole_world: Option<String>,
    share: bool,
    extra: Vec<String>,
    headers: Vec<(String, Vec<u8>)>,
    size: u64,
}
impl Review {
    pub fn bytes(&self) -> u64 {
        self.size
    }
    pub fn entries(&self) -> usize {
        self.selected.len() + self.headers.len()
    }
    pub fn headers(&self) -> impl Iterator<Item = &str> {
        self.headers.iter().map(|(name, _)| name.as_str())
    }
    pub fn sharing(&self) -> bool {
        self.share
    }
}
fn checked(root: &Path, path: &str, dir: bool) -> Result<PathBuf> {
    let mut p = root.to_owned();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        p.push(part);
        if inspected(&p)?.0 != (dir || parts.peek().is_some()) {
            return Err(bad(format!("{path} 类型已改变")));
        }
    }
    Ok(p)
}
fn lock_worlds<'a>(
    root: &Path,
    paths: impl Iterator<Item = &'a String>,
) -> Result<Vec<Option<fs::File>>> {
    let mut seen = BTreeSet::new();
    let mut locks = Vec::new();
    for name in paths {
        let mut parts = name.split('/');
        if parts
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("saves"))
        {
            if let Some(world) = parts.next() {
                let parent = root.join(name.split('/').next().unwrap());
                let dir = parent.join(world);
                if seen.insert(dir.clone()) {
                    if !plain(&parent)?.is_dir() || !plain(&dir)?.is_dir() {
                        return Err(bad("世界目录已变化，请重新预览"));
                    }
                    locks.push(crate::player::world_lock(&dir)?);
                }
            }
        }
    }
    Ok(locks)
}
fn prism(c: &Catalog) -> Result<Vec<(String, Vec<u8>)>> {
    let mut components = Vec::new();
    let mut game = false;
    for part in &c.components {
        let uid = match part.id.as_str() {
            "game" => {
                game = true;
                "net.minecraft"
            }
            "fabric" => "net.fabricmc.fabric-loader",
            "forge" => "net.minecraftforge",
            "neoforge" => "net.neoforged",
            _ => {
                return Err(bad(format!(
                    "Prism 导入不支持组件 {}，请选择私人迁移。",
                    part.id
                )))
            }
        };
        crate::source::validate_segment(&part.version, "Prism version")?;
        components.push(json!({"uid":uid,"version":part.version}));
    }
    if !game
        || components.len() > 2
        || components
            .iter()
            .filter(|c| c["uid"] == "net.minecraft")
            .count()
            != 1
    {
        return Err(bad("无法准确表示此游戏与加载器组合"));
    }
    Ok(vec![
        (
            "mmc-pack.json".into(),
            serde_json::to_vec_pretty(&json!({"formatVersion":1,"components":components}))
                .map_err(bad)?,
        ),
        (
            "instance.cfg".into(),
            b"InstanceType=OneSix\nname=Minecraft Pack\n".to_vec(),
        ),
    ])
}
impl AppService {
    pub fn review_export(&self, c: &Catalog, plan: &Plan) -> Result<Review> {
        if plan.files.is_empty() || plan.files.len() >= MAX_ENTRIES {
            return Err(bad("请选择要导出的内容，最多 249999 项"));
        }
        if c.expanded != plan.extra || source_root(self, &c.id)?.writable != c.root {
            return Err(bad("目录选择已改变，请刷新"));
        }
        let current = self.scan_export(&c.id, &plan.extra, c.world.as_deref(), Some(&c.items))?;
        if c.components != current.components || c.root != current.root {
            return Err(bad("文件或归属发生变化，请重新扫描"));
        }
        let share = plan.preset == Preset::Share;
        let _worlds = lock_worlds(
            &c.root,
            c.selections(plan)
                .filter(|(i, on)| *on && i.reason(plan.preset).is_none())
                .map(|(i, _)| &i.path),
        )?;
        let mut selected = Vec::with_capacity(plan.files.len());
        let mut size = 0u64;
        let mut roots = BTreeSet::new();
        for (item, on) in c.selections(plan) {
            if !on {
                continue;
            }
            if share && item.path.rsplit('/').next() == Some("mmc-pack.json") {
                return Err(bad("所选文件含嵌套 Prism 清单，请取消勾选或改用私人迁移"));
            }
            if let Some(why) = item.reason(plan.preset) {
                return Err(bad(format!("{}：{why}", item.path)));
            }
            let file = checked(&c.root, &item.path, item.directory)?;
            let digest = if item.directory {
                None
            } else {
                Some(sha256_file_bytes(&file).map_err(bad)?)
            };
            size = size
                .checked_add(item.size)
                .ok_or_else(|| bad("总大小超限"))?;
            let root = item.path.split('/').next().unwrap();
            if !roots.contains(root) {
                roots.insert(root.to_owned());
            }
            selected.push((item.path.clone(), digest));
        }
        if selected.len() != plan.files.len() {
            return Err(bad("方案中的文件当前不可用，请核对选择"));
        }
        let extra = plan.extra.intersection(&roots).cloned().collect::<Vec<_>>();
        let headers = if share {
            if size > MAX_UNPACKED_BYTES {
                return Err(bad("分享包超过可导入的 16 GiB 上限"));
            }
            prism(c)?
        } else {
            let manifest = json!({"format":"ylmcl-native-game-data","version":1,"components":c.components,"included":roots,"explicit_additional_directories":extra,
 "intended_use":"Private partial selection. Extract native files into a new compatible game directory. Not for redistribution."});
            vec![(
                MANIFEST.into(),
                serde_json::to_vec_pretty(&manifest).map_err(bad)?,
            )]
        };
        size += headers.iter().map(|(_, b)| b.len() as u64).sum::<u64>();
        Ok(Review {
            id: c.id.clone(),
            root: c.root.clone(),
            components: c.components.clone(),
            selected,
            whole_world: c.world.clone(),
            share,
            extra,
            headers,
            size,
        })
    }

    pub fn write_reviewed_export(
        &self,
        review: &Review,
        target: &Path,
        distribution_confirmed: bool,
    ) -> Result<ExportVersionZipResponse> {
        if review.share && !distribution_confirmed {
            return Err(bad("请先确认所选文件的再分发许可和隐私"));
        }
        self.write_data_zip(&review.id, target, &review.extra, Some(review))
    }
}
pub(super) fn publish(
    review: &Review,
    info: &InstanceSummary,
    source: &Path,
    mut writer: StoredArchive,
    temp: tempfile::NamedTempFile,
    target: &Path,
    display_path: PathBuf,
) -> Result<ExportVersionZipResponse> {
    if source != review.root || info.components != review.components {
        return Err(bad("实例已改变，请重新预览"));
    }
    let _worlds = lock_worlds(source, review.selected.iter().map(|(path, _)| path))?;
    for (name, bytes) in &review.headers {
        writer.add_bytes(name, bytes)?;
    }
    for (path, hash) in &review.selected {
        let file = checked(source, path, hash.is_none())?;
        let name = if review.share {
            format!(".minecraft/{path}")
        } else {
            path.clone()
        };
        if let Some(sha) = hash {
            writer.add_checked(&name, &file, u64::MAX, Some(sha))?;
        } else {
            if fs::read_dir(&file).map_err(bad)?.next().is_some() {
                return Err(bad("空目录已变化，请重新预览"));
            }
            writer
                .zip
                .add_directory(&name, zip::write::SimpleFileOptions::default())
                .map_err(bad)?;
        }
    }
    if let Some(world) = &review.whole_world {
        // Exact-file plans may intentionally omit files. A whole-world operation
        // must also account for files added after the player confirmed the list.
        let prefix = format!("saves/{world}/");
        let mut facts = BTreeMap::new();
        crate::player::world_files(
            &checked(source, &format!("saves/{world}"), true)?,
            &mut facts,
        )?;
        if facts.len() != review.selected.iter().filter(|(_, s)| s.is_some()).count()
            || facts.iter().any(|(path, hash)| {
                let key = format!("{prefix}{}", zip_name(path));
                review
                    .selected
                    .binary_search_by(|(path, _)| path.cmp(&key))
                    .ok()
                    .and_then(|i| review.selected[i].1)
                    .is_none_or(|digest| hex::encode(digest) != *hash)
            })
        {
            return Err(bad("导出期间世界发生变化，请重新预览"));
        }
    }
    writer.finish()?;
    let bytes = temp.as_file().metadata().map_err(bad)?.len();
    publish_export(temp, target, false)?;
    Ok(ExportVersionZipResponse {
        instance_id: info.id.clone(),
        path: display_path,
        entries: review.entries(),
        bytes,
        skipped: vec![],
    })
}

#[cfg(test)]
#[path = "selection/tests.rs"]
mod tests;
