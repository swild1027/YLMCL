//! Opt-in transfer of recognized input bindings between two existing games.
//! Views pass indices into an opaque, immutable review, never filenames or JSON.
mod logic;
mod parse;
mod store;
use crate::{instances, player::checked_under, resource_install, runtime, AppService};
use parse::{Action, Slots};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
pub use store::Undo;
use ylmcl_storage::{deployment::Identity, sha1_hex};

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
const LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
enum File {
    Options,
    Litematica,
    Tweakeroo,
    MiniHud,
    ItemScroller,
    Malilib,
}
const FILES: [File; 6] = [
    File::Options,
    File::Litematica,
    File::Tweakeroo,
    File::MiniHud,
    File::ItemScroller,
    File::Malilib,
];
impl File {
    fn mod_id(self) -> &'static str {
        match self {
            Self::Options => "",
            Self::Litematica => "litematica",
            Self::Tweakeroo => "tweakeroo",
            Self::MiniHud => "minihud",
            Self::ItemScroller => "itemscroller",
            Self::Malilib => "malilib",
        }
    }
    fn path(self) -> String {
        if self == Self::Options {
            "options.txt".into()
        } else {
            format!("config/{}.json", self.mod_id())
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Options => "Minecraft 与标准键位",
            Self::Litematica => "Litematica 投影",
            Self::Tweakeroo => "Tweakeroo",
            Self::MiniHud => "MiniHUD",
            Self::ItemScroller => "Item Scroller",
            Self::Malilib => "MaLiLib",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Owner {
    id: String,
    version: String,
    root: PathBuf,
    dir: PathBuf,
    identity: Identity,
}
impl Owner {
    fn resolve(app: &AppService, id: &str, write: bool) -> Result<Self> {
        let game = instances::load(app.require_data_dir().map_err(err)?, id).map_err(err)?;
        let dirs = resource_install::ResourceDirs::for_instance(&game).map_err(err)?;
        if write && dirs.shared {
            return Err("这份游戏和其他版本共用设置。请先选择拥有独立目录的目标游戏。".into());
        }
        let rel = dirs
            .writable
            .strip_prefix(&dirs.root)
            .map_err(|_| "无法确认游戏目录")?;
        checked_under(&dirs.root, rel).map_err(err)?;
        let identity = ylmcl_storage::directory_identity(&dirs.writable)
            .map_err(err)?
            .ok_or("还没有游戏目录。请先启动一次游戏并正常退出，再来继承。")?;
        Ok(Self {
            id: id.into(),
            version: game.game_version().map_err(err)?,
            root: dirs.root,
            dir: dirs.writable,
            identity,
        })
    }
    fn check(&self, app: &AppService, write: bool) -> Result<()> {
        if &Self::resolve(app, &self.id, write)? != self {
            return Err("游戏位置或版本已变化，请重新选择游戏。".into());
        }
        Ok(())
    }
}

fn read(root: &Path, relative: &str, max: u64, independent: bool) -> Result<Option<String>> {
    let p = checked_under(root, Path::new(relative)).map_err(err)?;
    let m = match fs::symlink_metadata(&p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(err(e)),
    };
    if !m.is_file() || m.len() > max {
        return Err("文件不是常规配置或过大，已停止读取".into());
    }
    if independent
        && ylmcl_storage::deployment::observe_usage(&p)
            .map_err(err)?
            .links
            != 1
    {
        return Err("目标配置与其他文件共享硬链接，无法独立修改。".into());
    }
    let mut text = String::new();
    fs::File::open(p)
        .map_err(err)?
        .take(max + 1)
        .read_to_string(&mut text)
        .map_err(err)?;
    if text.len() > max as usize {
        return Err("配置过大，已停止读取".into());
    }
    Ok(Some(text))
}

struct Snapshot {
    owner: Owner,
    raw: BTreeMap<File, String>,
    slots: Slots,
    issues: Vec<String>,
    mods: BTreeMap<String, Vec<Option<String>>>,
}
impl Snapshot {
    fn inspect(app: &AppService, id: &str, target: bool) -> Result<Self> {
        let owner = Owner::resolve(app, id, target)?;
        let mut raw = BTreeMap::new();
        let mut slots = Slots::new();
        let mut issues = vec![];
        let mut mods: BTreeMap<String, Vec<Option<String>>> = BTreeMap::new();
        if checked_under(&owner.dir, Path::new("mods"))
            .map_err(err)?
            .is_dir()
        {
            for row in app
                .mod_inventory(id)
                .map_err(err)?
                .listing
                .rows
                .into_iter()
                .filter(|r| r.enabled)
            {
                for name in row.metadata.mod_ids {
                    if FILES.iter().any(|k| name == k.mod_id()) {
                        mods.entry(name)
                            .or_default()
                            .push(row.metadata.version.clone());
                    }
                }
            }
        }
        let installed = |id: &str| mods.get(id).is_some_and(|list| list.len() == 1);
        for file in FILES {
            let Some(text) = read(&owner.dir, &file.path(), LIMIT, target)
                .map_err(|e| format!("{}　{e}", file.name()))?
            else {
                if file == File::Options || installed(file.mod_id()) {
                    issues.push(format!("{} 尚未生成设置", file.name()));
                }
                continue;
            };
            if file != File::Options && !(installed(file.mod_id()) && installed("malilib")) {
                issues.push(format!("{} 未找到唯一启用的模组及 MaLiLib", file.name()));
                continue;
            }
            let entries = parse::read(file, &text)
                .map_err(|e| format!("{}　{e}，请检查后再试。", file.name()))?;
            if slots.len() + entries.len() > 4096 {
                return Err("按键数量超出可核对范围，未更改配置。".into());
            }
            if entries.is_empty() {
                issues.push(format!("{} 没有可识别的键位", file.name()))
            }
            slots.extend(entries);
            raw.insert(file, text);
        }
        owner.check(app, target)?;
        Ok(Self {
            owner,
            raw,
            slots,
            issues,
            mods,
        })
    }
    fn proof(&self) -> String {
        let hashes: Vec<_> = self
            .raw
            .iter()
            .map(|(file, text)| (file, sha1_hex(text.as_bytes())))
            .collect();
        sha1_hex(&serde_json::to_vec(&(hashes, &self.mods, &self.issues)).expect("plain keys"))
    }
    fn modern(&self) -> bool {
        self.slots.iter().any(|(k, v)| {
            k.0 != File::Options
                && v.value
                    .split(',')
                    .any(|s| s.starts_with("MOUSE_") || s == "KP_MINUS")
        }) || self
            .owner
            .version
            .split('.')
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .is_some_and(|n| n >= 26)
    }
}

pub struct Change {
    action: Action,
    pub was: String,
    pub now: String,
    encoded: String,
    key: String,
    pub reason: Option<&'static str>,
}
impl Change {
    pub fn group(&self) -> &'static str {
        self.action.0.name()
    }
    pub fn label(&self) -> String {
        self.action.label()
    }
    pub fn identifier(&self) -> String {
        if self.action.1.is_empty() {
            self.action.2.clone()
        } else {
            format!("{} / {}", self.action.1, self.action.2)
        }
    }
}
pub struct Review {
    source: Owner,
    target: Owner,
    source_proof: String,
    target_proof: String,
    history: Option<String>,
    rows: Vec<Change>,
    occupants: Vec<logic::Occupant>,
    same: usize,

    target_only: usize,

    omitted: Vec<String>,
    issues: Vec<String>,
    initialize: bool,
}
impl Review {
    pub fn rows(&self) -> &[Change] {
        &self.rows
    }
    pub fn notes(&self) -> &[String] {
        &self.issues
    }
    pub fn initialize(&self) -> bool {
        self.initialize
    }
    pub fn same(&self) -> usize {
        self.same
    }
    pub fn skipped(&self) -> usize {
        self.omitted.len()
    }
    pub fn omitted(&self) -> &[String] {
        &self.omitted
    }
    pub fn retained(&self) -> usize {
        self.target_only
    }
    pub fn target(&self) -> &str {
        &self.target.id
    }
    pub fn source(&self) -> &str {
        &self.source.id
    }
}
impl AppService {
    /// Blocking disk read. No directory, marker, or options file is created.
    pub fn preview_keys(&self, from: &str, to: &str) -> Result<Review> {
        if from == to {
            return Err("请选择另一份游戏作为来源。".into());
        }
        let source = Snapshot::inspect(self, from, false)?;
        let target = Snapshot::inspect(self, to, true)?;
        if source.owner.identity == target.owner.identity {
            return Err("两份游戏使用同一份设置，无需继承。".into());
        }
        let modern = target.modern();
        let mut issues: Vec<_> = source
            .issues
            .iter()
            .map(|s| format!("来源　{s}"))
            .chain(target.issues.iter().map(|s| format!("目标　{s}")))
            .collect();
        let initialize = source.slots.is_empty() || target.slots.is_empty();
        if initialize {
            issues.clear();
            issues.push(
                match (source.slots.is_empty(), target.slots.is_empty()) {
                    (true, true) => {
                        "两份游戏都还没有可识别的按键。请分别启动一次，进入主菜单后正常退出。"
                    }
                    (true, _) => "来源游戏没有可识别的快捷键。请先启动它并正常退出，或更换来源。",
                    _ => "目标游戏还没有可识别的快捷键。请先启动一次，进入主菜单后正常退出。",
                }
                .into(),
            );
        }
        let mut review = Review {
            initialize,
            source_proof: source.proof(),
            target_proof: target.proof(),
            history: store::history_hash(&target.owner)?,
            source: source.owner,
            target: target.owner,
            rows: vec![],
            occupants: vec![],
            same: 0,

            target_only: 0,

            omitted: Vec::new(),
            issues,
        };
        review.compare(&source.slots, &target.slots, modern);
        Ok(review)
    }
}

#[cfg(test)]
mod tests;
