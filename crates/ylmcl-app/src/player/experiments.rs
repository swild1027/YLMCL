use super::*;
use crate::resource_install::{instance_receipts, resource_root};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};
use ylmcl_contract::{LaunchRequest, ListLocalModsRequest, SessionReport, SessionState};

fn play_dirs() -> impl Iterator<Item = &'static str> {
    super::world_management::CONTENT
        .iter()
        .copied()
        .chain(["options.txt", "optionsshaders.txt"])
}

// Bind only the non-Mod inputs for grouping. Runtime assets are not
// rehashed at planning time. Creation checks the copied bytes below.
pub(crate) fn group_inputs(service: &AppService, id: &str) -> Result<String> {
    let data = service.require_data_dir()?;
    let dirs = resource_root(data, id)?;
    let mut facts = BTreeMap::new();
    for name in play_dirs() {
        if name == "mods" {
            continue;
        }
        let rel = Path::new(name);
        let path = checked_under(&dirs.writable, rel)?;
        if path.try_exists().map_err(error)? {
            tree(&path, None, rel, &mut facts)?;
        }
    }
    let settings = instances::load(data, id)?.document.settings;
    facts.insert(
        "trial-runtime-settings".into(),
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&settings).map_err(error)?)
        ),
    );
    stamp(&facts)
}

fn observe_run(run: &mut TrialRun, session: &SessionReport) -> bool {
    run.exit_code = session.exit_code;
    run.pid = Some(session.pid);
    run.observation = match session.exit_code {
        Some(0) => "exited_zero",
        Some(_) => "exited_nonzero",
        None if run.observation == "ended_without_exit_code"
            || session.process_alive == Some(false)
            || matches!(
                session.state,
                SessionState::Exited | SessionState::Terminated
            ) =>
        {
            "ended_without_exit_code"
        }
        None => "process_started",
    }
    .into();
    // SessionReport may project Exited from a PID probe before the monitor
    // has committed its terminal receipt. Keep observing until that receipt
    // arrives or the caller's observation deadline expires.
    session.exit_code.is_some() || session.ended_unix_ms.is_some()
}

fn run_order(attempt: &str) -> Option<(u64, u64, u32)> {
    let mut parts = attempt.strip_prefix("trial-")?.split('-');
    // The identifier starts with the launcher PID, not the observation
    // timestamp. Lexical ordering returns the wrong latest run after restart.
    let pid = parts.next()?.parse().ok()?;
    let unix_ms = parts.next()?.parse().ok()?;
    let sequence = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((unix_ms, sequence, pid))
}

#[cfg(test)]
#[test]
fn trial_history_orders_by_time_across_launcher_restarts() {
    let mut ids = ["trial-100-901-3", "trial-900-900-5", "trial-100-901-10"];
    ids.sort_by_key(|id| run_order(id));
    assert_eq!(
        ids,
        ["trial-900-900-5", "trial-100-901-3", "trial-100-901-10"]
    );
}

