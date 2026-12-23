use super::*;
use ylmcl_storage::{InstallTransaction, Integrity};

const HISTORY_LIMIT: u64 = 8 * 1024 * 1024;
const STALE: &str = "预览后设置或模组已变化。请重新核对，再决定要继承的键位。";
const UNDO_STALE: &str = "继承后游戏目录或配置已变化。为保留后来的修改，不能直接撤销。";

#[derive(Serialize, Deserialize)]
struct History {
    version: u8,
    game: String,
    directory: Identity,
    files: BTreeMap<File, Backup>,
}
#[derive(Serialize, Deserialize)]
struct Backup {
    before: String,
    after: String,
    original: Vec<(Action, String)>,
}
pub struct Undo {
    target: Owner,
    receipt: String,
    count: usize,
}
impl Undo {
    pub fn count(&self) -> usize {
        self.count
    }
}
fn marker(owner: &Owner) -> String {
    format!(".ylmcl/keybinds/{}.json", sha1_hex(owner.id.as_bytes()))
}
pub(super) fn history_hash(owner: &Owner) -> Result<Option<String>> {
    Ok(read(&owner.root, &marker(owner), HISTORY_LIMIT, true)?.map(|t| sha1_hex(t.as_bytes())))
}
fn previous(owner: &Owner) -> Result<Option<(History, String)>> {
    let Some(text) = read(&owner.root, &marker(owner), HISTORY_LIMIT, true)? else {
        return Ok(None);
    };
    let history: History = serde_json::from_str(&text).map_err(|_| "无法读取上次继承记录。")?;
    if history.version != 1 || history.game != owner.id || history.directory != owner.identity {
        return Err(UNDO_STALE.into());
    }
    if history.files.is_empty() {
        return Ok(None);
    }
    Ok(Some((history, sha1_hex(text.as_bytes()))))
}
struct Writes {
    owner: Owner,
    documents: BTreeMap<File, (String, String)>,
    expected: Option<String>,
    history: History,
}
impl Writes {
    fn new(owner: Owner, expected: Option<String>) -> Self {
        let history = History {
            version: 1,
            game: owner.id.clone(),
            directory: owner.identity,
            files: BTreeMap::new(),
        };
        Self {
            owner,
            expected,
            history,
            documents: BTreeMap::new(),
        }
    }
    async fn commit(self, app: &AppService) -> Result<()> {
        let root = &self.owner.root;
        let prefix = self.owner.dir.strip_prefix(root).map_err(err)?;
        let record = marker(&self.owner);
        if serde_json::to_vec_pretty(&self.history).map_err(err)?.len() > HISTORY_LIMIT as usize {
            return Err("本次继承的键位太多，请分组核对。".into());
        }
        let mut tx = InstallTransaction::begin(root).await.map_err(err)?;
        let prepared = async {
            for (file, (digest, text)) in &self.documents {
                let destination = prefix.join(file.path());
                tx.require_current(&destination, Some(digest.clone()))
                    .map_err(err)?;
                let integrity = Integrity::sha1(sha1_hex(text.as_bytes()), Some(text.len() as u64))
                    .map_err(err)?;
                tx.stage_file(&destination, &mut text.as_bytes(), integrity)
                    .await
                    .map_err(err)?;
            }
            tx.require_current(Path::new(&record), self.expected.clone())
                .map_err(err)?;
            tx.stage_json(&record, &self.history).await.map_err(err)?;
            self.owner.check(app, true)?;
            for (file, (digest, _)) in &self.documents {
                let current = read(&self.owner.dir, &file.path(), LIMIT, true)?.ok_or(STALE)?;
                if sha1_hex(current.as_bytes()) != *digest {
                    return Err(STALE.into());
                }
            }
            if history_hash(&self.owner)? != self.expected {
                return Err(STALE.into());
            }
            Ok::<_, String>(())
        }
        .await;
        if let Err(e) = prepared {
            tx.abort().await.map_err(err)?;
            return Err(e);
        }
        let done = tx.commit_retained().await.map_err(err)?;
        if let Err(e) = done.cleanup().await {
            ylmcl_storage::diagnostic!("keybind transaction cleanup deferred: {e}");
        }
        Ok(())
    }
}

impl AppService {
    pub fn key_undo(&self, to: &str) -> Result<Option<Undo>> {
        let target = Owner::resolve(self, to, true)?;
        Ok(previous(&target)?.map(|(history, receipt)| Undo {
            target,
            receipt,
            count: history.files.values().map(|b| b.original.len()).sum(),
        }))
    }

    // Called on a blocking worker with a Tokio runtime. Keep the guards
    // through publication, even if the originating view has gone away.
    fn key_write(&self, owner: &Owner, plan: impl FnOnce() -> Result<Writes>) -> Result<()> {
        owner.check(self, true)?;
        let data = self.require_data_dir().map_err(err)?;
        let game = instances::load(data, &owner.id).map_err(err)?;
        let scope = runtime::SessionScope::for_instance(&game);
        let guard = runtime::GameWriteGuard::acquire(
            &self.coordination,
            scope,
            runtime::BusyOwner::Config("keybinds".into()),
        )
        .map_err(|_| "游戏正在运行或更改文件，请先退出游戏并等待其他任务完成。")?;
        let _settings = crate::version_settings::lock(data, &owner.id).map_err(err)?;
        resource_install::writable_resource_root(data, &owner.id, &guard).map_err(err)?;
        checked_under(&owner.root, Path::new(".ylmcl")).map_err(err)?;
        let rt = tokio::runtime::Handle::try_current().map_err(err)?;
        let _lease = rt
            .block_on(ylmcl_orchestrator::lock_client_root(&owner.root))
            .map_err(err)?;
        owner.check(self, true)?;
        let writes = plan()?;
        rt.block_on(writes.commit(self))
    }

