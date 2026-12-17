//! Consent is granted to future managed creations, never inferred from a
//! manual pair or from the current time. A new opt-in starts a new cohort.
use super::*;

const POLICY: &str = "automatic-v1";
type Result<T> = std::result::Result<T, CommandError>;

fn read_policy(dir: &Path) -> Result<Option<String>> {
    let path = checked(dir, Path::new(POLICY))?;
    let mut file = match fs::File::open(path) {
        Ok(f) => f.take(65),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(failure(e)),
    };
    let mut token = String::new();
    file.read_to_string(&mut token).map_err(failure)?;
    match token.as_str() {
        "off" => Ok(None),
        v if hex(v, 64) => Ok(Some(token)),
        _ => Err(failure("无法识别自动去重设置，已停止自动处理")),
    }
}
fn policy(data: &Path) -> Result<Option<String>> {
    let dir = checked(data, Path::new(POOL))?;
    read_policy(&dir)
}
fn write_policy(dir: &Path, token: &str) -> Result<()> {
    ylmcl_storage::write_atomic_blocking(checked(dir, Path::new(POLICY))?, token.as_bytes())
        .map_err(failure)
}
pub(super) fn stop(dir: &Path) -> Result<()> {
    if checked(dir, Path::new(POLICY))?
        .try_exists()
        .map_err(failure)?
    {
        write_policy(dir, "off")?;
    }
    Ok(())
}
fn ticket(token: &str, id: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(format!("{token}/{id}").as_bytes()))
}
pub(crate) fn creation_ticket(data: &Path, id: &str) -> Option<String> {
    let token = policy(data).ok().flatten()?;
    Some(ticket(&token, id))
}

impl AppService {
    pub fn automatic_sharing(&self) -> Result<bool> {
        let data = self.require_data_dir()?;
        if policy(data)?.is_none() {
            return Ok(false);
        }
        let store = Store::open_with_lease(data, false, true)?
            .ok_or_else(|| failure("找不到共享记录，已暂停自动去重"))?;
        Ok(store.ledger.enabled && read_policy(&store.dir)?.is_some())
    }

    pub fn set_automatic_sharing(&self, enabled: bool) -> Result<()> {
        let data = self.require_data_dir()?;
        if enabled && deployment::directory_volume(data) != Some("NTFS") {
            return Err(failure("自动硬链接需要本机 NTFS 资料区"));
        }
        let Some(mut store) = Store::open(data, enabled)? else {
            return if policy(data)?.is_some() {
                Err(failure("找不到共享记录，请先核对资料区"))
            } else {
                Ok(())
            };
        };
        if !enabled {
            return stop(&store.dir);
        }
        if store.ledger.enabled && read_policy(&store.dir)?.is_some() {
            return Ok(());
        }
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(failure)?;
        let token = bytes.iter().map(|v| format!("{v:02x}")).collect::<String>();
        // A manual ledger permission must never turn into automatic consent
        // when a previous opt-out or a partially failed write is encountered.
        if !store.ledger.enabled {
            stop(&store.dir)?;
            store.ledger.enabled = true;
            store.save()?;
        }
        write_policy(&store.dir, &token)
    }

    // Runs only after successful publication, before the job releases its
    // existing writer lease. Failure cannot turn an installed game into a
    // failed install. The deployment ledger reports actual links separately.
    pub(crate) async fn auto_after_publication(
        &self,
        job: &std::sync::Arc<crate::job::Job>,
        id: String,
    ) {
        let Ok(data) = self.require_data_dir() else {
            return;
        };
        if !data.join(POOL).join(POLICY).is_file() {
            return;
        }
        let service = self.clone();
        let owner = job.clone();
        let result = tokio::task::spawn_blocking(move || service.auto_pair(&owner, &id)).await;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => ylmcl_storage::diagnostic!("automatic sharing stopped: {}", e.message),
            Err(e) => ylmcl_storage::diagnostic!("automatic sharing worker stopped: {e}"),
        }
    }
    fn auto_pair(&self, job: &crate::job::Job, id: &str) -> Result<()> {
        let data = local(self.require_data_dir()?)?;
        let Some(token) = policy(&data)? else {
            return Ok(());
        };
        let current = instances::load(&data, id)?;
        let eligible = |i: &LoadedInstance| {
            !i.preserves_existing_layout()
                && i.document.sharing_ticket.as_ref() == Some(&ticket(&token, i.id()))
                && i.dir.starts_with(&data)
                && has_receipt(i)
        };
        if !eligible(&current) {
            return Ok(());
        }
        let own_scope = SessionScope::for_instance(&current);
        if !job
            .scope_guard
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|g| g.owns(&own_scope))
        {
            return Err(stale_pair());
        }
        let Some(mut store) = Store::open(&data, false)? else {
            return Ok(());
        };
        if !store.ledger.enabled
            || read_policy(&store.dir)?.as_ref() != Some(&token)
            || store.ledger.instances.get(id).is_some_and(|r| !r.enabled)
        {
            return Ok(());
        }
        let cache = self.configured_file_cache(None).ok().flatten();
        let volume = deployment::observe_usage(&store.dir.join("lease"))
            .map_err(failure)?
            .id;
        for other in instances::load_registry(&data)?.instances {
            if other.id() == id
                || !eligible(&other)
                || store
                    .ledger
                    .instances
                    .get(other.id())
                    .is_some_and(|r| !r.enabled)
            {
                continue;
            }
            let Ok((peer_path, _)) = visible_game(&data, &other) else {
                continue;
            };
            if peer_path == local(&current.game_dir())?
                || !CheckedFile::open(&other.instance_file())
                    .and_then(|f| f.state())
                    .is_ok_and(|s| s.id.same_volume(volume))
            {
                continue;
            }
            let scope = SessionScope::for_instance(&other);
            let Ok(peer_guard) = GameWriteGuard::acquire(
                &self.coordination,
                scope,
                BusyOwner::Install("新游戏自动去重".into()),
            ) else {
                continue;
            };
            let left = instances::load(&data, id)?;
            let right = instances::load(&data, other.id())?;
            if !eligible(&left)
                || !eligible(&right)
                || !peer_guard.owns(&SessionScope::for_instance(&right))
                || left.game_dir() != current.game_dir()
            {
                return Err(stale_pair());
            }
            project_pair(&mut store, left, right, None, None, cache.as_deref(), true)?;
        }
        Ok(())
    }
}
