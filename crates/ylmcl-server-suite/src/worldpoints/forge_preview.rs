use super::*;

#[cfg(any(test, feature = "forge-capture-preview"))]
pub fn session(dir: &Path) -> Result<PathBuf> {
    let session = dir.join("forge-capture-v1");
    fs::create_dir_all(&session).map_err(err)?;
    inspect::plain(&session)?;
    Ok(session)
}

pub(super) fn marker(job: &Path, name: &str) -> Result<String> {
    let path = job.join(name);
    let meta = inspect::plain(&path)?;
    if !meta.is_file() || meta.len() > 32768 {
        return Err("游戏侧回执无效".into());
    }
    fs::read_to_string(path).map_err(err)
}

pub(super) fn verified_worlds(root: &Path, reported: &str) -> Result<BTreeSet<String>> {
    let worlds: BTreeSet<String> =
        serde_json::from_value(inspect::inspect(root)?["worlds"].clone()).map_err(err)?;
    let mut found = BTreeSet::new();
    for origin in reported.lines() {
        let path = Path::new(origin);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| inspect::filename(s))
            .ok_or("世界名称无效")?;
        if !path.is_absolute()
            || !worlds.contains(name)
            || !found.insert(name.to_owned())
            || fs::canonicalize(path).map_err(err)?
                != fs::canonicalize(root.join(name)).map_err(err)?
        {
            return Err("固定视图不属于本次登记世界".into());
        }
    }
    if worlds.is_empty() || worlds != found {
        return Err("活动世界与登记范围不同，请核对目录或停服取点。".into());
    }
    Ok(worlds)
}
/// Only the per-registration, matching, atomically published view is consumable.
/// Never fall back to the running server's files.
#[cfg(any(test, feature = "forge-capture-preview"))]
pub fn ingest(dir: &Path, root: &Path, req: &Value) -> Result<Value> {
    ingest_from(dir, root, req, &session(dir)?)
}

pub(super) fn ingest_from(dir: &Path, root: &Path, req: &Value, session: &Path) -> Result<Value> {
    let id = field(req, "requestId")?;
    if !valid_id(id, 32) {
        return Err("回退点编号无效".into());
    }
    let _lock = lock(dir, false)?;
    inspect::plain(session)?;
    let job = session.join(id);
    inspect::plain(&job)?;
    if marker(&job, "claimed")? != id || job.join("failed").try_exists().map_err(err)? {
        return Err("游戏侧取点未成功".into());
    }
    let source = if job.join("origins").try_exists().map_err(err)? {
        "origins"
    } else {
        "origin"
    };
    let worlds = verified_worlds(root, &marker(&job, source)?)?;
    let scope: Option<assets::Scope> = if job.join("asset-scope").try_exists().map_err(err)? {
        Some(serde_json::from_str(&marker(&job, "asset-scope")?).map_err(err)?)
    } else {
        None
    }; // Previously sealed views did not record asset coverage.
    let at: u64 = marker(&job, "captured-ms")?.parse().map_err(err)?;
    let ready = job.join("ready");
    let record = point_file(&vault(dir), id)?;
    let mut point = if record.try_exists().map_err(err)? {
        let point = read_point(&vault(dir), id)?;
        if point.created_at_ms != at
            || point.name != req["name"].as_str().unwrap_or("").trim()
            || !point.worlds.keys().eq(worlds.iter())
        {
            return Err("回退点编号冲突".into());
        }
        serde_json::to_value(point).map_err(err)?
    } else {
        inspect::plain(&ready)?;
        let ledger = scope
            .as_ref()
            .is_some_and(|s| s.beconomy == assets::Economy::LocalJson);
        if fs::read_dir(&ready).map_err(err)?.count() != worlds.len() + usize::from(ledger) {
            return Err("固定视图世界数不一致".into());
        }
        for world in &worlds {
            let dir = ready.join(world);
            if !inspect::plain(&dir)?.is_dir()
                || !inspect::plain(&dir.join("level.dat"))?.is_file()
                || dir.join("session.lock").try_exists().map_err(err)?
            {
                return Err("固定视图缺少完整世界".into());
            }
        }
        let origins = marker(&job, source)?;
        let primary = origins
            .lines()
            .next()
            .and_then(|p| Path::new(p).file_name())
            .and_then(|n| n.to_str());
        capture_scoped(dir, &ready, req, Some(at), scope, primary)?
    };
    // Only remove the adapter-owned finished view, after the point was published.
    // Interrupted cleanup is retryable without taking another point.
    point["stagingRetained"] = json!(match ready.try_exists() {
        Ok(false) => false,
        Ok(true) => validate_source(&ready)
            .and_then(|_| fs::remove_dir_all(&ready).map_err(err))
            .is_err(),
        Err(_) => true,
    });
    Ok(point)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_worlds_must_match_exactly_before_any_point_is_published() {
        let temp = tempfile::tempdir().unwrap();
        let mut roots = Vec::new();
        for name in ["world", "world_nether", "world_the_end"] {
            let dir = temp.path().join(name);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("level.dat"), b"test").unwrap();
            roots.push(dir.to_str().unwrap().to_owned());
        }
        assert_eq!(
            verified_worlds(temp.path(), &roots.join("\n"))
                .unwrap()
                .len(),
            3
        );
        assert!(verified_worlds(temp.path(), &roots[..2].join("\n")).is_err());
        roots.push(roots[0].clone());
        assert!(verified_worlds(temp.path(), &roots.join("\n")).is_err());
    }

    #[test]
    fn never_falls_back_to_live_or_partially_captured_worlds() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("manager");
        let root = temp.path().join("server");
        let live = root.join("world");
        fs::create_dir_all(&live).unwrap();
        fs::write(live.join("level.dat"), b"current").unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        let req = json!({"requestId":id});
        let job = session(&dir).unwrap().join(id);
        fs::create_dir_all(job.join("building/world")).unwrap();
        fs::write(job.join("claimed"), id).unwrap();
        fs::write(job.join("captured-ms"), "1700000000123").unwrap();
        fs::write(job.join("origin"), live.to_str().unwrap()).unwrap();
        fs::write(job.join("building/world/level.dat"), b"frozen").unwrap();
        assert!(ingest(&dir, &root, &req).is_err());
        fs::rename(job.join("building"), job.join("ready")).unwrap();
        fs::write(job.join("origin"), temp.path().to_str().unwrap()).unwrap();
        assert!(ingest(&dir, &root, &req).is_err());
        fs::write(job.join("origin"), live.to_str().unwrap()).unwrap();
        fs::write(job.join("failed"), "declined").unwrap();
        assert!(ingest(&dir, &root, &req).is_err());
        assert!(list(&dir).unwrap()["points"].as_array().unwrap().is_empty());
        assert_eq!(fs::read(live.join("level.dat")).unwrap(), b"current");
    }
}
