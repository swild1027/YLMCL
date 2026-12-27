//! A separate deployment pool inside the registered Minecraft root.
//! The original directories never become ordinary installation targets.
use super::*;
use sha2::{Digest, Sha256, Sha512};
use std::time::Duration;
type Result<T> = std::result::Result<T, CommandError>;
const REFUSED: &str = "仅能对同一游戏目录下、有各自模组文件夹的本机 NTFS 版本原地去重。";

pub(super) fn member(p: &str) -> bool {
    p.split('/').count() == 2 && !p.contains('\\') && ylmcl_core::pack_repair::eligible(p)
}
fn relative(dir: &Path) -> bool {
    let Ok(v) = dir.strip_prefix("versions") else {
        return false;
    };
    let mut parts = v.components();
    matches!(parts.next(), Some(std::path::Component::Normal(_)))
        && matches!(parts.next(), None | Some(std::path::Component::Normal(_)))
        && v.components()
            .nth(1)
            .is_none_or(|c| c.as_os_str() == "game" || c.as_os_str() == ".minecraft")
        && parts.next().is_none()
}
pub(super) fn valid_row(id: &str, row: &Enrollment) -> bool {
    id.starts_with("local-") && relative(&row.game) && row.files.keys().all(|p| member(p))
}
pub(super) fn location(data: &Path, i: &LoadedInstance) -> Result<(PathBuf, PathBuf)> {
    if !i.is_local() {
        return visible_game(&local(data)?, i);
    }
    let dirs = crate::game_files::GameDirs::for_instance(i)?;
    let rel = dirs.writable.strip_prefix(&dirs.root).map_err(failure)?;
    let version = i.runtime_version()?;
    if !i.id().starts_with("local-")
        || !relative(rel)
        || !rel.starts_with(Path::new("versions").join(&version))
    {
        return Err(failure(REFUSED));
    }
    let root = local(&dirs.root)?;
    let game = checked(&root, rel)?;
    if !game.is_dir() || deployment::directory_volume(&game) != Some("NTFS") {
        return Err(failure(REFUSED));
    }
    Ok((game, rel.to_owned()))
}
pub(super) fn store(data: &Path, i: &LoadedInstance, shared: bool) -> Result<Option<Store>> {
    if !i.is_local() {
        return Store::open_with_lease(data, false, shared);
    }
    location(data, i)?;
    Store::open_scoped(local(&i.game_dir())?, false, shared, true)
}

pub(super) fn source(app: &AppService) -> Result<&str> {
    let base = app.config.modrinth_api_url.trim_end_matches('/');
    if base == crate::resource_source::DEFAULT_MODRINTH_API_URL
        || (cfg!(debug_assertions) && base.starts_with("http://127.0.0.1:"))
    {
        return Ok(base);
    }
    Err(failure("需要使用 Modrinth 官方来源核验发行文件"))
}
pub(super) fn client() -> Result<reqwest::Client> {
    crate::service::transport::http_builder()
        .user_agent(concat!(
            "YLMCL/",
            env!("CARGO_PKG_VERSION"),
            " (managed storage)"
        ))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(failure)
}
pub(super) fn cdn(base: &str, value: &str) -> bool {
    reqwest::Url::parse(value).is_ok_and(|u| {
        (u.scheme() == "https"
            && u.host_str() == Some("cdn.modrinth.com")
            && u.port().is_none()
            && u.path().starts_with("/data/")
            && u.username().is_empty()
            && u.password().is_none())
            || (cfg!(debug_assertions)
                && base.starts_with("http://127.0.0.1:")
                && value.starts_with(&format!("{base}/")))
    })
}
pub(crate) async fn lookup(
    app: &AppService,
    items: &BTreeMap<String, u64>,
) -> Result<BTreeMap<String, String>> {
    Ok(lookup_sources(app, items)
        .await?
        .into_iter()
        .map(|(k, v)| (k, v.url))
        .collect())
}

#[derive(Clone)]
pub(super) struct Source {
    pub(super) url: String,
    sha512: Option<String>,
}

