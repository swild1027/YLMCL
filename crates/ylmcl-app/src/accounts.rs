//! The account index: safe display summaries plus the explicit selection.
//!
//! ARCH-BOUNDARY(app/accounts): owns account identity facts, never secrets. The
//! protected refresh credential lives in `credentials`, the live tokens live in
//! `auth`. A removed account disappears from this index first; the credential
//! deletion is reported separately so a failed cleanup is visible instead of
//! being hidden behind a clean list.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ylmcl_contract::{AccountSummary, AccountsResponse, CommandError, ErrorCode};

/// How long one account-index update waits for another process. The writer only
/// re-reads, edits and publishes one small JSON file, so contention should last
/// milliseconds; a longer wait means the other writer is stuck.
const INDEX_LOCK_WAIT: Duration = Duration::from_secs(10);
const INDEX_LOCK_POLL: Duration = Duration::from_millis(20);

pub(crate) const ACCOUNTS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AccountRecord {
    account_id: String,
    player_name: String,
    player_uuid: String,
    #[serde(default)]
    needs_reauth: bool,
    #[serde(default)]
    added_at_unix: u64,
}

impl AccountRecord {
    fn summary(&self) -> AccountSummary {
        AccountSummary {
            account_id: self.account_id.clone(),
            player_name: self.player_name.clone(),
            player_uuid: self.player_uuid.clone(),
            needs_reauth: !self.account_id.starts_with("offline-") && self.needs_reauth,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AccountsFile {
    schema_version: u32,
    accounts: Vec<AccountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected_account_id: Option<String>,
    generation: u64,
}

/// One JSON index under the auth directory. Reads are tolerant of a missing
/// file (a fresh installation has no accounts) but never of a corrupt one.
#[derive(Debug, Clone)]
pub(crate) struct AccountsStore {
    path: PathBuf,
    lock: PathBuf,
}

impl AccountsStore {
    pub(crate) fn new(auth_dir: &Path) -> Self {
        Self {
            path: auth_dir.join("accounts.json"),
            lock: auth_dir.join("locks").join("accounts.lease"),
        }
    }

    /// Serialize every read-modify-write of the index across processes. The
    /// lease ends with the handle, so a crashed writer never leaves a stale
    /// lock behind.
    pub(crate) fn lock(&self) -> Result<ylmcl_storage::FileLease, CommandError> {
        let deadline = Instant::now() + INDEX_LOCK_WAIT;
        loop {
            match ylmcl_storage::FileLease::try_acquire(&self.lock, false) {
                Ok(Some(lease)) => return Ok(lease),
                Ok(None) => {}
                Err(error) => {
                    return Err(CommandError::new(
                        ErrorCode::CredentialStorageFailed,
                        format!(
                            "cannot open the account index lock {}: {error}",
                            self.lock.display()
                        ),
                    ))
                }
            }
            if Instant::now() >= deadline {
                return Err(CommandError::new(
                    ErrorCode::CredentialStorageFailed,
                    format!(
                        "timed out waiting for another launcher process to finish updating {}",
                        self.path.display()
                    ),
                ));
            }
            std::thread::sleep(INDEX_LOCK_POLL);
        }
    }

    fn update<T>(
        &self,
        change: impl FnOnce(&mut AccountsFile) -> Result<T, CommandError>,
    ) -> Result<T, CommandError> {
        let _lease = self.lock()?;
        let mut file = self.read()?;
        let value = change(&mut file)?;
        self.write(&file)?;
        Ok(value)
    }

    fn read(&self) -> Result<AccountsFile, CommandError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let file: AccountsFile = serde_json::from_slice(&bytes).map_err(|error| {
                    invalid(format!(
                        "account index {} is not readable: {error}",
                        self.path.display()
                    ))
                })?;
                if file.schema_version != ACCOUNTS_SCHEMA_VERSION {
                    return Err(invalid(format!(
                        "account index {} uses schema {} but this build writes {}",
                        self.path.display(),
                        file.schema_version,
                        ACCOUNTS_SCHEMA_VERSION
                    )));
                }
                Ok(file)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AccountsFile {
                schema_version: ACCOUNTS_SCHEMA_VERSION,
                accounts: Vec::new(),
                selected_account_id: None,
                generation: 0,
            }),
            Err(error) => Err(invalid(format!(
                "cannot read account index {}: {error}",
                self.path.display()
            ))),
        }
    }

