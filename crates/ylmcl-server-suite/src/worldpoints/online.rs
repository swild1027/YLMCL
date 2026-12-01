//! Managed, opt-in capture. The game still owns the save boundary; the suite owns the mailbox.
use super::*;
use crate::{
    modpacks,
    service::{read_optional, store},
};
use std::time::{Duration, Instant};

struct Adapter {
    filename: &'static str,
    bytes: &'static [u8],
    label: &'static str,
}

const FORGE: Adapter = Adapter {
    filename: "YLMCL-Forge-1.20.1.jar",
    bytes: include_bytes!("../../../../server-adapters/forge-1.20.1/YLMCL-Forge-1.20.1.jar"),
    label: "Forge 1.20.1 · 47.4.0",
};
const FABRIC: Adapter = Adapter {
    filename: "YLMCL-Fabric-26.3.jar",
    bytes: include_bytes!("../../../../server-adapters/fabric-26.3/YLMCL-Fabric-26.3.jar"),
    label: "Fabric 26.3 · Loader 0.20.1",
};

impl modpacks::CapturePlatform {
    fn adapter(self) -> &'static Adapter {
        match self {
            Self::Forge1201 => &FORGE,
            Self::Fabric263 => &FABRIC,
        }
    }
}
fn setting(dir: &Path) -> PathBuf {
    dir.join("online-point-mode.json")
}
fn pending(dir: &Path) -> PathBuf {
    dir.join("online-point-pending.json")
}

fn matches_adapter(path: &Path, bytes: &[u8]) -> Result<bool> {
    let m = inspect::plain(path)?;
    Ok(m.is_file() && m.len() == bytes.len() as u64 && fs::read(path).map_err(err)? == bytes)
}

pub fn configure(dir: &Path, root: &Path, enabled: bool) -> Result<Value> {
    if !enabled {
        store(&setting(dir), &Value::Null)?;
        return Ok(Value::Null);
    }
    let (_, platform) =
        modpacks::capture_target(root)?.ok_or("当前服务端启动入口不在已验证的在线取点范围内")?;
    let adapter = platform.adapter();
    let mods = root.join("mods");
    fs::create_dir_all(&mods).map_err(err)?;
    inspect::plain(&mods)?;
    let mut installed = None;
    for entry in fs::read_dir(&mods).map_err(err)? {
        let entry = entry.map_err(err)?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !file.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        if matches_adapter(&entry.path(), adapter.bytes)? {
            if !inspect::filename(&file) || installed.replace(file).is_some() {
                return Err("发现多个取点组件或文件名无效，请先核对 mods".into());
            }
        } else if file.eq_ignore_ascii_case(adapter.filename)
            || file.eq_ignore_ascii_case("ylmcl-capture.jar")
        {
            return Err(format!("mods/{file} 与内置组件不同，未覆盖。"));
        }
    }
    let name = match installed {
        Some(name) => name,
        None => {
            let mut tmp = tempfile::NamedTempFile::new_in(&mods).map_err(err)?;
            tmp.write_all(adapter.bytes)
                .and_then(|_| tmp.as_file().sync_all())
                .map_err(err)?;
            tmp.persist_noclobber(mods.join(adapter.filename))
                .map_err(err)?;
            adapter.filename.into()
        }
    };
    store(&setting(dir), &json!({"jar":name}))?;
    Ok(Value::Null)
}

fn session_path(dir: &Path, generation: &str) -> Result<PathBuf> {
    generation.parse::<u128>().map_err(err)?;
    let parent = dir.join("online-point-sessions");
    fs::create_dir_all(&parent).map_err(err)?;
    inspect::plain(&parent)?;
    Ok(parent.join(generation))
}

fn installed(root: &Path, config: &Value, platform: modpacks::CapturePlatform) -> bool {
    let mods = root.join("mods");
    config["jar"].as_str().is_some_and(|name| {
        inspect::filename(name)
            && inspect::plain(&mods).is_ok()
            && matches_adapter(&mods.join(name), platform.adapter().bytes).unwrap_or(false)
    })
}

pub fn for_launch(
    dir: &Path,
    root: &Path,
    target: &str,
    generation: u128,
) -> Result<Option<PathBuf>> {
    let config = read_optional(&setting(dir))?;
    if config.is_null() {
        return Ok(None);
    }
    let Some((expected, platform)) = modpacks::capture_target(root)? else {
        return Ok(None);
    };
    if target != expected || !installed(root, &config, platform) {
        return Ok(None);
    }
    let path = session_path(dir, &generation.to_string())?;
    fs::create_dir(&path).map_err(err)?;
    Ok(Some(path))
}