pub(super) async fn lookup_sources(
    app: &AppService,
    items: &BTreeMap<String, u64>,
) -> Result<BTreeMap<String, Source>> {
    let base = source(app)?;
    let api = client()?;
    let mut out = BTreeMap::new();
    for group in items.keys().collect::<Vec<_>>().chunks(48) {
        let mut response = api
            .post(format!("{base}/version_files"))
            .json(&serde_json::json!({"hashes":group,"algorithm":"sha1"}))
            .send()
            .await
            .map_err(|_| failure("无法连接 Modrinth，请检查网络后重试"))?;
        if !response.status().is_success() {
            return Err(failure("Modrinth 暂时无法核对来源，请稍后重试"));
        }
        let mut body = Vec::new();
        while let Some(bytes) = response.chunk().await.map_err(failure)? {
            if body.len() + bytes.len() > 8 << 20 {
                return Err(failure("来源响应超过限制"));
            }
            body.extend_from_slice(&bytes);
        }
        let page: serde_json::Value = serde_json::from_slice(&body).map_err(failure)?;
        for hash in group {
            let Some(files) = page[hash.as_str()]["files"].as_array() else {
                continue;
            };
            for f in files {
                if f["hashes"]["sha1"].as_str() != Some(hash.as_str())
                    || f["size"].as_u64() != Some(items[*hash])
                {
                    continue;
                }
                if let Some(url) = f["url"].as_str().filter(|s| cdn(base, s)) {
                    let sha512 = f["hashes"]["sha512"]
                        .as_str()
                        .filter(|s| s.len() == 128 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                        .map(str::to_ascii_lowercase);
                    out.insert(
                        (*hash).clone(),
                        Source {
                            url: url.to_owned(),
                            sha512,
                        },
                    );
                    break;
                }
            }
        }
    }
    Ok(out)
}
// Only a matching publisher SHA-512, computed on the same read as the
// reviewed SHA-256, can avoid fetching the entire original. Require a live
// CDN response for the exact resource. Repair always reads the full body.
pub(super) async fn check_source(
    api: &reqwest::Client,
    source: &Source,
    local: Option<&[u8; 64]>,
    key: &str,
    len: u64,
) -> Result<()> {
    use reqwest::{
        header::{ACCEPT_ENCODING, CONTENT_RANGE, RANGE},
        StatusCode,
    };
    if let (Some(expected), Some(actual)) = (&source.sha512, local) {
        if hex::encode(actual) != *expected {
            return Err(failure(
                "本地文件与 Modrinth 发行文件的 SHA-512 不一致，未建立新链接。",
            ));
        }
        let mut r = api
            .get(&source.url)
            .header(RANGE, "bytes=0-0")
            .header(ACCEPT_ENCODING, "identity")
            .send()
            .await
            .map_err(|_| failure("暂时无法确认发行原件可下载，未建立新链接。"))?;
        match r.status() {
            StatusCode::PARTIAL_CONTENT => {
                let expected_range = format!("bytes 0-0/{len}");
                if r.headers().get(CONTENT_RANGE).and_then(|v| v.to_str().ok())
                    != Some(expected_range.as_str())
                    || r.content_length().is_some_and(|n| n != 1)
                {
                    return Err(failure("发行原件的分段响应与预期不符。"));
                }
                let mut n = 0;
                while let Some(block) = r.chunk().await.map_err(failure)? {
                    n += block.len();
                    if n > 1 {
                        return Err(stale_pair());
                    }
                }
                return if n == 1 { Ok(()) } else { Err(stale_pair()) };
            }
            // A server may ignore Range and return the whole object. Consume
            // this response once instead of requesting the same bytes twice.
            StatusCode::OK => return verify_body(r, key, len, None).await,
            StatusCode::RANGE_NOT_SATISFIABLE
            | StatusCode::NOT_IMPLEMENTED
            | StatusCode::BAD_REQUEST => drop(r),
            _ => return Err(failure("发行原件暂不可用，未建立新链接。")),
        }
    }
    verify(api, &source.url, key, len, None).await
}

pub(super) async fn verify(
    api: &reqwest::Client,
    url: &str,
    key: &str,
    len: u64,
    path: Option<&Path>,
) -> Result<()> {
    let r = api
        .get(url)
        .send()
        .await
        .map_err(|_| failure("无法取得独立原件，未启用新共享"))?;
    verify_body(r, key, len, path).await
}
async fn verify_body(
    mut r: reqwest::Response,
    key: &str,
    len: u64,
    path: Option<&Path>,
) -> Result<()> {
    if !r.status().is_success() || r.content_length().is_some_and(|n| n != len) {
        return Err(failure("发行文件不可用或长度已改变"));
    }
    let mut dest = if let Some(path) = path {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(failure)?;
        }
        Some(fs::File::create_new(path).map_err(failure)?)
    } else {
        None
    };
    let mut sha = Sha256::new();
    let mut n = 0;
    while let Some(block) = r.chunk().await.map_err(failure)? {
        n += block.len() as u64;
        if n > len {
            return Err(stale_pair());
        }
        sha.update(&block);
        if let Some(f) = &mut dest {
            std::io::Write::write_all(f, &block).map_err(failure)?
        }
    }
    if n != len || format!("{:x}", sha.finalize()) != key {
        return Err(failure("文件与独立发行原件不同，已停止"));
    }
    if let Some(f) = dest {
        f.sync_all().map_err(failure)?
    }
    Ok(())
}
pub(super) async fn restore(
    app: &AppService,
    sha: &str,
    key: &str,
    size: u64,
    dest: &Path,
) -> Result<()> {
    let links = lookup(app, &BTreeMap::from([(sha.to_owned(), size)])).await?;
    let url = links
        .get(sha)
        .ok_or_else(|| failure("发行源已不可用，请提供匹配的独立原文件"))?;
    verify(&client()?, url, key, size, Some(dest)).await
}
fn pair(data: &Path, ids: [&str; 2]) -> Result<([LoadedInstance; 2], PathBuf)> {
    let a = instances::load(data, ids[0])?;
    let b = instances::load(data, ids[1])?;
    if !a.is_local()
        || !b.is_local()
        || a.id() == b.id()
        || a.game_dir() != b.game_dir()
        || !a.is_installed()
        || !b.is_installed()
    {
        return Err(failure(REFUSED));
    }
    let root = local(&a.game_dir())?;
    Ok(([a, b], root))
}

