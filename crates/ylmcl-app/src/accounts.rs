//! The account index: safe display summaries plus the explicit selection.
//!
//! ARCH-BOUNDARY(app/accounts): owns account identity facts, never secrets. The
//! protected refresh credential lives in `credentials`, the live tokens live in
//! `auth`. A removed account disappears from this index first; the credential
//! deletion is reported separately so a failed cleanup is visible instead of
//! being hidden behind a clean list.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ylmcl_contract::{AccountSummary, AccountsResponse, CommandError, ErrorCode};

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
            needs_reauth: self.needs_reauth,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct AccountsFile {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    accounts: Vec<AccountRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected_account_id: Option<String>,
}

/// One JSON index under the auth directory. Reads are tolerant of a missing
/// file (a fresh installation has no accounts) but never of a corrupt one.
#[derive(Debug, Clone)]
pub(crate) struct AccountsStore {
    path: PathBuf,
}

impl AccountsStore {
    pub(crate) fn new(auth_dir: &Path) -> Self {
        Self {
            path: auth_dir.join("accounts.json"),
        }
    }

    fn read(&self) -> Result<AccountsFile, CommandError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                let mut file: AccountsFile = serde_json::from_slice(&bytes).map_err(|error| {
                    invalid(format!(
                        "account index {} is not readable: {error}",
                        self.path.display()
                    ))
                })?;
                if file.schema_version == 0 {
                    file.schema_version = ACCOUNTS_SCHEMA_VERSION;
                }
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

    /// Insert or refresh one account. A re-authorization keeps the original
    /// `added_at` so the index order stays stable.
    pub(crate) fn upsert(&self, account: &AccountSummary) -> Result<(), CommandError> {
        let mut file = self.read()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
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
        self.write(&file)
    }

    pub(crate) fn mark_needs_reauth(
        &self,
        account_id: &str,
        needs_reauth: bool,
    ) -> Result<(), CommandError> {
        let mut file = self.read()?;
        let Some(record) = file
            .accounts
            .iter_mut()
            .find(|record| record.account_id == account_id)
        else {
            return Err(unknown_account(account_id));
        };
        if record.needs_reauth == needs_reauth {
            return Ok(());
        }
        record.needs_reauth = needs_reauth;
        self.write(&file)
    }

    /// Set the explicit selection. Returns the previous id, if any.
    pub(crate) fn select(&self, account_id: &str) -> Result<Option<String>, CommandError> {
        let mut file = self.read()?;
        if !file
            .accounts
            .iter()
            .any(|record| record.account_id == account_id)
        {
            return Err(unknown_account(account_id));
        }
        let previous = file.selected_account_id.replace(account_id.to_string());
        self.write(&file)?;
        Ok(previous)
    }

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
    pub(crate) fn remove(&self, account_id: &str) -> Result<AccountSummary, CommandError> {
        let mut file = self.read()?;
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
        self.write(&file)?;
        Ok(removed)
    }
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
}