pub(super) fn tree(
    src: &Path,
    dst: Option<&Path>,
    label: &Path,
    facts: &mut BTreeMap<PathBuf, String>,
) -> Result<()> {
    let meta = fs::symlink_metadata(src).map_err(error)?;
    if is_link(&meta) {
        return Err(invalid(format!("复制时不跟随链接：{}", src.display())));
    }
    if meta.is_dir() {
        if let Some(dst) = dst {
            fs::create_dir_all(dst).map_err(error)?;
        }
        for row in fs::read_dir(src).map_err(error)? {
            let row = row.map_err(error)?;
            let name = row.file_name();
            if name.eq_ignore_ascii_case("session.lock")
                && (label == Path::new("world")
                    || (label.starts_with("saves") && label.components().count() == 2))
            {
                continue;
            }
            tree(
                &row.path(),
                dst.map(|d| d.join(&name)).as_deref(),
                &label.join(name),
                facts,
            )?;
        }
    } else if meta.is_file() {
        let digest = if let Some(dst) = dst {
            if dst.try_exists().map_err(error)? {
                return Err(invalid("试验材料的目标路径冲突。"));
            }
            let (digest, _) =
                ylmcl_storage::copy_hash::copy_sha256(src, dst, true).map_err(error)?;
            let mut permissions = fs::metadata(dst).map_err(error)?.permissions();
            if permissions.readonly() {
                #[cfg(windows)]
                #[allow(
                    clippy::permissions_set_readonly_false,
                    reason = "Windows read-only attribute on a fresh independent trial copy; Unix sets owner-write only below"
                )]
                {
                    permissions.set_readonly(false);
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    permissions.set_mode(permissions.mode() | 0o200);
                }
                fs::set_permissions(dst, permissions).map_err(error)?;
            }
            digest
        } else {
            ylmcl_storage::copy_hash::sha256_file(src).map_err(error)?
        };
        facts.insert(label.into(), digest);
    } else {
        return Err(invalid("不能复制特殊文件。"));
    }
    Ok(())
}
pub(super) fn stamp(facts: &BTreeMap<PathBuf, String>) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(facts).map_err(error)?)
    ))
}
pub(super) fn copy_if(
    src: &Path,
    dst: &Path,
    rel: &Path,
    facts: &mut BTreeMap<PathBuf, String>,
) -> Result<()> {
    if facts.contains_key(rel) {
        return Ok(());
    }
    let from = checked_under(src, rel)?;
    if from.try_exists().map_err(error)? {
        let target = dst.join(rel);
        if target.starts_with(&from) {
            return Err(invalid("副本不能位于待复制的目录中。"));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(error)?;
        }
        tree(&from, Some(&target), rel, facts)?;
    }
    Ok(())
}
pub(crate) fn world_lock(dir: &Path) -> Result<Option<fs::File>> {
    let path = checked_under(dir, Path::new("session.lock"))?;
    if !path.try_exists().map_err(error)? {
        return Ok(None);
    }
    let file = fs::File::open(path).map_err(error)?;
    file.try_lock_shared()
        .map_err(|_| invalid("世界正在使用，不能从活动存档生成一致的副本或检查结果。"))?;
    Ok(Some(file))
}
pub(super) fn world_stamp(world: &Path) -> Result<String> {
    let mut facts = BTreeMap::new();
    tree(world, None, Path::new("world"), &mut facts)?;
    stamp(&facts)
}
fn profile_files(
    root: &Path,
    mut pending: Vec<String>,
    dst: &Path,
    facts: &mut BTreeMap<PathBuf, String>,
) -> Result<()> {
    let mut done = BTreeSet::new();
    while let Some(folder) = pending.pop() {
        segment(&folder)?;
        if !done.insert(folder.clone()) {
            continue;
        }
        if done.len() > 64 {
            return Err(invalid("版本继承链过长。"));
        }
        let dir = Path::new("versions").join(&folder);
        let doc = dir.join(format!("{folder}.json"));
        let json: serde_json::Value =
            serde_json::from_slice(&bounded(&checked_under(root, &doc)?, 16 << 20)?)
                .map_err(error)?;
        copy_if(root, dst, &doc, facts)?;
        copy_if(root, dst, &dir.join(format!("{folder}.jar")), facts)?;
        if let Some(parent) = json["inheritsFrom"].as_str() {
            pending.push(parent.to_owned());
        }
        if let Some(jar) = json["jar"].as_str() {
            segment(jar)?;
            let rel = Path::new("versions").join(jar).join(format!("{jar}.jar"));
            if !facts.contains_key(&rel) {
                copy_if(root, dst, &rel, facts)?;
            }
        }
    }
    Ok(())
}
pub(super) fn copy_runtime(
    environment: &instances::LoadedInstance,
    dst: &Path,
    facts: &mut BTreeMap<PathBuf, String>,
) -> Result<String> {
    let src = environment.game_dir();
    for name in ["assets", "libraries", "resources", "cache/log4j2.xml"] {
        copy_if(&src, dst, Path::new(name), facts)?;
    }
    let folder = environment
        .version_dir(&environment.runtime_version()?)
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| invalid("无有效版本目录。"))?
        .to_string();
    profile_files(&src, vec![folder.clone()], dst, facts)?;
    Ok(folder)
}