    fn write(&self, file: &AccountsFile) -> Result<(), CommandError> {
        let bytes = serde_json::to_vec_pretty(file)
            .map_err(|error| invalid(format!("cannot encode account index: {error}")))?;
        ylmcl_storage::write_atomic_blocking(&self.path, &bytes).map_err(|error| {
            invalid(format!(
                "cannot publish account index {}: {error}",
                self.path.display()
            ))
        })
    }

    pub(crate) fn list(&self) -> Result<AccountsResponse, CommandError> {
        let file = self.read()?;
        let mut accounts: Vec<AccountSummary> = Vec::with_capacity(file.accounts.len());
        for record in &file.accounts {
            let summary = record.summary();
            if accounts
                .iter()
                .any(|known| known.account_id == summary.account_id)
            {
                continue;
            }
            accounts.push(summary);
        }
        let selected = file
            .selected_account_id
            .clone()
            .filter(|id| accounts.iter().any(|account| &account.account_id == id));
        Ok(AccountsResponse {
            accounts,
            selected_account_id: selected,
        })
    }

    pub(crate) fn find(&self, account_id: &str) -> Result<Option<AccountSummary>, CommandError> {
        Ok(self
            .read()?
            .accounts
            .iter()
            .find(|record| record.account_id == account_id)
            .map(AccountRecord::summary))
    }