    pub fn apply_keys(
        &self,
        review: &Review,
        selected: &BTreeSet<usize>,
        allow_risks: bool,
    ) -> Result<()> {
        if selected.is_empty() || selected.iter().any(|i| *i >= review.rows.len()) {
            return Err("请先选择要继承的键位。".into());
        }
        if !allow_risks
            && (selected.iter().any(|i| review.rows[*i].reason.is_some())
                || !review.conflicts(selected).is_empty())
        {
            return Err("还有需要确认的按键，请先核对。".into());
        }
        self.key_write(&review.target, || {
            let source = Snapshot::inspect(self, &review.source.id, false)?;
            let target = Snapshot::inspect(self, &review.target.id, true)?;
            if source.owner != review.source
                || source.proof() != review.source_proof
                || target.owner != review.target
                || target.proof() != review.target_proof
                || history_hash(&target.owner)? != review.history
            {
                return Err(STALE.into());
            }
            let mut writes = Writes::new(target.owner, review.history.clone());
            for (file, raw) in target.raw {
                let mut edits = vec![];
                let mut original = vec![];
                for i in selected {
                    let row = &review.rows[*i];
                    if row.action.0 != file {
                        continue;
                    }
                    let span = target.slots.get(&row.action).ok_or(STALE)?.range.clone();
                    original.push((row.action.clone(), raw[span.clone()].to_string()));
                    edits.push((span, parse::encode(file, &row.encoded)));
                }
                if edits.is_empty() {
                    continue;
                }
                let updated = parse::patch(&raw, edits)?;
                if updated.len() > LIMIT as usize {
                    return Err("写入后配置过大。".into());
                }
                let check = parse::read(file, &updated)?;
                for (action, _) in &original {
                    let actual = check
                        .get(action)
                        .and_then(|v| logic::normalize(file, &v.value));
                    let expected = source
                        .slots
                        .get(action)
                        .and_then(|v| logic::normalize(file, &v.value));
                    if actual.is_none() || actual != expected {
                        return Err("无法完整转换组合键，未写入。".into());
                    }
                }
                let before = sha1_hex(raw.as_bytes());
                writes.history.files.insert(
                    file,
                    Backup {
                        before: before.clone(),
                        after: sha1_hex(updated.as_bytes()),
                        original,
                    },
                );
                writes.documents.insert(file, (before, updated));
            }
            if writes.documents.is_empty() {
                return Err(STALE.into());
            }
            Ok(writes)
        })
    }

    pub fn undo_keys(&self, request: &Undo) -> Result<()> {
        self.key_write(&request.target, || {
            let owner = &request.target;
            let (history, hash) = previous(owner)?.ok_or(UNDO_STALE)?;
            if hash != request.receipt {
                return Err(UNDO_STALE.into());
            }
            let mut writes = Writes::new(Owner::resolve(self, &owner.id, true)?, Some(hash));
            for (file, backup) in history.files {
                let raw = read(&owner.dir, &file.path(), LIMIT, true)?.ok_or(UNDO_STALE)?;
                if sha1_hex(raw.as_bytes()) != backup.after {
                    return Err(UNDO_STALE.into());
                }
                let slots = parse::read(file, &raw)?;
                let mut edits = vec![];
                for (action, token) in backup.original {
                    let value = if file == File::Options {
                        token.clone()
                    } else {
                        serde_json::from_str::<String>(&token).map_err(err)?
                    };
                    if logic::normalize(file, &value).is_none() || value.contains(['\n', '\r']) {
                        return Err("撤销记录中的键位无效。".into());
                    }
                    edits.push((slots.get(&action).ok_or(UNDO_STALE)?.range.clone(), token));
                }
                let restored = parse::patch(&raw, edits)?;
                if sha1_hex(restored.as_bytes()) != backup.before {
                    return Err(UNDO_STALE.into());
                }
                writes.documents.insert(file, (backup.after, restored));
            }
            Ok(writes)
        })
    }
}

// Remember only a source ID. It never grants permission to write a game.
// User preference lives in the launcher profile, not in either game tree.
fn preference(to: &str) -> String {
    format!(
        "native-desktop/key-sources/{}.json",
        sha1_hex(to.as_bytes())
    )
}
impl AppService {
    pub fn key_source(&self, to: &str) -> Result<Option<String>> {
        let Some(text) = read(
            self.require_data_dir().map_err(err)?,
            &preference(to),
            4096,
            true,
        )?
        else {
            return Ok(None);
        };
        let (target, source): (String, Option<String>) =
            serde_json::from_str(&text).map_err(err)?;
        if target != to {
            return Err("来源记录属于另一份游戏。".into());
        }
        Ok(source)
    }
    pub fn remember_key_source(&self, to: &str, from: Option<&str>) -> Result<()> {
        let data = self.require_data_dir().map_err(err)?;
        instances::load(data, to).map_err(err)?;
        if let Some(id) = from {
            if id == to {
                return Err("请选择另一份来源游戏。".into());
            }
            instances::load(data, id).map_err(err)?;
        }
        let file = checked_under(data, Path::new(&preference(to))).map_err(err)?;
        ylmcl_storage::write_atomic_blocking(&file, &serde_json::to_vec(&(to, from)).map_err(err)?)
            .map_err(err)
    }
}