pub fn mode(dir: &Path, root: &Path, active: Option<u128>, state: &Value) -> Result<Value> {
    let config = read_optional(&setting(dir))?;
    let platform = modpacks::capture_target(root)?.map(|(_, p)| p);
    Ok(
        json!({"supported":platform.is_some(),"platform":platform.map(|p|p.adapter().label),
        "enabled":!config.is_null(),"installed":platform.is_some_and(|p|installed(root,&config,p)),"active":active.is_some() && state=="running","state":state,
        "pending":read_optional(&pending(dir))?}),
    )
}

pub fn take(
    dir: &Path,
    root: &Path,
    req: &Value,
    active: Option<u128>,
    running: bool,
) -> Result<Value> {
    let id = field(req, "requestId")?;
    if !valid_id(id, 32) || id.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err("回退点编号无效".into());
    }
    let name = req["name"].as_str().unwrap_or("").trim();
    if name.chars().count() > 80 {
        return Err("回退点名称最多 80 个字符".into());
    }
    let _op = FileLease::try_acquire(&dir.join("online-point.lease"), false)
        .map_err(err)?
        .ok_or("这台服正在保存回退点")?;
    let note = pending(dir);
    let saved = read_optional(&note)?;
    let active = active.map(|g| g.to_string());
    let generation = if saved.is_null() {
        if point_file(&vault(dir), id)?.try_exists().map_err(err)? {
            let row = read_point(&vault(dir), id)?;
            if row.name != name {
                return Err("编号已用于另一个回退点".into());
            }
            return serde_json::to_value(row).map_err(err);
        }
        let run = active
            .as_deref()
            .filter(|_| running)
            .ok_or("当前运行没有加载在线回退点组件")?;
        let facts = inspect::inspect(root)?;
        if facts["worlds"] != json!([facts["levelName"]]) {
            return Err(
                "检测到多个独立世界或无法确认活动世界，请停服后使用完整世界回退点。".into(),
            );
        }
        run
    } else {
        if saved["requestId"] != id || saved["name"] != name {
            return Err("还有一个取点任务未完成，请先继续保存".into());
        }
        field(&saved, "generation")?
    };
    let session = session_path(dir, generation)?;
    inspect::plain(&session)?;
    let job = session.join(id);
    if saved.is_null() {
        let mut tmp = tempfile::NamedTempFile::new_in(&session).map_err(err)?;
        tmp.write_all(id.as_bytes())
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(err)?;
        store(
            &note,
            &json!({"requestId":id,"name":name,"generation":generation}),
        )?;
        if let Err(e) = tmp.persist_noclobber(session.join("request")) {
            store(&note, &Value::Null)?;
            return Err(format!("游戏侧请求未提交：{e}"));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if job.join("failed").try_exists().map_err(err)? {
            let reason = super::forge_preview::marker(&job, "failed")?;
            store(&note, &Value::Null)?;
            return Err(format!("游戏未能固定世界，没有发布回退点：{reason}"));
        }
        if job.join("ready").try_exists().map_err(err)?
            || point_file(&vault(dir), id)?.try_exists().map_err(err)?
        {
            let row = super::forge_preview::ingest_from(dir, root, req, &session)?;
            if row["stagingRetained"] != true {
                store(&note, &Value::Null)?;
            }
            return Ok(row);
        }
        if active.as_deref() != Some(generation) {
            return Err("上次运行已结束，没有收到固定快照；请在停服状态放弃本次任务。".into());
        }
        if Instant::now() >= deadline {
            return Err("还没有收到游戏回执。可继续查看同一次取点，不会重复备份。".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// Called under the stopped-server and world leases. Delete only this known run's
// private staging tree; never touch a published point or a live world.
pub fn discard(dir: &Path, expected: &str) -> Result<Value> {
    let _op = FileLease::try_acquire(&dir.join("online-point.lease"), false)
        .map_err(err)?
        .ok_or("正在保存，请稍后重试")?;
    let file = pending(dir);
    let task = read_optional(&file)?;
    if !valid_id(expected, 32) || task["requestId"] != expected {
        return Err("待处理任务已变化，请刷新".into());
    }
    let session = session_path(dir, field(&task, "generation")?)?;
    if !session.try_exists().map_err(err)? {
        store(&file, &Value::Null)?;
        return Ok(Value::Null);
    }
    inspect::plain(&session)?;
    let job = session.join(expected);
    if job.try_exists().map_err(err)? {
        validate_source(&job)?;
        fs::remove_dir_all(job).map_err(err)?;
    }
    let mailbox = session.join("request");
    if mailbox.try_exists().map_err(err)?
        && super::forge_preview::marker(&session, "request")? == expected
    {
        fs::remove_file(mailbox).map_err(err)?;
    }
    store(&file, &Value::Null)?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard(root: &Path) {
        let args = "libraries/net/minecraftforge/forge/1.20.1-47.4.0/win_args.txt";
        fs::create_dir_all(root.join(args).parent().unwrap()).unwrap();
        fs::write(root.join(args), "fixture").unwrap();
        fs::write(
            root.join("run.bat"),
            format!("@echo off\nrem standard\njava @user_jvm_args.txt @{args} %*\npause\n"),
        )
        .unwrap();
        fs::write(root.join("user_jvm_args.txt"), "# stock\n-Xmx2G\n").unwrap();
    }

    #[test]
    fn enrollment_preserves_existing_mods_and_requires_the_actual_launch_target() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("server");
        let dir = tmp.path().join("registry");
        fs::create_dir(&dir).unwrap();
        standard(&root);
        let mods = root.join("mods");
        fs::create_dir(&mods).unwrap();
        fs::write(mods.join(FORGE.filename), b"not our component").unwrap();
        assert!(configure(&dir, &root, true).is_err());
        assert_eq!(
            fs::read(mods.join(FORGE.filename)).unwrap(),
            b"not our component"
        );
        fs::remove_file(mods.join(FORGE.filename)).unwrap();
        fs::write(mods.join("existing.jar"), FORGE.bytes).unwrap();
        configure(&dir, &root, true).unwrap();
        assert!(!mods.join(FORGE.filename).exists());
        assert!(for_launch(&dir, &root, "other.jar", 1).unwrap().is_none());
        assert!(for_launch(&dir, &root, modpacks::STOCK_FORGE, 1)
            .unwrap()
            .unwrap()
            .is_dir());
        configure(&dir, &root, false).unwrap();
        assert!(for_launch(&dir, &root, modpacks::STOCK_FORGE, 2)
            .unwrap()
            .is_none());
        assert_eq!(fs::read(mods.join("existing.jar")).unwrap(), FORGE.bytes);
        fs::write(root.join("run.bat"), "java -jar other.jar").unwrap();
        assert!(configure(&dir, &root, true).is_err());
    }

    #[test]
    fn stopped_restart_can_finish_a_sealed_view_and_discard_only_the_selected_job() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("registry");
        let root = tmp.path().join("server");
        let world = root.join("world");
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), b"live").unwrap();
        let id = "abcde000000000000000000000000000";
        let task = json!({"generation":"17","name":"first","requestId":id});
        let session = session_path(&dir, "17").unwrap();
        let job = session.join(id);
        fs::create_dir_all(job.join("ready/world")).unwrap();
        fs::write(job.join("claimed"), id).unwrap();
        fs::write(job.join("captured-ms"), "1000").unwrap();
        fs::write(job.join("origin"), world.to_str().unwrap()).unwrap();
        fs::write(job.join("ready/world/level.dat"), b"frozen").unwrap();
        store(&pending(&dir), &task).unwrap();
        let row = take(&dir, &root, &task, None, false).unwrap();
        assert_eq!(row["name"], "first");
        assert!(read_optional(&pending(&dir)).unwrap().is_null());
        assert_eq!(take(&dir, &root, &task, None, false).unwrap()["id"], id);
        let next = "abcde000000000000000000000000001";
        let unfinished = session.join(next);
        fs::create_dir_all(unfinished.join("building")).unwrap();
        store(
            &pending(&dir),
            &json!({"generation":"17","requestId":next,"name":""}),
        )
        .unwrap();
        assert!(discard(&dir, id).is_err());
        assert!(unfinished.exists());
        discard(&dir, next).unwrap();
        assert!(!unfinished.exists());
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"live");
        assert_eq!(list(&dir).unwrap()["points"].as_array().unwrap().len(), 1);
    }
}