impl AppService {
    pub(super) fn trial(&self, id: &str) -> Result<TrialInfo> {
        let instance = instances::load(self.require_data_dir()?, id)?;
        let info: TrialInfo = read_json(&instance.dir.join("trial.json"))?;
        if info.id != id || instance.is_local() {
            return Err(invalid("不是由启动器创建的独立试验副本。"));
        }
        let actual = instance.game_dir();
        if actual != checked_under(&instance.dir, Path::new("game"))?
            || is_link(&fs::symlink_metadata(&instance.dir).map_err(error)?)
        {
            return Err(invalid("试验目录的实际布局已改变。"));
        }
        Ok(info)
    }
    pub(super) fn suggest_trials(&self, instance: &str, id: &str) -> Result<DiagnosticPlan> {
        let attempt = self
            .launch_attempts(instance)?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| invalid("指定的启动记录不属于这份实例。"))?;
        let mut plan = DiagnosticPlan {
            instance_id: instance.into(),
            attempt_id: id.into(),
            session_id: attempt.session_id.clone(),
            stage: "before_process".into(),
            candidates: vec![],
        };
        let Some(session) = attempt.session_id else {
            return Ok(plan);
        };
        let log = self.session_log_tail(instance, Some(&session))?;
        let mut hits: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (line_no, line) in log.lines().enumerate() {
            let lower = line.to_ascii_lowercase();
            if [
                "error",
                "caused by:",
                "incompatible",
                "requires",
                "exception",
                "suspected mod",
            ]
            .iter()
            .any(|s| lower.contains(s))
            {
                for token in lower
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                    .filter(|s| s.len() >= 2)
                {
                    let lines = hits.entry(token.into()).or_default();
                    if lines.len() < 8 && lines.last() != Some(&(line_no + 1)) {
                        lines.push(line_no + 1);
                    }
                }
            }
        }
        for row in self
            .list_local_mods(ListLocalModsRequest {
                instance_id: instance.into(),
            })?
            .rows
            .into_iter()
            .filter(|r| r.enabled)
        {
            for mod_id in row.metadata.mod_ids {
                if let Some(lines) = hits.get(&mod_id.to_ascii_lowercase()) {
                    plan.candidates.push(DiagnosticCandidate {
                        row_id: row.row_id.clone(),
                        mod_id,
                        version: row.metadata.version.clone(),
                        error_lines: lines.clone(),
                    });
                }
            }
        }
        plan.stage = if plan.candidates.is_empty() {
            "no_supported_mod_signal"
        } else {
            "log_mentions_not_causation"
        }
        .into();
        Ok(plan)
    }
    pub(super) fn list_trials(&self, instance: &str) -> Result<Vec<TrialInfo>> {
        let data = self.require_data_dir()?;
        let _ = instances::load(data, instance)?;
        let mut found = Vec::new();
        for root in crate::storage_center::roots(data, crate::storage_center::Area::Trials)? {
            if !root.try_exists().map_err(error)? {
                continue;
            }
            for row in fs::read_dir(root).map_err(error)? {
                let row = row.map_err(error)?;
                if !row.file_name().to_string_lossy().starts_with("trial-") {
                    continue;
                }
                let p = row.path().join("trial.json");
                if p.is_file() {
                    let info: TrialInfo = read_json(&p)?;
                    if info.spec.instance_id == instance {
                        found.push(info);
                    }
                }
            }
        }
        found.sort_by_key(|i| i.created_ms);
        Ok(found)
    }
    pub(super) fn create_trial(&self, spec: TrialSpec) -> Result<TrialInfo> {
        key(&spec.request_id)?;
        let data = self.require_data_dir()?;
        let source = instances::load(data, &spec.instance_id)?;
        let environment = instances::load(
            data,
            spec.environment_id.as_deref().unwrap_or(&spec.instance_id),
        )?;
        if !environment.is_installed() {
            return Err(invalid("试验需要已安装的候选环境。"));
        }
        let id = format!(
            "trial-{}",
            ylmcl_storage::sha1_hex(
                &serde_json::to_vec(&(&spec.instance_id, &spec.request_id)).map_err(error)?
            )
        );
        let parent = crate::storage_center::active(data, crate::storage_center::Area::Trials)?;
        let target = parent.join(&id);
        let _request =
            ylmcl_storage::FileLease::acquire_exclusive(&data.join("trial-locks").join(&id))
                .map_err(error)?;
        if crate::storage_center::instance_dir(data, &id)
            .try_exists()
            .map_err(error)?
        {
            let old = self.trial(&id)?;
            if old.spec != spec {
                return Err(invalid("试验编号已经用于不同的条件。"));
            }
            return Ok(old);
        }
        let origin_instance_id = if source.dir.join("trial.json").is_file() {
            self.trial(source.id())?.origin_instance_id
        } else {
            source.id().to_owned()
        };
        let _source_guard = self.stopped(&source)?;
        let same_root = fs::canonicalize(source.game_dir()).map_err(error)?
            == fs::canonicalize(environment.game_dir()).map_err(error)?;
        let _environment_guard = if same_root {
            None
        } else {
            Some(self.stopped(&environment)?)
        };
        let temp = tempfile::tempdir_in(parent.parent().unwrap_or(data)).map_err(error)?;
        let dst = temp.path().join("game");
        fs::create_dir(&dst).map_err(error)?;
        let src = environment.game_dir();
        let dirs = resource_root(data, environment.id())?;
        let mut facts = BTreeMap::new();
        let folder = copy_runtime(&environment, &dst, &mut facts)?;
        let java = match &spec.change {
            Some(TrialChange::Java { selection }) => selection,
            _ => &environment.document.settings.java,
        };
        if *java == ylmcl_contract::JavaSelection::Bundled {
            let rel = Path::new("versions").join(&folder).join("runtime");
            copy_if(&src, &dst, &rel, &mut facts)?;
            if !dst
                .join(&rel)
                .join("bin")
                .join(crate::java::exe())
                .is_file()
            {
                return Err(invalid(
                    "试跑需要随包 Java，未找到版本目录中的 runtime/bin，请先补全。",
                ));
            }
        }
        let mut inputs: BTreeSet<&str> = play_dirs().collect();
        if spec.extra_inputs.len() > 64 {
            return Err(invalid("额外的整合包输入目录过多。"));
        }
        for name in &spec.extra_inputs {
            segment(name)?;
            if name.starts_with('.')
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "saves"
                        | "versions"
                        | "assets"
                        | "libraries"
                        | "resources"
                        | "logs"
                        | "debug"
                        | "screenshots"
                        | "crash-reports"
                )
            {
                return Err(invalid(
                    "额外输入只能选择整合包自己的配置或内容，不能覆盖存档或启动器目录。",
                ));
            }
            if !checked_under(&dirs.writable, Path::new(name))?
                .try_exists()
                .map_err(error)?
            {
                return Err(invalid(format!("所选额外材料不存在：{name}")));
            }
            inputs.insert(name);
        }
        for name in inputs {
            copy_if(&dirs.writable, &dst, Path::new(name), &mut facts)?;
        }
        facts.insert(
            "trial-runtime-settings".into(),
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&environment.document.settings).map_err(error)?)
            ),
        );
        let environment_digest = stamp(&facts)?;
        let world_digest = if let Some(world) = &spec.world {
            segment(world)?;
            let rel = Path::new("saves").join(world);
            let original = checked_under(&resource_root(data, source.id())?.writable, &rel)?;
            if !original.is_dir() {
                return Err(invalid("选择的世界已不存在。"));
            }
            let _lock = world_lock(&original)?;
            let mut world_facts = BTreeMap::new();
            tree(
                &original,
                Some(&dst.join(&rel)),
                Path::new("world"),
                &mut world_facts,
            )?;
            let digest = stamp(&world_facts)?;
            if _lock.is_none() && world_stamp(&original)? != digest {
                return Err(invalid("复制期间世界发生变化，请关闭游戏后重试。"));
            }
            Some(digest)
        } else {
            None
        };
        if let Some(TrialChange::ModGroup {
            candidates,
            token,
            group,
        }) = &spec.change
        {
            let environment_view = crate::environment::ResolvedEnvironment::capture(
                self,
                environment.id(),
                crate::environment::Projection::Trials,
            )?;
            let group_facts = facts
                .iter()
                .filter(|(path, _)| {
                    path.as_path() == Path::new("trial-runtime-settings")
                        || play_dirs().any(|dir| dir != "mods" && path.starts_with(dir))
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let proposed = environment_view.trial_plan(candidates, &stamp(&group_facts)?)?;
            if &proposed.token != token || !proposed.plan.unresolved.is_empty() {
                return Err(invalid("候选环境或依赖已经改变，请重新准备分组。"));
            }
            let disabled = match group {
                Some(i) => proposed
                    .plan
                    .groups
                    .get(*i)
                    .ok_or_else(|| invalid("未知排查分组"))?
                    .disabled
                    .as_slice(),
                None => &[],
            };
            // Verify the actual private copies, not just a previously observed source.
            for (name, digest) in &environment_view.snapshot.files {
                let file = checked_under(&dst, &Path::new("mods").join(segment(name)?))?;
                if digest.as_ref()
                    != Some(&ylmcl_storage::sha1_file_blocking(&file).map_err(error)?)
                {
                    return Err(invalid("副本与分组预览的输入不一致"));
                }
            }
            for name in disabled {
                let rel = Path::new("mods").join(segment(name)?);
                let file = checked_under(&dst, &rel)?;
                let disabled = rel.with_extension("jar.disabled");
                let to = checked_under(&dst, &disabled)?;
                if to.try_exists().map_err(error)? {
                    return Err(invalid("副本中已有同名停用文件"));
                }
                fs::rename(file, to).map_err(error)?;
                let old = facts
                    .remove(&rel)
                    .ok_or_else(|| invalid("副本缺少已核验摘要"))?;
                facts.insert(disabled, old);
            }
        }
        if let Some(
            change @ (TrialChange::EnableMod { row_id }
            | TrialChange::DisableMod { row_id }
            | TrialChange::ReplaceMod { row_id, .. }),
        ) = &spec.change
        {
            let row = self
                .list_local_mods(ListLocalModsRequest {
                    instance_id: environment.id().into(),
                })?
                .rows
                .into_iter()
                .find(|r| {
                    r.enabled != matches!(change, TrialChange::EnableMod { .. })
                        && r.row_id == *row_id
                })
                .ok_or_else(|| invalid("待试验的 Mod 不在候选环境中。"))?;
            let file = checked_under(&dst, &Path::new("mods").join(segment(&row.file_name)?))?;
            match change {
                TrialChange::EnableMod { .. } => {
                    let disabled = file.with_extension("jar.disabled");
                    if file.try_exists().map_err(error)? {
                        return Err(invalid("启用位置已存在另一份文件。"));
                    }
                    fs::rename(&disabled, &file).map_err(error)?;
                    let prior = facts
                        .remove(disabled.strip_prefix(&dst).map_err(error)?)
                        .ok_or_else(|| invalid("试验材料摘要缺失。"))?;
                    facts.insert(file.strip_prefix(&dst).map_err(error)?.into(), prior);
                }
                TrialChange::DisableMod { .. } => {
                    let receipts = instance_receipts(data, environment.id(), &src);
                    if let Some(receipt) = receipts
                        .iter()
                        .find(|r| row.receipt_id.as_deref() == Some(r.receipt_id.as_str()))
                    {
                        let assessment = crate::resource_install::assess_dependency_transition(
                            &dst,
                            &receipts,
                            Some(receipt),
                            None,
                        );
                        if let Some(problem) = assessment.blocking {
                            return Err(problem);
                        }
                    }
                    let disabled = file.with_extension("jar.disabled");
                    if disabled.try_exists().map_err(error)? {
                        return Err(invalid("副本内已有同名停用文件。"));
                    }
                    fs::rename(&file, &disabled).map_err(error)?;
                    let prior = facts
                        .remove(file.strip_prefix(&dst).map_err(error)?)
                        .ok_or_else(|| invalid("试验材料摘要缺失。"))?;
                    facts.insert(disabled.strip_prefix(&dst).map_err(error)?.into(), prior);
                }
                TrialChange::ReplaceMod {
                    file: replacement,
                    sha1,
                    ..
                } => {
                    ylmcl_orchestrator::zip::PackArchive::open(replacement).map_err(invalid)?;
                    fs::copy(replacement, &file).map_err(error)?;
                    if !ylmcl_storage::sha1_file_blocking(&file)
                        .map_err(error)?
                        .eq_ignore_ascii_case(sha1)
                    {
                        return Err(invalid("替换 JAR 与所选摘要不符。"));
                    }
                    tree(
                        &file,
                        None,
                        file.strip_prefix(&dst).map_err(error)?,
                        &mut facts,
                    )?;
                }
                _ => unreachable!("file change selected above"),
            }
        }
        instances::trial_document(&environment, temp.path(), &id, &folder)?;
        let mut staged = instances::LoadedInstance {
            profile: data.into(),
            dir: temp.path().to_owned(),
            document: read_json(&temp.path().join("instance.json"))?,
        };
        match &spec.change {
            Some(TrialChange::Java { selection }) => {
                staged.document.settings.java = selection.clone()
            }
            Some(TrialChange::Memory { setting }) => {
                staged.document.settings.memory = Some(*setting)
            }
            Some(TrialChange::GarbageCollector { setting }) => {
                staged.document.settings.gc = Some(*setting)
            }
            _ => {}
        }
        // Base the automatic budget on the complete environment, never
        // the reduced set after disabling this group's JARs.
        if matches!(spec.change, Some(TrialChange::ModGroup { .. })) {
            let effective =
                instances::launch_defaults(data)?.effective(&environment.document.settings);
            if effective.memory == Some(ylmcl_contract::MemorySetting::Auto) {
                let megabytes = crate::launch_settings::memory_mb(
                    None,
                    effective.memory,
                    Some(&environment),
                    effective.smart_tuning == Some(true),
                )?;
                staged.document.settings.memory =
                    Some(ylmcl_contract::MemorySetting::Fixed { megabytes });
            }
        }
        staged.document.settings.validate()?;
        save(&temp.path().join("instance.json"), &staged.document)?;
        facts.insert(
            "trial-runtime-settings".into(),
            format!(
                "{:x}",
                Sha256::digest(serde_json::to_vec(&staged.document.settings).map_err(error)?)
            ),
        );
        if let Some(digest) = &world_digest {
            facts.insert("trial-world".into(), digest.clone());
        }
        let info = TrialInfo {
            id: id.clone(),
            origin_instance_id,
            spec,
            environment_digest,
            prepared_digest: stamp(&facts)?,
            world_digest,
            created_ms: now(),
        };
        save(&temp.path().join("trial.json"), &info)?;
        fs::create_dir_all(&parent).map_err(error)?;
        fs::rename(temp.path(), target).map_err(error)?;
        Ok(info)
    }
    pub(super) async fn run_trial(&self, id: &str, timeout_ms: u64) -> Result<TrialRun> {
        if !(100..=3_600_000).contains(&timeout_ms) {
            return Err(invalid("观察期限必须介于 100 毫秒和一小时之间。"));
        }
        let attempt = format!(
            "trial-{}-{}-{}",
            std::process::id(),
            now(),
            RUN_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let service = self.clone();
        let template = self.trial(id)?;
        let request_id = attempt.clone();
        // The template is never launched. Each sample gets its own writable
        // world and configuration, including first-run files created by mods.
        let replica = tokio::task::spawn_blocking(move || {
            service.create_trial(TrialSpec {
                request_id,
                instance_id: template.id,
                extra_inputs: template.spec.extra_inputs,
                environment_id: None,
                world: template.spec.world,
                change: None,
            })
        })
        .await
        .map_err(error)??;
        let dir = self.player_dir(id, "runs")?;
        let mut request = LaunchRequest::for_instance(&replica.id);
        request.attempt_id = Some(attempt.clone());
        let mut run = TrialRun {
            trial_id: id.into(),
            run_instance_id: replica.id.clone(),
            attempt_id: attempt.clone(),
            session_id: None,
            observation: "starting".into(),
            elapsed_ms: 0,
            exit_code: None,
            pid: None,
            inputs_digest: replica.prepared_digest,
            runtime_digest: None,
            error_code: None,
        };
        let path = item_path(&dir, &attempt)?;
        insert(&path, &run)?;
        let start = Instant::now();
        let result = self.launch(request).await;
        run.elapsed_ms = start.elapsed().as_millis() as u64;
        match result {
            Err(e) => {
                run.error_code = Some(e.code.as_str().to_owned());
                run.observation = "launch_failed".into();
            }
            Ok(report) => {
                run.runtime_digest = self.launch_attempts(&replica.id).ok().and_then(|records| {
                    records
                        .into_iter()
                        .find(|r| r.id == attempt)
                        .and_then(|r| r.environment.get("试跑启动条件").cloned())
                });
                run.pid = Some(report.pid);
                run.session_id = report.session_id;
                run.observation = "process_started".into();
                save(&path, &run)?;
                let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                while Instant::now() < deadline {
                    let sessions = self.list_instance_sessions(&replica.id)?;
                    if sessions
                        .sessions
                        .iter()
                        .find(|s| Some(&s.session_id) == run.session_id.as_ref())
                        .is_some_and(|s| observe_run(&mut run, s))
                    {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
        save(&path, &run)?;
        Ok(run)
    }
    pub(super) fn trial_pair(&self, a: &str, b: &str) -> Result<(TrialInfo, TrialInfo)> {
        let l = self.trial(a)?;
        let r = self.trial(b)?;
        if a == b
            || l.spec.instance_id != r.spec.instance_id
            || l.world_digest != r.world_digest
            || l.spec.change.is_some()
        {
            return Err(invalid(
                "比较需要同一来源与同一初始世界的独立基线、候选副本，基线不能含试验改动。",
            ));
        }
        Ok((l, r))
    }
    pub(super) fn trial_runs(&self, id: &str) -> Result<Vec<TrialRun>> {
        self.trial(id)?;
        let mut runs: Vec<TrialRun> = list(&self.player_dir(id, "runs")?)?;
        for run in &mut runs {
            if matches!(
                run.observation.as_str(),
                "starting" | "process_started" | "ended_without_exit_code"
            ) {
                if run.session_id.is_none() {
                    if let Some(attempt) = self
                        .launch_attempts(&run.run_instance_id)?
                        .into_iter()
                        .find(|a| a.id == run.attempt_id)
                    {
                        run.session_id = attempt.session_id;
                        if let Some(e) = attempt.error {
                            run.error_code = Some(e.code.as_str().into());
                            run.observation = "launch_failed".into();
                        }
                    }
                }
                if let Some(session) = &run.session_id {
                    if let Some(s) = self
                        .list_instance_sessions(&run.run_instance_id)?
                        .sessions
                        .into_iter()
                        .find(|s| s.session_id == *session)
                    {
                        observe_run(run, &s);
                    }
                }
            }
        }
        runs.sort_by(|a, b| {
            run_order(&a.attempt_id)
                .cmp(&run_order(&b.attempt_id))
                .then_with(|| a.attempt_id.cmp(&b.attempt_id))
        });
        Ok(runs)
    }
    pub(super) fn trial_report(&self, a: &str, b: &str) -> Result<ExperimentReport> {
        let (l, r) = self.trial_pair(a, b)?;
        let baseline = self.trial_runs(a)?;
        let variant = self.trial_runs(b)?;
        let changed_condition = if l.environment_digest != r.environment_digest {
            Some("整套环境不同，不能归因于某个 Mod".into())
        } else {
            r.spec.change.as_ref().map(|c| match c {
                TrialChange::EnableMod { row_id } => format!("启用 {row_id}"),
                TrialChange::DisableMod { row_id } => format!("停用 {row_id}"),
                TrialChange::ReplaceMod { row_id, .. } => format!("更换 {row_id}"),
                TrialChange::ModGroup { group, .. } => {
                    group.map_or_else(|| "全部 Mod 基线".into(), |i| format!("依赖分组 {}", i + 1))
                }
                TrialChange::Java { .. } => "切换 Java".into(),
                TrialChange::Memory { .. } => "调整内存".into(),
                TrialChange::GarbageCollector { .. } => "切换垃圾回收器".into(),
            })
        };
        let comparable = |runs: &[TrialRun]| {
            runs.first().is_none_or(|first| {
                first.runtime_digest.is_some()
                    && runs
                        .iter()
                        .all(|run| run.runtime_digest == first.runtime_digest)
            })
        };
        let same_runtime = !matches!(
            r.spec.change,
            Some(
                TrialChange::ModGroup { .. }
                    | TrialChange::EnableMod { .. }
                    | TrialChange::DisableMod { .. }
                    | TrialChange::ReplaceMod { .. }
            )
        ) || baseline.first().and_then(|v| v.runtime_digest.as_ref())
            == variant.first().and_then(|v| v.runtime_digest.as_ref());
        let valid = l.environment_digest == r.environment_digest
            && comparable(&baseline)
            && comparable(&variant)
            && same_runtime
            && baseline
                .iter()
                .all(|s| s.inputs_digest == l.prepared_digest)
            && variant.iter().all(|s| s.inputs_digest == r.prepared_digest);
        let conclusion = if !valid {
            "运行时配置发生漂移，仅列原始观察"
        } else if baseline.len() < 2 || variant.len() < 2 {
            "样本不足，不能确认故障是否可复现"
        } else if changed_condition.is_some()
            && baseline.iter().all(|s| {
                s.observation == "exited_nonzero"
                    && s.session_id.is_some()
                    && s.exit_code == baseline[0].exit_code
            })
            && variant
                .iter()
                .all(|s| s.observation == "exited_zero" && s.session_id.is_some())
        {
            "基线重复失败，候选重复正常退出；不代表已进入世界，也不证明唯一原因"
        } else {
            "没有观察到一致的基线失败与候选正常退出"
        };
        let src = self.instance(a)?;
        Ok(ExperimentReport {
            baseline,
            variant,
            game: src.game_version().unwrap_or("unknown").to_string(),
            components: src
                .components
                .into_iter()
                .map(|c| (c.id, c.version))
                .collect(),
            baseline_digest: l.prepared_digest,
            variant_digest: r.prepared_digest,
            changed_condition,
            conclusion: conclusion.into(),
        })
    }
}
static RUN_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
