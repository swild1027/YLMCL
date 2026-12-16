//! Managed, opt-in capture. The game still owns the save boundary; the suite owns the mailbox.
use super::*;
use crate::{
    modpacks,
    service::{read_optional, store},
};
use std::time::{Duration, Instant};

const AGENT: &[u8] = include_bytes!("../../../../server-adapters/jvm/YLMCL-Capture.jar");
fn setting(dir: &Path) -> PathBuf {
    dir.join("online-point-mode.json")
}
fn pending(dir: &Path) -> PathBuf {
    dir.join("online-point-pending.json")
}

fn admission(dir: &Path) -> Result<FileLease> {
    FileLease::try_acquire(&dir.join("online-point-admission.lease"), false)
        .map_err(err)?
        .ok_or_else(|| "在线取点的设置或请求正在更新，请稍后重试。".into())
}

pub(super) fn pending_info(dir: &Path) -> Result<Value> {
    let mut task = read_optional(&pending(dir))?;
    if !task.is_null() {
        let session = session_path(dir, field(&task, "generation")?)?;
        let id = field(&task, "requestId")?;
        if !valid_id(id, 32) {
            return Err("待处理任务编号无效".into());
        }
        let job = session.join(id);
        task["sealed"] = json!(
            job.join("ready").try_exists().map_err(err)?
                && !job.join("failed").try_exists().map_err(err)?
                && seal::Cut::load(&job, id).is_ok()
        );
    }
    Ok(task)
}

fn agent_path(dir: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    use std::sync::LazyLock;
    static NAME: LazyLock<String> =
        LazyLock::new(|| format!("capture-{:x}.jar", Sha256::digest(AGENT)));
    dir.join(&*NAME)
}
fn installed(dir: &Path) -> bool {
    let path = agent_path(dir);
    inspect::plain(&path).is_ok_and(|m| m.is_file() && m.len() == AGENT.len() as u64)
        && fs::read(path).is_ok_and(|bytes| bytes == AGENT)
}
fn candidate(root: &Path, dir: &Path) -> Result<Option<(String, String)>> {
    if modpacks::launch(root)?.is_some() {
        return modpacks::capture_target(root, Some(modpacks::MANAGED_TARGET));
    }
    let prefs = crate::preferences::Preferences::load(dir)?;
    modpacks::capture_target(root, Some(&prefs.jar))
}
fn ensure_agent(dir: &Path) -> Result<()> {
    let path = agent_path(dir);
    if path.to_string_lossy().contains('=') {
        return Err("Java 的组件路径不能含等号，请使用其他管理目录".into());
    }
    if !path.try_exists().map_err(err)? {
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
        file.write_all(AGENT)
            .and_then(|_| file.as_file().sync_all())
            .map_err(err)?;
        ylmcl_storage::atomic::publish_new_file(file, path).map_err(err)?;
    }
    if !installed(dir) {
        return Err("管理目录中的组件与内置文件不同，未覆盖".into());
    }
    Ok(())
}
pub fn configure(dir: &Path, root: &Path, enabled: bool) -> Result<Value> {
    let _admission = admission(dir)?;
    if enabled {
        candidate(root, dir)?.ok_or("请选择可识别的本地模组服或插件服启动入口")?;
        ensure_agent(dir)?;
    }
    store(
        &setting(dir),
        &if enabled {
            json!({"enabled":true})
        } else {
            Value::Null
        },
    )?;
    Ok(Value::Null)
}
fn session_path(dir: &Path, generation: &str) -> Result<PathBuf> {
    generation.parse::<u128>().map_err(err)?;
    let parent = dir.join("online-point-sessions");
    fs::create_dir_all(&parent).map_err(err)?;
    inspect::plain(&parent)?;
    Ok(parent.join(generation))
}