    pub(crate) fn create_offline(&self, name: &str) -> Result<AccountsResponse, CommandError> {
        let name = name.trim();
        if !(3..=16).contains(&name.len())
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(CommandError::invalid_argument(
                "离线玩家名需为 3–16 位英文字母、数字或下划线。",
            ));
        }
        let uuid = ylmcl_core::offline_uuid(name);
        let id = format!("offline-{uuid}");
        self.update(|file| {
            if file.accounts.iter().any(|a| {
                a.account_id.starts_with("offline-") && a.player_name.eq_ignore_ascii_case(name)
            }) {
                return Err(CommandError::invalid_argument("这个离线玩家名已经存在。"));
            }
            upsert_in(
                file,
                &AccountSummary {
                    account_id: id.clone(),
                    player_name: name.into(),
                    player_uuid: uuid,
                    needs_reauth: false,
                },
            );
            file.selected_account_id = Some(id);
            Ok(())
        })?;
        self.list()
    }

    /// Insert or refresh one account. A re-authorization keeps the original
    /// `added_at` so the index order stays stable.
    #[cfg(test)]
    pub(crate) fn upsert(&self, account: &AccountSummary) -> Result<(), CommandError> {
        self.update(|file| {
            upsert_in(file, account);
            Ok(())
        })
    }

    pub(crate) fn generation(&self) -> Result<u64, CommandError> {
        Ok(self.read()?.generation)
    }

    pub(crate) fn expect_generation(&self, expected: u64) -> Result<(), CommandError> {
        if self.generation()? == expected {
            Ok(())
        } else {
            Err(CommandError::new(
                ErrorCode::InvalidArgument,
                "accounts changed while the launch identity was being resolved; retry the launch",
            ))
        }
    }

    /// Publish a credential and its index entry under the same cross-process
    /// lease. The generation check makes a remove that happened during the
    /// network exchange win over a late authorization or refresh response.
    pub(crate) fn upsert_credential(
        &self,
        expected_generation: u64,
        account: &AccountSummary,
        require_existing: bool,
        save: impl FnOnce() -> Result<(), CommandError>,
        discard: impl FnOnce() -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let _lease = self.lock()?;
        let mut file = self.read()?;
        if file.generation != expected_generation {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                "accounts changed while authorization was in flight; the late result was discarded",
            ));
        }
        if require_existing
            && !file
                .accounts
                .iter()
                .any(|record| record.account_id == account.account_id)
        {
            return Err(unknown_account(&account.account_id));
        }
        save()?;
        upsert_in(&mut file, account);
        if let Err(error) = self.write(&file) {
            return match discard() {
                Ok(()) => Err(error),
                Err(cleanup) => Err(CommandError::new(
                    ErrorCode::CredentialStorageFailed,
                    format!(
                        "{}; the unindexed credential could not be removed: {}",
                        error.message, cleanup.message
                    ),
                )),
            };
        }
        Ok(())
    }

    pub(crate) fn mark_needs_reauth(
        &self,
        account_id: &str,
        needs_reauth: bool,
    ) -> Result<(), CommandError> {
        self.update(|file| {
            let Some(record) = file
                .accounts
                .iter_mut()
                .find(|record| record.account_id == account_id)
            else {
                return Err(unknown_account(account_id));
            };
            if record.needs_reauth != needs_reauth {
                record.needs_reauth = needs_reauth;
            }
            Ok(())
        })
    }

    /// Set the explicit selection. Returns the previous id, if any.
    pub(crate) fn select(&self, account_id: &str) -> Result<Option<String>, CommandError> {
        self.update(|file| {
            if !file
                .accounts
                .iter()
                .any(|record| record.account_id == account_id)
            {
                return Err(unknown_account(account_id));
            }
            Ok(file.selected_account_id.replace(account_id.to_string()))
        })
    }

    pub(crate) fn clear_selection(&self) -> Result<(), CommandError> {
        self.update(|file| {
            file.selected_account_id = None;
            Ok(())
        })
    }

    #[cfg(test)]
    pub(crate) fn selected(&self) -> Result<Option<AccountSummary>, CommandError> {
        let file = self.read()?;
        let Some(id) = file.selected_account_id.as_deref() else {
            return Ok(None);
        };
        Ok(file
            .accounts
            .iter()
            .find(|record| record.account_id == id)
            .map(AccountRecord::summary))
    }

    /// Remove one account from the index. The selection is cleared when it
    /// pointed at the removed account. Returns the removed summary.
    #[cfg(test)]
    pub(crate) fn remove(&self, account_id: &str) -> Result<AccountSummary, CommandError> {
        self.update(|file| remove_in(file, account_id))
    }

    /// Remove the index and credential under one lease. Repeating the operation
    /// after a credential-delete failure is safe and does not resurrect the index.
    pub(crate) fn remove_with(
        &self,
        account_id: &str,
        remove_credential: impl FnOnce() -> Result<bool, CommandError>,
    ) -> Result<bool, CommandError> {
        let _lease = self.lock()?;
        let mut file = self.read()?;
        let indexed = file
            .accounts
            .iter()
            .any(|record| record.account_id == account_id);
        if indexed {
            remove_in(&mut file, account_id)?;
            self.write(&file)?;
        }
        let credential_existed = remove_credential()?;
        Ok(indexed || credential_existed)
    }

    /// Reconcile the index with the credential files that actually exist. Both
    /// the directory scan and repair hold the same lease as credential publication.
    pub(crate) fn reconcile(
        &self,
        stored_ids: impl FnOnce() -> Result<Vec<String>, CommandError>,
        remove_orphan: impl Fn(&str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let _lease = self.lock()?;
        let stored_ids = stored_ids()?;
        let mut file = self.read()?;
        let stored: HashSet<&str> = stored_ids.iter().map(String::as_str).collect();
        let mut changed = false;
        for record in &mut file.accounts {
            if !record.account_id.starts_with("offline-")
                && !stored.contains(record.account_id.as_str())
                && !record.needs_reauth
            {
                record.needs_reauth = true;
                changed = true;
            }
        }
        if changed {
            self.write(&file)?;
        }
        let indexed: HashSet<&str> = file
            .accounts
            .iter()
            .map(|record| record.account_id.as_str())
            .collect();
        for id in stored_ids {
            if !indexed.contains(id.as_str()) {
                remove_orphan(&id)?;
            }
        }
        Ok(())
    }
}

fn upsert_in(file: &mut AccountsFile, account: &AccountSummary) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    if let Some(existing) = file
        .accounts
        .iter_mut()
        .find(|record| record.account_id == account.account_id)
    {
        existing.player_name = account.player_name.clone();
        existing.player_uuid = account.player_uuid.clone();
        existing.needs_reauth = account.needs_reauth;
    } else {
        file.accounts.push(AccountRecord {
            account_id: account.account_id.clone(),
            player_name: account.player_name.clone(),
            player_uuid: account.player_uuid.clone(),
            needs_reauth: account.needs_reauth,
            added_at_unix: now,
        });
    }
}

