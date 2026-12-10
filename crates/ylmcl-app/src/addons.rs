//! A per-root deployment ledger. Readers, selectors and archives are adapters,
//! not authorities; the only writer is the observed, confirmed transaction.
mod local;

use crate::{instances, player::checked_under, runtime, AppService};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use ylmcl_contract::{CommandError, ErrorCode};
use ylmcl_core::SafeRelativePath;
use ylmcl_storage::{install::InstallTransaction, Integrity};

const INDEX: &str = ".ylmcl/addons/index.json";
const STORE: &str = ".ylmcl/addons/objects";
const MAX_RECEIPT: usize = 8 * 1024 * 1024;
const MAX_PATHS: usize = 5000;
const MAX_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAddonSource {
    pub path: PathBuf,
    /// File target for a single file, or target prefix for a directory/archive.
    /// Empty derives the filename or uses the instance root, respectively.
    pub target: String,
    pub unpack_zip: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub enum AddonEdit {
    Install {
        name: String,
        source: LocalAddonSource,
    },
    Replace {
        id: u64,
        source: LocalAddonSource,
    },
    Revise {
        id: u64,
        incoming: Option<LocalAddonSource>,
        withdraw: Vec<String>,
    },
    Remove {
        id: u64,
    },
}

impl AddonEdit {
    fn source(&self) -> Option<&LocalAddonSource> {
        match self {
            Self::Install { source, .. } | Self::Replace { source, .. } => Some(source),
            Self::Revise { incoming, .. } => incoming.as_ref(),
            Self::Remove { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonRequest {
    pub edit: AddonEdit,
    /// Authorizes cover of known files, never the loss of a later outside edit.
    pub cover: bool,
    #[serde(default)]
    pub together: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonSummary {
    pub id: u64,
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonPreview {
    pub token: Option<String>,
    pub write: Vec<String>,
    pub remove: Vec<String>,
    pub overlap: Vec<String>,
    pub preserved: Vec<String>,
    pub group_blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct Material {
    sha256: String,
    sha1: String,
    size: u64,
}
type Members = BTreeMap<String, Material>;
type Observations = BTreeMap<String, Option<Material>>;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Ledger {
    generation: u64,
    layers: Vec<Layer>,
    underlay: Observations,
    pins: Observations,
}

#[derive(Clone, Serialize, Deserialize)]
struct Layer {
    id: u64,
    name: String,
    members: Members,
}

impl Ledger {
    fn layer(&self, path: &str) -> Option<&Material> {
        self.layers
            .iter()
            .rev()
            .find_map(|layer| layer.members.get(path))
    }

    fn value(&self, path: &str) -> Option<&Material> {
        if let Some(pinned) = self.pins.get(path) {
            return pinned.as_ref();
        }
        self.layer(path)
            .or_else(|| self.underlay.get(path).and_then(Option::as_ref))
    }

    fn summary(self) -> Vec<AddonSummary> {
        self.layers
            .into_iter()
            .rev()
            .map(|layer| AddonSummary {
                id: layer.id,
                name: layer.name,
                members: layer.members.into_keys().collect(),
            })
            .collect()
    }

    fn materials(&self) -> BTreeSet<&Material> {
        self.layers
            .iter()
            .flat_map(|layer| layer.members.values())
            .chain(self.underlay.values().filter_map(Option::as_ref))
            .collect()
    }
}

struct Plan {
    preview: AddonPreview,
    next: Ledger,
    edits: Observations,
    observed: Observations,
    captured: BTreeMap<Material, String>,
    receipt: Option<String>,
    retired: Vec<Material>,
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::invalid_argument(message)
}

fn error(e: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::InstallFailed, e.to_string())
}

// Only the adapter defines where a game may receive managed data. The engine
// below has no notion of a Mod, configuration format, or layered ZIP format.
fn destination(path: &str) -> Result<String, CommandError> {
    let parsed = SafeRelativePath::parse(path).map_err(error)?;
    let path = parsed.as_str();
    let first = path
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if path.split('/').any(|s| s.starts_with('.'))
        || matches!(
            first.as_str(),
            "saves"
                | "world"
                | "libraries"
                | "assets"
                | "versions"
                | "runtime"
                | "natives"
                | "logs"
                | "crash-reports"
                | "instance.json"
        )
    {
        return Err(invalid(format!("附加内容不能写入保留位置：{path}")));
    }
    Ok(path.to_owned())
}

fn portable_slots<'a>(paths: impl IntoIterator<Item = &'a String>) -> Result<(), CommandError> {
    let mut nodes = BTreeMap::new();
    for path in paths {
        let valid = destination(path)?;
        if valid != *path {
            return Err(invalid("附加内容记录的路径不是标准相对路径。"));
        }
        for (prefix, file) in path
            .match_indices('/')
            .map(|(i, _)| (&path[..i], false))
            .chain(std::iter::once((path.as_str(), true)))
        {
            let folded = prefix.to_lowercase();
            if nodes
                .insert(folded, (prefix, file))
                .is_some_and(|prior| prior != (prefix, file))
            {
                return Err(invalid(format!(
                    "路径存在大小写别名或文件与目录重合：{path}"
                )));
            }
        }
    }
    Ok(())
}

fn inspect(root: &Path, path: &str) -> Result<Option<Material>, CommandError> {
    let path = checked_under(root, Path::new(path))?;
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() => material(&path).map(Some),
        Ok(_) => Err(invalid(format!("目标不是普通文件：{}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(error(e)),
    }
}

fn material(path: &Path) -> Result<Material, CommandError> {
    use sha2::Digest;
    use std::io::Read;
    let mut input = fs::File::open(path).map_err(error)?;
    if input.metadata().map_err(error)?.len() > MAX_BYTES {
        return Err(invalid("单个附加文件或被覆盖文件超过 1 GiB。"));
    }
    let mut strong = sha2::Sha256::new();
    let mut compatible = sha1::Sha1::new();
    let mut buffer = vec![0; 128 * 1024];
    let mut size = 0;
    loop {
        let bytes = input.read(&mut buffer).map_err(error)?;
        if bytes == 0 {
            break;
        }
        size += bytes as u64;
        if size > MAX_BYTES {
            return Err(invalid("读取的文件超过 1 GiB。"));
        }
        strong.update(&buffer[..bytes]);
        compatible.update(&buffer[..bytes]);
    }
    Ok(Material {
        sha256: format!("{:x}", strong.finalize()),
        sha1: format!("{:x}", compatible.finalize()),
        size,
    })
}

fn read_ledger(root: &Path) -> Result<(Ledger, Option<String>), CommandError> {
    let path = checked_under(root, Path::new(INDEX))?;
    let data = match fs::File::open(&path) {
        Ok(f) => {
            use std::io::Read;
            let mut bytes = Vec::new();
            f.take((MAX_RECEIPT + 1) as u64)
                .read_to_end(&mut bytes)
                .map_err(error)?;
            if bytes.len() > MAX_RECEIPT {
                return Err(invalid("附加内容记录过大。"));
            }
            bytes
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Ledger::default(), None)),
        Err(e) => return Err(error(e)),
    };
    let value: Ledger = serde_json::from_slice(&data).map_err(error)?;
    let mut ids = BTreeSet::new();
    if value
        .layers
        .iter()
        .any(|l| l.id == 0 || l.id > value.generation || !ids.insert(l.id))
    {
        return Err(invalid("附加内容记录中有无效的集合编号。"));
    }
    portable_slots(
        value
            .underlay
            .keys()
            .chain(value.pins.keys())
            .chain(value.layers.iter().flat_map(|l| l.members.keys())),
    )?;
    Ok((value, Some(ylmcl_storage::sha1_hex(&data))))
}

fn ledger(root: &Path) -> Result<Ledger, CommandError> {
    Ok(read_ledger(root)?.0)
}

fn revise(
    old: &Ledger,
    request: &AddonRequest,
    incoming: &Members,
) -> Result<(Ledger, BTreeSet<String>), CommandError> {
    let mut next = old.clone();
    next.generation = old
        .generation
        .checked_add(1)
        .ok_or_else(|| invalid("修订编号用尽。"))?;
    let mut touched = BTreeSet::new();
    let id = match &request.edit {
        AddonEdit::Install { name, .. } => {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
                return Err(invalid("请使用 1–80 字的集合名称。"));
            }
            next.layers.push(Layer {
                id: next.generation,
                name: name.into(),
                members: Members::new(),
            });
            next.generation
        }
        AddonEdit::Replace { id, .. } | AddonEdit::Revise { id, .. } | AddonEdit::Remove { id } => {
            *id
        }
    };
    let position = next
        .layers
        .iter()
        .position(|l| l.id == id)
        .ok_or_else(|| invalid("附加集合已不存在，请刷新。"))?;
    let layer = &mut next.layers[position];
    match &request.edit {
        AddonEdit::Remove { .. } => {
            touched.extend(layer.members.keys().cloned());
            next.layers.remove(position);
        }
        AddonEdit::Revise {
            incoming: _,
            withdraw,
            ..
        } => {
            for entry in withdraw {
                // A path can select one file or a subtree. It cannot select another layer.
                let path = destination(entry)?;
                let children = format!("{path}/");
                let before = touched.len();
                layer.members.retain(|p, _| {
                    let select = p == &path || p.starts_with(&children);
                    if select {
                        touched.insert(p.clone());
                    }
                    !select
                });
                if touched.len() == before {
                    return Err(invalid(format!("集合中找不到要撤销的路径：{entry}")));
                }
            }
            layer.members.extend(incoming.clone());
            touched.extend(incoming.keys().cloned());
        }
        AddonEdit::Install { .. } | AddonEdit::Replace { .. } => {
            touched.extend(layer.members.keys().chain(incoming.keys()).cloned());
            layer.members.clone_from(incoming);
        }
    }
    if touched.len() > MAX_PATHS
        || touched.is_empty() && !matches!(request.edit, AddonEdit::Remove { .. })
    {
        return Err(invalid("请选择有内容的来源；一次最多协调 5,000 个文件。"));
    }
    portable_slots(
        old.underlay
            .keys()
            .chain(next.layers.iter().flat_map(|l| l.members.keys())),
    )?;
    Ok((next, touched))
}

fn plan(
    root: &Path,
    old: &Ledger,
    receipt: Option<String>,
    request: &AddonRequest,
    incoming: &Members,
) -> Result<Plan, CommandError> {
    let (mut next, touched) = revise(old, request, incoming)?;
    let mut preview = AddonPreview {
        token: None,
        write: Vec::new(),
        remove: Vec::new(),
        overlap: Vec::new(),
        preserved: Vec::new(),
        group_blocked: false,
    };
    let mut edits = Observations::new();
    let mut observed = Observations::new();
    let mut captured = BTreeMap::new();
    for path in touched {
        let live = inspect(root, &path)?;
        if old.underlay.contains_key(&path) {
            if live.as_ref() != old.value(&path) {
                next.pins.insert(path.clone(), live.clone());
            }
        } else {
            if let Some(file) = &live {
                captured.insert(file.clone(), path.clone());
            }
            next.underlay.insert(path.clone(), live.clone());
        }
        let wanted = next.value(&path).cloned();
        if next.pins.contains_key(&path) {
            preview.preserved.push(path.clone());
        }
        if live != wanted {
            // A newly introduced claim over an existing differing file needs
            // explicit cover. Updating the visible owner needs no second opt-in.
            let introduces = match &request.edit {
                AddonEdit::Install { .. } => true,
                AddonEdit::Replace { id, .. } | AddonEdit::Revise { id, .. } => !old
                    .layers
                    .iter()
                    .any(|l| l.id == *id && l.members.contains_key(&path)),
                AddonEdit::Remove { .. } => false,
            };
            if introduces && live.is_some() && wanted.is_some() {
                preview.overlap.push(path.clone());
            }
            if wanted.is_some() {
                preview.write.push(path.clone());
            } else {
                preview.remove.push(path.clone());
            }
            edits.insert(path.clone(), wanted);
        }
        if next.layer(&path).is_none() {
            next.underlay.remove(&path);
            next.pins.remove(&path);
        }
        observed.insert(path, live);
    }
    if captured.keys().map(|f| f.size).sum::<u64>() > MAX_BYTES {
        return Err(invalid("本次需保留的下层文件超过 1 GiB。"));
    }
    preview.group_blocked = request.together && !preview.preserved.is_empty();
    if !preview.group_blocked && (preview.overlap.is_empty() || request.cover) {
        let witness = serde_json::to_vec(&(root, &receipt, &next, request, &observed, &edits))
            .map_err(error)?;
        preview.token = Some(ylmcl_storage::sha1_hex(&witness));
    }
    let retired = old
        .materials()
        .difference(&next.materials())
        .map(|file| (*file).clone())
        .collect();
    Ok(Plan {
        preview,
        next,
        observed,
        edits,
        captured,
        receipt,
        retired,
    })
}

fn object(file: &Material) -> Result<PathBuf, CommandError> {
    if file.sha256.len() != 64
        || !file
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(invalid("附加内容记录的摘要无效。"));
    }
    Ok(Path::new(STORE).join(&file.sha256))
}

async fn publish(root: &Path, input: local::Prepared, plan: Plan) -> Result<(), CommandError> {
    if serde_json::to_vec_pretty(&plan.next).map_err(error)?.len() > MAX_RECEIPT {
        return Err(invalid("修订后的记录超过安全大小，未修改实例。"));
    }
    let mut tx = InstallTransaction::begin(root).await.map_err(error)?;
    let staged = async {
        let mut files = input.files;
        for (material, path) in plan.captured {
            files
                .entry(material)
                .or_insert(checked_under(root, Path::new(&path))?);
        }
        for (material, path) in &files {
            let relative = object(material)?;
            let target = checked_under(root, &relative)?;
            if target.try_exists().map_err(error)? {
                if self::material(&target)? != *material {
                    return Err(invalid("附加材料已被修改，未应用变更。"));
                }
                continue;
            }
            tx.require_current(&relative, None).map_err(error)?;
            stage(&mut tx, &relative, path, material).await?;
        }
        for (path, value) in plan.edits {
            let relative = Path::new(&path);
            checked_under(root, relative)?;
            let observed = plan.observed[&path].as_ref().map(|f| f.sha1.clone());
            if let Some(value) = value {
                let file = match files.get(&value) {
                    Some(file) => file.clone(),
                    None => checked_under(root, &object(&value)?)?,
                };
                tx.require_current(relative, observed).map_err(error)?;
                stage(&mut tx, relative, &file, &value).await?;
            } else if let Some(hash) = observed {
                tx.stage_remove(relative, hash).map_err(error)?;
            }
        }
        for file in plan.retired {
            let relative = object(&file)?;
            let path = checked_under(root, &relative)?;
            if path.try_exists().map_err(error)? {
                tx.stage_remove(&relative, file.sha1).map_err(error)?;
            }
        }
        tx.require_current(Path::new(INDEX), plan.receipt)
            .map_err(error)?;
        tx.stage_json(INDEX, &plan.next).await.map_err(error)
    }
    .await;
    if let Err(e) = staged {
        tx.abort().await.map_err(error)?;
        return Err(e);
    }
    let done = tx.commit_retained().await.map_err(error)?;
    if let Err(e) = done.cleanup().await {
        ylmcl_storage::diagnostic!("addon cleanup will be recovered: {e}");
    }
    Ok(())
}

async fn stage(
    tx: &mut InstallTransaction,
    relative: &Path,
    source: &Path,
    material: &Material,
) -> Result<(), CommandError> {
    let mut input = tokio::fs::File::open(source).await.map_err(error)?;
    let integrity = Integrity::sha1(&material.sha1, Some(material.size)).map_err(error)?;
    tx.stage_file(relative, &mut input, integrity)
        .await
        .map_err(error)
}

pub(crate) fn claims(root: &Path) -> Result<(u64, BTreeSet<String>), CommandError> {
    let state = ledger(root)?;
    Ok((
        state.generation,
        state
            .layers
            .into_iter()
            .flat_map(|l| l.members.into_keys().map(|p| p.to_lowercase()))
            .collect(),
    ))
}

impl AppService {
    fn addon_scope(&self, id: &str) -> Result<(PathBuf, runtime::GameWriteGuard), CommandError> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        let guard = runtime::GameWriteGuard::acquire(
            &self.coordination,
            runtime::SessionScope::for_instance(&instance),
            runtime::BusyOwner::Config("addon-content".into()),
        )?;
        let root = instance.game_dir();
        if crate::player::is_link(&fs::symlink_metadata(&root).map_err(error)?) {
            return Err(invalid("不要在重定向的游戏目录中管理附加内容。"));
        }
        let root = root.canonicalize().map_err(error)?;
        if !guard.owns(&runtime::SessionScope::for_game_dir(&root)) {
            return Err(invalid("游戏目录已变化，请刷新后重试。"));
        }
        checked_under(&root, Path::new(".ylmcl"))?;
        Ok((root, guard))
    }

    pub async fn addons(&self, id: &str) -> Result<Vec<AddonSummary>, CommandError> {
        let (root, _guard) = self.addon_scope(id)?;
        let _publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        Ok(ledger(&root)?.summary())
    }

    pub async fn preview_addon(
        &self,
        id: &str,
        request: AddonRequest,
    ) -> Result<AddonPreview, CommandError> {
        let (root, guard) = self.addon_scope(id)?;
        let publication = ylmcl_orchestrator::lock_client_root(&root)
            .await
            .map_err(error)?;
        tokio::task::spawn_blocking(move || {
            let (_guard, _publication) = (guard, publication);
            let input = local::prepare(request.edit.source())?;
            let (old, receipt) = read_ledger(&root)?;
            Ok(plan(&root, &old, receipt, &request, &input.members)?.preview)
        })
        .await
        .map_err(error)?
    }

    pub async fn apply_addon(
        &self,
        id: &str,
        request: AddonRequest,
        token: String,
    ) -> Result<Vec<AddonSummary>, CommandError> {
        let service = self.clone();
        let id = id.to_owned();
        // The scope and transaction outlive a closing window or caller.
        tokio::spawn(async move {
            let (root, _guard) = service.addon_scope(&id)?;
            let _publication = ylmcl_orchestrator::lock_client_root(&root)
                .await
                .map_err(error)?;
            let (input, decision) = {
                let root = root.clone();
                tokio::task::spawn_blocking(move || {
                    let input = local::prepare(request.edit.source())?;
                    let (old, receipt) = read_ledger(&root)?;
                    let decision = plan(&root, &old, receipt, &request, &input.members)?;
                    Ok::<_, CommandError>((input, decision))
                })
                .await
                .map_err(error)??
            };
            if decision.preview.token.as_deref() != Some(token.as_str()) {
                return Err(invalid(
                    "来源、目标或选择已变化，请重新预览。未修改游戏文件。",
                ));
            }
            publish(&root, input, decision).await?;
            Ok(ledger(&root)?.summary())
        })
        .await
        .map_err(error)?
    }
}