pub fn for_launch(
    dir: &Path,
    root: &Path,
    target: &str,
    generation: u128,
) -> Result<Option<String>> {
    if read_optional(&setting(dir))?.is_null() {
        return Ok(None);
    }
    let Some((expected, _)) = modpacks::capture_target(root, Some(target))? else {
        return Ok(None);
    };
    if target != expected {
        return Ok(None);
    }
    // An upgrade changes the content-addressed filename. Reinstall only
    // the embedded binary for already opted-in servers; never load a
    // stale or modified copy, and don't stop a normal launch on failure.
    if let Err(e) = ensure_agent(dir) {
        ylmcl_storage::diagnostic!("在线取点组件未加载：{e}");
        return Ok(None);
    }
    let session = session_path(dir, &generation.to_string())?;
    fs::create_dir(&session).map_err(err)?;
    let agent = agent_path(dir);
    let display = agent.to_str().ok_or("Java 组件路径编码无效")?;
    let normal = if let Some(unc) = display.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        display.strip_prefix(r"\\?\").unwrap_or(display).to_owned()
    };
    Ok(Some(format!("-javaagent:{normal}={}", session.display())))
}
fn receipt(session: &Path, name: &str) -> Option<String> {
    super::forge_preview::marker(session, name)
        .ok()
        .filter(|s| !s.is_empty())
}
pub fn mode(dir: &Path, root: &Path, active: Option<u128>, state: &Value) -> Result<Value> {
    let candidate = candidate(root, dir)?.map(|(_, p)| p);
    let enabled = !read_optional(&setting(dir))?.is_null();
    let session = active
        .map(|g| session_path(dir, &g.to_string()))
        .transpose()?;
    let confirmed = session.as_ref().and_then(|p| receipt(p, "capable"));
    let unsupported = session.as_ref().and_then(|p| {
        receipt(p, "unavailable").or_else(|| {
            (confirmed.is_some() && receipt(p, "protocol").as_deref() != Some("save-v2"))
                .then(|| "当前取点组件不能核实游戏保存，请正常停服并重新启动。".to_owned())
        })
    });
    let ready_at = if let Some(g) = active {
        read_optional(&dir.join("output").join(format!("{g}-ready.json")))?.as_u64()
    } else {
        None
    };
    let slow = ready_at.is_some_and(|ts| crate::service::now().saturating_sub(ts) >= 30);
    Ok(
        json!({"supported":candidate.is_some(),"platform":confirmed.as_ref().or(candidate.as_ref()),
        "enabled":enabled,"installed":enabled && installed(dir),
        "active":enabled && state=="running" && confirmed.is_some() && unsupported.is_none(),
        "probing":enabled && session.is_some() && confirmed.is_none() && unsupported.is_none(),"slowProbe":enabled && slow && confirmed.is_none(),"problem":unsupported,
        "disableWithoutStopping":true,
        "state":state,"pending":pending_info(dir)?}),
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
    let mut admission_guard = None;
    let generation = if saved.is_null() {
        if point_file(&vault(dir), id)?.try_exists().map_err(err)? {
            let row = read_point(&vault(dir), id)?;
            if row.name != name || row.save_proof.is_none() {
                return Err("编号已用于另一个回退点".into());
            }
            return serde_json::to_value(row).map_err(err);
        }
        admission_guard = Some(admission(dir)?);
        if read_optional(&setting(dir))?.is_null() {
            return Err("在线取点已关闭，不再接收新的取点请求。".into());
        }
        let run = active
            .as_deref()
            .filter(|_| running)
            .ok_or("当前运行没有加载在线回退点组件")?;
        let session = session_path(dir, run)?;
        if receipt(&session, "capable").is_none()
            || receipt(&session, "protocol").as_deref() != Some("save-v2")
            || session.join("unavailable").try_exists().map_err(err)?
        {
            return Err("本次 JVM 尚未确认在线保存能力；未提交取点请求。".into());
        }
        if session.join(id).try_exists().map_err(err)? {
            return Err("本次运行已处理过这个取点编号，请使用新编号。".into());
        }
        // The component enumerates active worlds again at capture; the startup
        // diagnostic must not freeze a plugin-managed world's lifetime.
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
    // Both adapters create job/ before atomically moving request to
    // job/claimed. Observe the mailbox first, then the job, never the reverse.
    let undelivered = !saved.is_null()
        && active.as_deref() == Some(generation)
        && running
        && !session.join("request").try_exists().map_err(err)?
        && !job.try_exists().map_err(err)?
        && !point_file(&vault(dir), id)?.try_exists().map_err(err)?;
    if undelivered {
        admission_guard = Some(admission(dir)?);
        if read_optional(&setting(dir))?.is_null()
            || receipt(&session, "capable").is_none()
            || receipt(&session, "protocol").as_deref() != Some("save-v2")
            || session.join("unavailable").try_exists().map_err(err)?
        {
            return Err("上次请求未投递，当前不能重新提交。请停服后核对并放弃任务。".into());
        }
    }
    if saved.is_null() || undelivered {
        let mut tmp = tempfile::NamedTempFile::new_in(&session).map_err(err)?;
        tmp.write_all(id.as_bytes())
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(err)?;
        store(
            &note,
            &json!({"requestId":id,"name":name,"generation":generation}),
        )?;
        if let Err(e) = ylmcl_storage::atomic::publish_new_file(tmp, session.join("request")) {
            if !undelivered {
                store(&note, &Value::Null)?;
            }
            return Err(format!("游戏侧请求未提交：{e}"));
        }
    }
    // Disabling future work never aborts a published request, nor waits for
    // capture and ingest. The lease protects the admission boundary only.
    drop(admission_guard);
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        if job.try_exists().map_err(err)? {
            inspect::plain(&job)?;
        }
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
        if let Some(reason) = receipt(&session, "unavailable") {
            return Err(format!(
                "游戏端已停止在线取点，请停服核实未完成任务：{reason}"
            ));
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
        if job.join("claimed").try_exists().map_err(err)?
            && super::forge_preview::marker(&job, "claimed")? != expected
        {
            return Err("暂存回执与待处理任务不符，已保留现场。".into());
        }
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

    fn seal_fixture(job: &Path, id: &str, world: &Path) {
        use sha2::{Digest, Sha256};
        let origins = format!("{}\n", world.display());
        let scope = r#"{"cobblemon":"none","beconomy":"none"}"#;
        fs::write(job.join("origins"), &origins).unwrap();
        fs::write(job.join("asset-scope"), scope).unwrap();
        let header = format!("save-v2:{id}:1:3:1");
        let mut hash = Sha256::new();
        hash.update(format!("{header}\n1000\n{origins}{scope}\n"));
        let mut leaves = [
            Sha256::digest(b"world\0d"),
            Sha256::digest(b"world/level.dat\0ffrozen"),
        ];
        leaves.sort();
        for leaf in leaves {
            hash.update(leaf);
        }
        fs::write(
            job.join("save-proof"),
            format!("{header}:{}", hex::encode(hash.finalize())),
        )
        .unwrap();
    }

    #[test]
    fn disable_blocks_new_admission_without_discarding_an_admitted_capture() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("registry");
        let root = tmp.path().join("server");
        fs::create_dir(&dir).unwrap();
        standard(&root);
        fs::create_dir(root.join("world")).unwrap();
        fs::write(root.join("world/level.dat"), b"live").unwrap();
        configure(&dir, &root, true).unwrap();
        let session = session_path(&dir, "17").unwrap();
        fs::create_dir(&session).unwrap();
        fs::write(session.join("capable"), "Forge").unwrap();
        assert_eq!(
            mode(&dir, &root, Some(17), &json!("running")).unwrap()["active"],
            false
        );
        fs::write(session.join("protocol"), "save-v2").unwrap();
        assert_eq!(
            mode(&dir, &root, Some(17), &json!("running")).unwrap()["active"],
            true
        );
        let token = "abcdef00000000000000000000000000";
        let job = session.join(token);
        fs::create_dir_all(job.join("ready/world")).unwrap();
        fs::write(job.join("claimed"), token).unwrap();
        fs::write(job.join("captured-ms"), "1000").unwrap();
        fs::write(job.join("origin"), root.join("world").to_str().unwrap()).unwrap();
        fs::write(job.join("ready/world/level.dat"), b"frozen").unwrap();
        seal_fixture(&job, token, &root.join("world"));
        store(
            &pending(&dir),
            &json!({"requestId":token,"name":"before","generation":"17"}),
        )
        .unwrap();
        configure(&dir, &root, false).unwrap();
        assert_eq!(
            mode(&dir, &root, Some(17), &json!("running")).unwrap()["active"],
            false
        );
        assert_eq!(
            take(
                &dir,
                &root,
                &json!({"requestId":token,"name":"before"}),
                Some(17),
                true
            )
            .unwrap()["id"],
            token
        );
        let later = "fedcba00000000000000000000000000";
        assert!(take(
            &dir,
            &root,
            &json!({"requestId":later,"name":"after"}),
            Some(17),
            true
        )
        .unwrap_err()
        .contains("已关闭"));
    }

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
        fs::write(mods.join("existing.jar"), b"unchanged").unwrap();
        configure(&dir, &root, true).unwrap();
        assert!(for_launch(&dir, &root, "other.jar", 1).unwrap().is_none());
        let prior = dir.join("capture-previous.jar");
        fs::rename(agent_path(&dir), &prior).unwrap();
        assert!(for_launch(&dir, &root, "forge-1.20.1-47.4.0", 1)
            .unwrap()
            .unwrap()
            .starts_with("-javaagent:"));
        assert_eq!(
            mode(&dir, &root, Some(1), &json!("running")).unwrap()["active"],
            false
        );
        assert!(installed(&dir));
        assert!(prior.is_file());
        fs::write(agent_path(&dir), b"changed").unwrap();
        assert!(for_launch(&dir, &root, "forge-1.20.1-47.4.0", 3)
            .unwrap()
            .is_none());
        assert_eq!(fs::read(agent_path(&dir)).unwrap(), b"changed");
        configure(&dir, &root, false).unwrap();
        assert!(for_launch(&dir, &root, "forge-1.20.1-47.4.0", 2)
            .unwrap()
            .is_none());
        assert_eq!(fs::read(mods.join("existing.jar")).unwrap(), b"unchanged");
        fs::write(root.join("run.bat"), "java -jar other.jar").unwrap();
        assert!(configure(&dir, &root, true).is_err());
    }

    #[test]
    fn interrupted_delivery_resumes_only_the_same_running_generation() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("registry");
        fs::create_dir(&dir).unwrap();
        let root = tmp.path().join("server");
        standard(&root);
        configure(&dir, &root, true).unwrap();
        let session = session_path(&dir, "17").unwrap();
        fs::create_dir(&session).unwrap();
        fs::write(session.join("capable"), "Forge").unwrap();
        fs::write(session.join("protocol"), "save-v2").unwrap();
        let id = "abcde000000000000000000000000000";
        let task = json!({"generation":"17","name":"retry","requestId":id});
        store(&pending(&dir), &task).unwrap();
        assert!(take(&dir, &root, &task, Some(18), true).is_err());
        assert!(!session.join("request").exists());
        let mailbox = session.clone();
        let reader = std::thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(5);
            while !mailbox.join("request").exists() {
                assert!(Instant::now() < until);
                std::thread::sleep(Duration::from_millis(10));
            }
            let job = mailbox.join(id);
            fs::create_dir(&job).unwrap();
            fs::rename(mailbox.join("request"), job.join("claimed")).unwrap();
            assert_eq!(fs::read_to_string(job.join("claimed")).unwrap(), id);
            fs::write(job.join("failed"), "fixture").unwrap();
        });
        assert!(take(&dir, &root, &task, Some(17), true)
            .unwrap_err()
            .contains("fixture"));
        reader.join().unwrap();
        assert!(read_optional(&pending(&dir)).unwrap().is_null());
        assert!(!session.join("request").exists());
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
        // Old ready-only jobs and same-length tampering must never be published.
        assert!(take(&dir, &root, &task, None, false).is_err());
        seal_fixture(&job, id, &world);
        fs::write(job.join("ready/world/level.dat"), b"staler").unwrap();
        assert!(take(&dir, &root, &task, None, false).is_err());
        assert!(job.join("ready").exists());
        assert_eq!(list(&dir).unwrap()["points"].as_array().unwrap().len(), 0);
        fs::write(job.join("ready/world/level.dat"), b"frozen").unwrap();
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