fn remove_in(file: &mut AccountsFile, account_id: &str) -> Result<AccountSummary, CommandError> {
    let Some(index) = file
        .accounts
        .iter()
        .position(|record| record.account_id == account_id)
    else {
        return Err(unknown_account(account_id));
    };
    let removed = file.accounts.remove(index).summary();
    if file.selected_account_id.as_deref() == Some(account_id) {
        file.selected_account_id = None;
    }
    file.generation = file.generation.saturating_add(1);
    Ok(removed)
}

fn unknown_account(account_id: &str) -> CommandError {
    CommandError::new(
        ErrorCode::InvalidArgument,
        format!("no stored account matches {account_id:?}; refresh the account list"),
    )
}

fn invalid(message: impl Into<String>) -> CommandError {
    CommandError::new(ErrorCode::InvalidArgument, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join("accounts");
        std::fs::create_dir_all(&base).expect("test temp base");
        let dir = base.join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn account(id: &str, name: &str) -> AccountSummary {
        AccountSummary {
            account_id: id.to_string(),
            player_name: name.to_string(),
            player_uuid: format!("uuid-{id}"),
            needs_reauth: false,
        }
    }

    #[test]
    fn an_empty_index_lists_nothing() {
        let dir = temp_dir("empty");
        let store = AccountsStore::new(&dir);
        let response = store.list().expect("list");
        assert!(response.accounts.is_empty());
        assert!(response.selected_account_id.is_none());
        assert!(store.selected().expect("selected").is_none());
    }

    #[test]
    fn upsert_keeps_one_entry_and_a_stable_order() {
        let dir = temp_dir("upsert");
        let store = AccountsStore::new(&dir);
        store.upsert(&account("msa-1", "First")).unwrap();
        store.upsert(&account("msa-2", "Second")).unwrap();
        store.upsert(&account("msa-1", "Renamed")).unwrap();
        let response = store.list().unwrap();
        assert_eq!(response.accounts.len(), 2);
        assert_eq!(response.accounts[0].player_name, "Renamed");
        assert_eq!(response.accounts[1].player_name, "Second");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_survives_a_reload_and_clears_when_the_account_goes_away() {
        let dir = temp_dir("select");
        let store = AccountsStore::new(&dir);
        store.upsert(&account("msa-1", "First")).unwrap();
        store.upsert(&account("msa-2", "Second")).unwrap();
        assert_eq!(store.select("msa-1").unwrap(), None);
        let reopened = AccountsStore::new(&dir);
        assert_eq!(
            reopened.list().unwrap().selected_account_id.as_deref(),
            Some("msa-1")
        );
        assert_eq!(reopened.select("msa-2").unwrap().as_deref(), Some("msa-1"));
        reopened.remove("msa-2").unwrap();
        let response = reopened.list().unwrap();
        assert!(response.selected_account_id.is_none());
        assert_eq!(response.accounts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_ids_are_explicit_errors() {
        let dir = temp_dir("unknown");
        let store = AccountsStore::new(&dir);
        assert_eq!(
            store.select("ghost").unwrap_err().code,
            ErrorCode::InvalidArgument
        );
        assert!(store.remove("ghost").is_err());
        assert!(store.find("ghost").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_index_is_an_error_not_an_empty_list() {
        let dir = temp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("accounts.json"), b"{not json").unwrap();
        let store = AccountsStore::new(&dir);
        assert!(store.list().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_future_index_schema_is_rejected_and_left_untouched() {
        let dir = temp_dir("future-schema");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("accounts.json");
        let original =
            br#"{"schema_version":99,"accounts":[],"selected_account_id":null,"generation":0}"#;
        std::fs::write(&path, original).unwrap();
        let store = AccountsStore::new(&dir);
        let error = store.list().expect_err("a newer schema is not readable");
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn needs_reauth_is_visible_and_clears_on_reauthorization() {
        let dir = temp_dir("reauth");
        let store = AccountsStore::new(&dir);
        store.upsert(&account("msa-1", "First")).unwrap();
        store.mark_needs_reauth("msa-1", true).unwrap();
        assert!(store.find("msa-1").unwrap().unwrap().needs_reauth);
        let mut refreshed = account("msa-1", "First");
        refreshed.needs_reauth = false;
        store.upsert(&refreshed).unwrap();
        assert!(!store.find("msa-1").unwrap().unwrap().needs_reauth);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_index_update_waits_for_another_holders_lease() {
        let dir = temp_dir("lock-wait");
        let store = AccountsStore::new(&dir);
        let lease =
            ylmcl_storage::FileLease::try_acquire(&dir.join("locks").join("accounts.lease"), false)
                .unwrap()
                .expect("the test holds the index lease");
        let writer = {
            let store = store.clone();
            std::thread::spawn(move || store.upsert(&account("msa-1", "First")))
        };
        std::thread::sleep(Duration::from_millis(150));
        assert!(
            !writer.is_finished(),
            "the index update must wait for the other lease"
        );
        drop(lease);
        writer.join().unwrap().expect("update after release");
        assert_eq!(store.list().unwrap().accounts.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconciliation_marks_missing_credentials_and_removes_orphans() {
        let dir = temp_dir("reconcile");
        let store = AccountsStore::new(&dir);
        store.upsert(&account("msa-1", "NoCredential")).unwrap();
        store.upsert(&account("msa-2", "WithCredential")).unwrap();
        let credentials = dir.join("credentials");
        std::fs::create_dir_all(&credentials).unwrap();
        std::fs::write(credentials.join("msa-2.json"), b"{}").unwrap();
        std::fs::write(credentials.join("msa-orphan.json"), b"{}").unwrap();
        store
            .reconcile(
                || Ok(vec!["msa-2".to_string(), "msa-orphan".to_string()]),
                |id| {
                    std::fs::remove_file(credentials.join(format!("{id}.json")))
                        .map_err(|error| invalid(error.to_string()))
                },
            )
            .unwrap();
        let response = store.list().unwrap();
        assert_eq!(response.accounts.len(), 2);
        let missing = response
            .accounts
            .iter()
            .find(|account| account.account_id == "msa-1")
            .expect("indexed account stays visible");
        assert!(missing.needs_reauth);
        assert!(
            !response
                .accounts
                .iter()
                .find(|account| account.account_id == "msa-2")
                .expect("account with a credential")
                .needs_reauth
        );
        assert!(!credentials.join("msa-orphan.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_late_credential_commit_cannot_cross_a_persistent_remove_generation() {
        let dir = temp_dir("generation");
        let store = AccountsStore::new(&dir);
        store.upsert(&account("msa-1", "First")).unwrap();
        let generation = store.generation().unwrap();
        store.remove("msa-1").unwrap();
        let mut saved = false;
        let error = store
            .upsert_credential(
                generation,
                &account("msa-1", "Late"),
                false,
                || {
                    saved = true;
                    Ok(())
                },
                || Ok(()),
            )
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        assert!(!saved, "a late response must not write the secret");
        assert!(store.list().unwrap().accounts.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconciliation_waits_for_the_credential_publication_transaction() {
        use std::sync::mpsc;

        let dir = temp_dir("reconcile-lock");
        let store = AccountsStore::new(&dir);
        let generation = store.generation().unwrap();
        let summary = account("msa-1", "First");
        let (publishing, publishing_rx) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let writer = {
            let store = store.clone();
            std::thread::spawn(move || {
                store.upsert_credential(
                    generation,
                    &summary,
                    false,
                    || {
                        publishing.send(()).unwrap();
                        release_rx.recv().unwrap();
                        Ok(())
                    },
                    || Ok(()),
                )
            })
        };
        publishing_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let (scanning, scanning_rx) = mpsc::channel();
        let reader = {
            let store = store.clone();
            std::thread::spawn(move || {
                store.reconcile(
                    || {
                        scanning.send(()).unwrap();
                        Ok(vec!["msa-1".to_string()])
                    },
                    |_| panic!("the published credential is not an orphan"),
                )
            })
        };
        let started_early = scanning_rx.recv_timeout(Duration::from_millis(100));
        release.send(()).unwrap();
        writer.join().unwrap().expect("publish the credential");
        reader.join().unwrap().expect("reconcile after publication");
        assert_eq!(started_early, Err(mpsc::RecvTimeoutError::Timeout));
        assert!(!store.list().unwrap().accounts[0].needs_reauth);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
