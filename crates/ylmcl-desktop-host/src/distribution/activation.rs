//! Confirmed updates switch at a clean interactive start. The old entry remains usable.
use super::*;
use std::{ffi::OsString, process::Command, time::Duration};

#[derive(Serialize, Deserialize)]
pub(super) struct Pending {
    pub signed: Envelope,
    pub plan: Plan,
}
// A crash between the two independent atomic publications leaves this
// receipt. The signed suite identity tells us which generation won.
#[derive(Serialize, Deserialize)]
struct Transition {
    prior: Option<Envelope>,
    next: Envelope,
    previous_suite: Option<String>,
}
fn recover(data: &Path) -> Result<()> {
    let journal = receipt(data, "transition.json");
    if !journal.try_exists().map_err(err)? {
        return Ok(());
    }
    let tx: Transition = read(&journal)?;
    let key = public_key()?;
    let target = tx.next.verify(&key, false)?;
    let current = installed(data)?;
    let active = receipt(data, "active.json");
    if current.as_ref().map(|s| &s.0) == tx.previous_suite.as_ref() {
        if let Some(old) = tx.prior {
            old.verify(&key, false)?;
            write_json_atomic_blocking(active, &old).map_err(err)?;
        } else if active.try_exists().map_err(err)? {
            fs::remove_file(active).map_err(err)?
        }
    } else if current.is_some_and(|(id, v)| {
        v == target.suite.version
            && SuiteProof::from_package(data, &target, &tx.next).is_ok_and(|proof| proof.id == id)
    }) {
        // The suite was published. Preserve that fact even when the launcher
        // subsequently needs to fall back to the original entry.
        write_json_atomic_blocking(active, &tx.next).map_err(err)?;
    } else {
        return Err("套件在恢复期间已变化，已保留原文件。".into());
    }
    fs::remove_file(journal).map_err(err)
}
pub enum Startup {
    Forwarded(i32),
    Local(Session),
}
pub struct Session {
    data: PathBuf,
    activity: FileLease,
    trial: Option<Pending>,
}
fn activity(data: &Path, shared: bool) -> Result<FileLease> {
    FileLease::try_acquire(&data.join("native-desktop/activity.lease"), shared)
        .map_err(err)?
        .ok_or(BUSY.into())
}
fn receipt(data: &Path, name: &str) -> PathBuf {
    directory(data).join(name)
}
fn same_file(a: &Path, b: &Path) -> bool {
    a.canonicalize()
        .is_ok_and(|p| b.canonicalize().is_ok_and(|q| p == q))
}
fn note(data: &Path, message: &str) {
    let _ = write_json_atomic_blocking(receipt(data, "status.json"), message);
}
pub fn status(data: &Path) -> Option<String> {
    read::<String>(&receipt(data, "status.json"))
        .ok()
        .filter(|s| !s.is_empty())
}
fn forward(
    path: &Path,
    args: &[OsString],
    wait: bool,
    trial: Option<(&Path, &str)>,
) -> Result<i32> {
    let mut child = Command::new(path).args(args).spawn().map_err(err)?;
    if wait {
        return Ok(child.wait().map_err(err)?.code().unwrap_or(1));
    }
    if let Some((data, signature)) = trial {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        // Do not kill a slow child. The parent has no GUI or task runtime.
        loop {
            if read::<Envelope>(&receipt(data, "active.json"))
                .is_ok_and(|v| v.signature == signature)
                && !receipt(data, "pending.json").exists()
            {
                break;
            }
            if child.try_wait().map_err(err)?.is_some() {
                return Err(status(data).unwrap_or_else(|| "新版未完成启动，保留原版。".into()));
            }
            if std::time::Instant::now() >= deadline {
                // No rollback while the child may still activate. Retain the
                // candidate and let its own ready() settle the switch.
                note(data,"新版启动尚未确认，未停止它。若持续无法打开，请在退出后从原入口使用 --recover-launcher。");
                return Ok(1);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(0)
}
/// Explicit one-session escape through the retained original entry.
/// No alternate executable, pointer rewrite, floor change or script mode.
pub fn recover_entry(data: &Path, current: &str) -> Result<Startup> {
    let activity = activity(data, false)?;
    let _lease = lock(data)?;
    recover(data)?;
    let exe = std::env::current_exe()
        .map_err(err)?
        .canonicalize()
        .map_err(err)?;
    if exe.starts_with(directory(data).canonicalize().map_err(err)?) {
        return Err("请从原解压目录启动恢复入口。".into());
    }
    if !receipt(data, "active.json").try_exists().map_err(err)?
        && !receipt(data, "pending.json").try_exists().map_err(err)?
    {
        return Err("当前没有待处理或已激活的启动器更新。".into());
    }
    suite_install::configure(Version::parse(current).map_err(err)?, None);
    let reason = suite_install::installed(data).err().unwrap_or_default();
    note(data, &format!("本次使用原启动器入口，未切换更新。{reason}"));
    activity.downgrade().map_err(err)?;
    Ok(Startup::Local(Session {
        data: data.into(),
        activity,
        trial: None,
    }))
}

pub fn start(
    data: &Path,
    current: &str,
    interactive: bool,
    script: bool,
    args: Vec<OsString>,
) -> Result<Startup> {
    let exe = std::env::current_exe().map_err(err)?;
    let pending = receipt(data, "pending.json");
    let active = receipt(data, "active.json");
    let version = Version::parse(current).map_err(err)?;
    if receipt(data, "transition.json").try_exists().map_err(err)? {
        let _exclusive = activity(data, false)?;
        let _lease = lock(data)?;
        if let Err(e) = recover(data) {
            let reason = format!("更新恢复待核对，暂时只打开玩家端。{e}");
            note(data, &reason);
            suite_install::configure(version, Some(reason));
            _exclusive.downgrade().map_err(err)?;
            return Ok(Startup::Local(Session {
                data: data.into(),
                activity: _exclusive,
                trial: None,
            }));
        }
    }
    let pending_attempt = interactive && pending.try_exists().map_err(err)?;
    if pending_attempt {
        if let Ok(exclusive) = activity(data, false) {
            let attempt = || -> Result<(Pending, PathBuf, Version)> {
                let p: Pending = read(&pending)?;
                let r = p.signed.verify(&public_key()?, true)?;
                if !p.plan.launcher {
                    return Err("无效的启动器切换记录".into());
                }
                let _lease = lock(data)?;
                remember(data, &p.signed, &r)?;
                r.verify_pair(&r.slot(data))?;
                let local = installed(data)?;
                if !p.plan.suite && local.as_ref().is_some_and(|s| s.1 < r.min_suite) {
                    return Err("此版本需要配套的服主套件。".into());
                }
                if p.plan.previous_suite != local.map(|s| s.0) {
                    return Err("套件已变化，请重新确认更新。".into());
                }
                if p.plan.suite {
                    r.suite.verify(data)?
                }
                Ok((p, r.slot(data).join(LAUNCHER), r.launcher.version))
            };
            match attempt() {
                Ok((p, target, v)) if same_file(&exe, &target) => {
                    if version != v {
                        return Err("启动器内置版本与发行记录不符。".into());
                    }
                    let release = p.signed.verify(&public_key()?, true)?;
                    if suite_install::suite_floor()? != release.min_suite {
                        return Err("启动器内置套件要求与发行记录不符。".into());
                    }
                    suite_install::configure(version, None);
                    return Ok(Startup::Local(Session {
                        data: data.into(),
                        activity: exclusive,
                        trial: Some(p),
                    }));
                }
                Ok((p, target, v)) if version < v => {
                    drop(exclusive);
                    // Only this attempt may contribute an error to the parent.
                    note(data, "");
                    match forward(&target, &args, false, Some((data, &p.signed.signature))) {
                        Ok(code) => return Ok(Startup::Forwarded(code)),
                        Err(e) => {
                            let _exclusive = activity(data, false)?;
                            let _lease = lock(data)?;
                            recover(data)?;
                            note(data, &e);
                        }
                    }
                }
                Ok(_) => note(data, "当前启动器版本已变化，请重新检查。"),
                Err(e) => note(data, &e),
            }
            // Do not loop on a failed candidate. Archives are kept for retry.
            let _ = fs::remove_file(&pending);
        } else {
            note(data, "工作台或游戏仍在运行，更新已延后。");
        }
    }
    let shared = activity(data, true)?;
    if active.try_exists().map_err(err)? {
        let launch = || -> Result<Option<i32>> {
            let signed: Envelope = read(&active)?;
            let r = signed.verify(&public_key()?, false)?;
            let slot = r.slot(data);
            if version >= r.launcher.version || same_file(&exe, &slot.join(LAUNCHER)) {
                return Ok(None);
            }
            r.verify_pair(&slot)?;
            forward(&slot.join(LAUNCHER), &args, script, None).map(Some)
        };
        match launch() {
            Ok(Some(code)) => return Ok(Startup::Forwarded(code)),
            Err(e) if !pending_attempt => note(data, &format!("新版不可用，使用原入口。{e}")),
            _ => {}
        }
    }
    // The active launcher record describes a release, not necessarily the
    // currently installed optional suite. Gate only that suite's actual uses.
    suite_install::configure(version, None);
    if let Err(reason) = suite_install::installed(data) {
        note(data, &format!("服主管理暂不可用。{reason}"))
    }
    Ok(Startup::Local(Session {
        data: data.into(),
        activity: shared,
        trial: None,
    }))
}

impl Session {
    /// Called only after the native workbench was created. Never switch the
    /// suite for a failed launch or while a detached supervisor holds a lease.
    pub fn ready(&mut self) -> Result<()> {
        let Some(p) = self.trial.take() else {
            return Ok(());
        };
        let data = &self.data;
        let _lease = lock(data)?;
        let r = p.signed.verify(&public_key()?, true)?;
        let proof = p
            .plan
            .suite
            .then(|| SuiteProof::from_package(data, &r, &p.signed))
            .transpose()?;
        let active = receipt(data, "active.json");
        let pending = receipt(data, "pending.json");
        // Write the complete candidate before the suite pointer changes.
        // If the process exits here the pending record remains for recovery.
        let prior = if active.try_exists().map_err(err)? {
            Some(read::<Envelope>(&active)?)
        } else {
            None
        };
        let journal = receipt(data, "transition.json");
        if p.plan.suite {
            write_json_atomic_blocking(
                &journal,
                &Transition {
                    prior,
                    next: p.signed.clone(),
                    previous_suite: p.plan.previous_suite.clone(),
                },
            )
            .map_err(err)?;
        }
        write_json_atomic_blocking(&active, &p.signed).map_err(err)?;
        if let Some(proof) = proof {
            if let Err(e) = suite_install::install_release(
                data,
                &r.suite.file(data),
                &proof,
                p.plan.previous_suite.as_deref(),
            ) {
                recover(data)?;
                note(data, &format!("本次更新未生效，保留原版。{e}"));
                return Err(e);
            }
            fs::remove_file(journal).map_err(err)?;
        }
        fs::remove_file(pending).map_err(err)?;
        note(data, &format!("已切换至 YLMCL {}。", r.product));
        self.activity.downgrade().map_err(err)?;
        Ok(())
    }
}