fn candidate(
    roots: &PairRoots<'_>,
    store: Option<&Store>,
    name: &str,
    mut extra: Option<&mut Sha512>,
) -> Result<Option<Projection>> {
    if !member(name) {
        return Ok(None);
    }
    let mut inputs = Vec::new();
    let mut paths = Vec::new();
    for (id, dir, _) in roots {
        if let Some(row) = store.and_then(|s| s.ledger.instances.get(*id)) {
            if !row.enabled || row.opted_out.contains(name) || row.files.contains_key(name) {
                return Ok(None);
            }
        }
        let mut files = names_for(dir, name)?;
        if files.len() != 1 {
            return Ok(None);
        }
        let (path, full, mut f) = files.pop().unwrap();
        let state = f.state().map_err(failure)?;
        if path != name || state.len == 0 || state.links != 1 || !f.eligible_volume() {
            return Ok(None);
        }
        if let Some((_, first, _)) = inputs.first() {
            let first: &deployment::FileState = first;
            if state.len != first.len || state.id == first.id || !state.id.same_volume(first.id) {
                return Ok(None);
            }
        }
        let (sha, key) = if let Some(hasher) = extra.take() {
            f.digest_observing(|chunk| {
                hasher.update(chunk);
                Ok(())
            })
        } else {
            f.digest()
        }
        .map_err(failure)?;
        paths.push(full);
        inputs.push((f, state, (sha, key)));
    }
    if inputs[0].2 != inputs[1].2 {
        return Ok(None);
    }
    let (sha1, key) = inputs[0].2.clone();
    Ok(Some(Projection {
        names: vec![name.to_owned(); 2],
        size: inputs[0].1.len,
        sha1,
        key,
        paths,
        inputs: inputs
            .into_iter()
            .map(|(f, state, (_, key))| (f, state, key))
            .collect(),
    }))
}
fn check_scope(roots: &PairRoots<'_>, store: Option<&Store>) -> Result<()> {
    if roots[0].1 == roots[1].1 {
        return Err(failure(REFUSED));
    }
    for (id, game, _) in roots {
        let current = enrollment(store, id, game, sharing_marker(game)?)?;
        let known = current
            .into_iter()
            .flat_map(|r| r.files.keys().map(|n| n.to_ascii_lowercase()))
            .collect();
        check_unregistered_mods(game, &known, true)?;
    }
    Ok(())
}
fn scan(data: &Path, ids: [&str; 2], control: SharingControl) -> Result<SharingPreview> {
    let ([a, b], pool) = pair(data, ids)?;
    let (l, lr) = location(data, &a)?;
    let (r, rr) = location(data, &b)?;
    let store = store(data, &a, true)?;
    let roots = [(a.id(), l, lr), (b.id(), r, rr)];
    check_scope(&roots, store.as_ref())?;
    let mut plan = SharingPreview {
        control,
        mods: 0,
        packs: 0,
        assets: 0,
        game_files: 0,
        candidates: 0,
        logical_savings_bytes: 0,
        games: [
            ReviewedGame::from_game(&a, &roots[0].1),
            ReviewedGame::from_game(&b, &roots[1].1),
        ],
        pool_enabled: store.as_ref().is_some_and(|s| s.ledger.enabled),
        candidates_by_path: BTreeMap::new(),
        recovery: Some(BTreeMap::new()),
    };
    let claims = crate::addons::claims(&pool)?.1;
    for dir in ["mods", "resourcepacks", "shaderpacks"] {
        let d = checked(&roots[0].1, Path::new(dir))?;
        if !d.try_exists().map_err(failure)? {
            continue;
        }
        for file in fs::read_dir(d).map_err(failure)? {
            plan.control.check()?;
            let f = file.map_err(failure)?;
            let Some(base) = f.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let name = format!("{dir}/{base}");
            if !member(&name)
                || claimed(&roots, &claims, &name)
                || !checked(&roots[1].1, Path::new(&name))?.is_file()
            {
                continue;
            }
            let mut hasher = Sha512::new();
            if let Some(p) = candidate(&roots, store.as_ref(), &name, Some(&mut hasher))? {
                plan.candidates_by_path.insert(
                    name,
                    ReviewedFile {
                        sha512: Some(hasher.finalize().into()),
                        digest: p.key,
                        sha1: p.sha1,
                        bytes: p.size,
                        ids: [p.inputs[0].1.id, p.inputs[1].1.id],
                    },
                );
            }
        }
    }
    Ok(plan)
}
fn claimed(roots: &PairRoots<'_>, claims: &BTreeSet<String>, name: &str) -> bool {
    roots.iter().any(|(_, _, rel)| {
        claims.contains(
            &rel.join(name)
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase(),
        )
    })
}
impl SharingPreview {
    pub fn in_place_files(&self) -> impl Iterator<Item = (&str, u64)> {
        self.candidates_by_path
            .iter()
            .filter(|_| self.recovery.is_some())
            .map(|(name, v)| (name.as_str(), v.bytes))
    }
}
impl AppService {
    /// Only called after the user chooses online source verification.
    pub async fn preview_in_place(&self, a: &str, b: &str) -> Result<SharingPreview> {
        self.preview_in_place_controlled(a, b, SharingControl::default())
            .await
    }
    pub async fn preview_in_place_controlled(
        &self,
        a: &str,
        b: &str,
        control: SharingControl,
    ) -> Result<SharingPreview> {
        let data = self.require_data_dir()?.to_owned();
        let (a, b) = (a.to_owned(), b.to_owned());
        let mut plan = tokio::task::spawn_blocking(move || scan(&data, [&a, &b], control))
            .await
            .map_err(failure)??;
        let items = plan
            .candidates_by_path
            .values()
            .map(|f| (f.sha1.clone(), f.bytes))
            .collect();
        plan.control.report(SharingProgress::Sources);
        let sources = tokio::select! {
            biased;
            _=plan.control.stopped()=>return Err(failure("已取消来源核验。")),
            result=lookup_sources(self,&items)=>result?,
        };
        plan.candidates_by_path
            .retain(|_, v| sources.contains_key(&v.sha1));
        plan.candidates = plan.candidates_by_path.len();
        plan.recovery = Some(sources);
        Ok(plan)
    }
    pub async fn confirm_in_place(
        &self,
        mut plan: SharingPreview,
        selected: BTreeSet<String>,
    ) -> Result<SharingReport> {
        let urls = plan.recovery.take().ok_or_else(stale_pair)?;
        if selected.is_empty()
            || selected.len() > BATCH
            || selected
                .iter()
                .any(|k| !plan.candidates_by_path.contains_key(k))
        {
            return Err(failure("请勾选 1 到 16 个已核验的文件"));
        }
        plan.candidates_by_path.retain(|k, _| selected.contains(k));
        let api = client()?;
        let total = plan.candidates_by_path.len();
        for (done, item) in plan.candidates_by_path.values().enumerate() {
            plan.control
                .report(SharingProgress::Verifying { done, total });
            let url = urls.get(&item.sha1).ok_or_else(stale_pair)?;
            if !cdn(source(self)?, &url.url) {
                return Err(stale_pair());
            }
            tokio::select! {
                biased;
                _=plan.control.stopped()=>return Err(failure("已取消，未建立新链接。")),
                result=check_source(&api,url,item.sha512.as_ref(),&item.digest,item.bytes)=>result?,
            }
        }
        let data = self.require_data_dir()?.to_owned();
        let coordination = self.coordination.clone();
        tokio::task::spawn_blocking(move || {
            plan.control.check()?;
            plan.control
                .report(SharingProgress::Checking { done: 0, total });
            let ids = [plan.games[0].id.as_str(), plan.games[1].id.as_str()];
            let ([a, _], _) = pair(&data, ids)?;
            // Both versions have the same root and therefore the same session lock.
            let _guard = GameWriteGuard::acquire(
                &coordination,
                SessionScope::for_instance(&a),
                BusyOwner::Install("原地去重".into()),
            )?;
            let ([left, right], pool) = pair(&data, ids)?;
            if left.game_dir() != a.game_dir() {
                return Err(stale_pair());
            }
            let (l, lr) = location(&data, &left)?;
            let (r, rr) = location(&data, &right)?;
            if [
                ReviewedGame::from_game(&left, &l),
                ReviewedGame::from_game(&right, &r),
            ] != plan.games
            {
                return Err(stale_pair());
            }
            let roots = [(left.id(), l, lr), (right.id(), r, rr)];
            let claims = crate::addons::claims(&pool)?.1;
            let mut scoped = Store::open_scoped(pool, true, false, true)?.ok_or_else(stale_pair)?;
            if scoped.ledger.enabled != plan.pool_enabled {
                return Err(stale_pair());
            }
            check_scope(&roots, Some(&scoped))?;
            let mut pending = Vec::new();
            for (name, f) in &plan.candidates_by_path {
                plan.control.check()?;
                if claimed(&roots, &claims, name) {
                    return Err(stale_pair());
                }
                let p = candidate(&roots, Some(&scoped), name, None)?.ok_or_else(stale_pair)?;
                if p.key != f.digest
                    || p.size != f.bytes
                    || p.sha1 != f.sha1
                    || [p.inputs[0].1.id, p.inputs[1].1.id] != f.ids
                {
                    return Err(stale_pair());
                }
                pending.push(p);
            }
            // All selected handles are pinned and checked before the first projection.
            plan.control.check()?;
            plan.control
                .report(SharingProgress::Linking { done: 0, total });
            start_pair(&mut scoped, &roots, None, false)?;
            let count = commit_batch(&mut scoped, &mut pending, &roots)?;
            scoped.ledger.enabled = true;
            scoped.save()?;
            if count != 2 * plan.candidates_by_path.len() {
                return Err(failure("部分文件状态发生变化，请核对当前共享记录"));
            }
            let mut report = scoped.report(true)?;
            report.projected = count;
            Ok(report)
        })
        .await
        .map_err(failure)?
    }
    pub async fn in_place_control(
        &self,
        id: String,
        action: SharingAction,
    ) -> Result<SharingReport> {
        let data = self.require_data_dir()?.to_owned();
        tokio::task::spawn_blocking(move || {
            let game = instances::load(&data, &id)?;
            if !game.is_local() {
                return Err(stale_pair());
            }
            let mut ledger = store(&data, &game, false)?.ok_or_else(stale_pair)?;
            match action {
                SharingAction::Status => ledger.report(true),
                SharingAction::Resume { instance } if instance == id => {
                    let (path, _) = location(&data, &game)?;
                    enrollment(Some(&ledger), &id, &path, sharing_marker(&path)?)?;
                    ledger
                        .ledger
                        .instances
                        .get_mut(&id)
                        .ok_or_else(stale_pair)?
                        .enabled = true;
                    ledger.save()?;
                    ledger.report(false)
                }
                SharingAction::Collect => collect(&mut ledger),
                _ => Err(stale_pair()),
            }
        })
        .await
        .map_err(failure)?
    }
}
