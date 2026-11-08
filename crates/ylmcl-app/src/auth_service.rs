//! The Microsoft account use case: one in-flight device-code attempt, the
//! account index, the protected credential and the on-demand refresh.
//!
//! ARCH-BOUNDARY(app/auth_service): this is the only place that decides when a
//! credential is saved, when an account is marked signed-out and which identity
//! a launch uses. The network conversation lives in `auth`, the secret bytes in
//! `credentials`, the summaries in `accounts`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ylmcl_contract::{
    AccountSummary, AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthState,
    CommandError, ErrorCode, VersionLogin,
};

use crate::accounts::AccountsStore;
use crate::auth::{AuthFlow, AuthSettings, MinecraftIdentity};
use crate::credentials::CredentialStore;

/// The identity facts one launch needs. No refresh credential.
#[derive(Clone)]
pub(crate) struct LaunchIdentity {
    pub player_name: String,
    pub player_uuid: String,
    pub access_token: String,
    pub client_id: String,
    pub xuid: Option<String>,
}

impl std::fmt::Debug for LaunchIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchIdentity")
            .field("player_name", &self.player_name)
            .field("player_uuid", &self.player_uuid)
            .field("access_token", &"<redacted>")
            .field("client_id", &self.client_id)
            .field("xuid", &self.xuid)
            .finish()
    }
}

impl LaunchIdentity {
    fn from_outcome(identity: &MinecraftIdentity) -> Self {
        Self {
            player_name: identity.player_name.clone(),
            player_uuid: identity.player_uuid.clone(),
            access_token: identity.access_token.clone(),
            client_id: identity.client_id.clone(),
            xuid: identity.xuid.clone(),
        }
    }
}

struct AttemptState {
    id: String,
    snapshot: Mutex<AuthAttemptSnapshot>,
    cancel: AtomicBool,
    /// Set when the attempt reaches a terminal state, so a late response from a
    /// cancelled attempt cannot overwrite it.
    terminal: AtomicBool,
}

struct CachedToken {
    expires_at: std::time::Instant,
    identity: LaunchIdentity,
}

/// Owns every Microsoft account fact. Cloned through an Arc by the service.
pub(crate) struct MicrosoftAccounts {
    flow: AuthFlow,
    settings: AuthSettings,
    accounts: AccountsStore,
    credentials: CredentialStore,
    attempt: Mutex<Option<Arc<AttemptState>>>,
    cache: Mutex<HashMap<String, CachedToken>>,
    /// One async gate per account: a concurrent launch waits for the refresh
    /// that is already running and then reuses its rotated token instead of
    /// racing a single-use credential.
    refreshes: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    generation: AtomicU64,
    /// The index/credential reconciliation runs once per process, before the
    /// first account operation can add or remove anything.
    reconciled: Mutex<bool>,
}

impl MicrosoftAccounts {
    pub(crate) fn new(client: reqwest::Client, auth_dir: &Path, settings: AuthSettings) -> Self {
        Self {
            flow: AuthFlow::new(client, settings.clone()),
            settings,
            accounts: AccountsStore::new(auth_dir),
            credentials: CredentialStore::new(auth_dir),
            attempt: Mutex::new(None),
            cache: Mutex::new(HashMap::new()),
            refreshes: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(0),
            reconciled: Mutex::new(false),
        }
    }

    /// Repair the index/credential pair after an interrupted save or removal.
    /// Runs once; a failure stays retryable on the next account operation
    /// instead of being reported as an empty or healthy account list.
    fn ensure_reconciled(&self) -> Result<(), CommandError> {
        let mut done = self.reconciled.lock().unwrap();
        if *done {
            return Ok(());
        }
        self.accounts.reconcile(
            || self.credentials.stored_account_ids(),
            |account_id| self.credentials.remove(account_id).map(|_| ()),
        )?;
        *done = true;
        Ok(())
    }

    /// Begin one authorization. A previous attempt, if still running, is
    /// cancelled first: there is at most one in-flight attempt.
    pub(crate) async fn start(
        self: &Arc<Self>,
        explicit_client_id: Option<&str>,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        self.ensure_reconciled()?;
        let account_generation = self.accounts.generation()?;
        let client_id = self.settings.resolve_client_id(explicit_client_id)?;
        let previous = { self.attempt.lock().unwrap().clone() };
        if let Some(previous) = previous {
            previous.cancel.store(true, Ordering::SeqCst);
            // Force the old attempt to a terminal state even if its task is
            // still sleeping between polls.
            Self::settle(
                &previous,
                AuthState::Cancelled,
                None,
                Some(CommandError::new(
                    ErrorCode::Cancelled,
                    "the previous authorization attempt was replaced",
                )),
            );
        }

        let start = self.flow.start_device_code(&client_id).await?;
        let attempt_id = next_attempt_id();
        let snapshot = AuthAttemptSnapshot {
            attempt_id: attempt_id.clone(),
            state: AuthState::WaitingForUser,
            user_code: start.user_code.clone(),
            verification_uri: start.verification_uri.clone(),
            expires_in_seconds: start.expires_in_seconds,
            interval_seconds: start.interval_seconds,
            account: None,
            error: None,
        };
        let state = Arc::new(AttemptState {
            id: attempt_id,
            snapshot: Mutex::new(snapshot.clone()),
            cancel: AtomicBool::new(false),
            terminal: AtomicBool::new(false),
        });
        *self.attempt.lock().unwrap() = Some(Arc::clone(&state));

        let this = Arc::clone(self);
        let attempt_state = Arc::clone(&state);
        let generation = self.generation.load(Ordering::SeqCst);
        tokio::spawn(async move {
            let verifying = {
                let attempt_state = Arc::clone(&attempt_state);
                move || {
                    if !attempt_state.terminal.load(Ordering::SeqCst) {
                        let mut snapshot = attempt_state.snapshot.lock().unwrap();
                        snapshot.state = AuthState::Verifying;
                    }
                }
            };
            let result = this
                .flow
                .wait_for_account(&start, &client_id, &attempt_state.cancel, verifying)
                .await;
            match result {
                Ok(outcome) => {
                    if attempt_state.cancel.load(Ordering::SeqCst)
                        || this.generation.load(Ordering::SeqCst) != generation
                    {
                        return;
                    }
                    let identity = outcome.identity;
                    let summary = identity.summary();
                    let committed = this.accounts.upsert_credential(
                        account_generation,
                        &summary,
                        false,
                        || {
                            this.credentials
                                .save(&identity.account_id, &outcome.refresh_token)
                        },
                        || this.credentials.remove(&identity.account_id).map(|_| ()),
                    );
                    if let Err(error) = committed {
                        *this.reconciled.lock().unwrap() = false;
                        Self::settle(&attempt_state, AuthState::Failed, None, Some(error));
                        return;
                    }
                    this.cache.lock().unwrap().insert(
                        identity.account_id.clone(),
                        CachedToken {
                            expires_at: identity.expires_at,
                            identity: LaunchIdentity::from_outcome(&identity),
                        },
                    );
                    Self::settle(&attempt_state, AuthState::Succeeded, Some(summary), None);
                }
                Err(error) => {
                    let state = match error.code {
                        ErrorCode::Cancelled => AuthState::Cancelled,
                        ErrorCode::AuthRejected | ErrorCode::NeedsReauth => AuthState::Rejected,
                        ErrorCode::AuthExpired => AuthState::Expired,
                        _ => AuthState::Failed,
                    };
                    Self::settle(&attempt_state, state, None, Some(error));
                }
            }
        });

        Ok(snapshot)
    }

    /// Terminal writes happen once. The first writer wins; later ones are
    /// ignored, so a cancelled attempt never turns into a success.
    fn settle(
        state: &Arc<AttemptState>,
        status: AuthState,
        account: Option<AccountSummary>,
        error: Option<CommandError>,
    ) {
        if state.terminal.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut snapshot = state.snapshot.lock().unwrap();
        snapshot.state = status;
        snapshot.account = account;
        snapshot.error = error;
    }

    pub(crate) fn status(&self, attempt_id: &str) -> Result<AuthAttemptSnapshot, CommandError> {
        let attempt = self.attempt.lock().unwrap().clone();
        let Some(attempt) = attempt else {
            return Err(unknown_attempt(attempt_id));
        };
        if attempt.id != attempt_id {
            return Err(unknown_attempt(attempt_id));
        }
        let snapshot = attempt.snapshot.lock().unwrap().clone();
        Ok(snapshot)
    }

    /// Cancel one attempt. Returns the snapshot after the cancellation.
    pub(crate) fn cancel(&self, attempt_id: &str) -> Result<AuthAttemptSnapshot, CommandError> {
        let attempt = {
            let attempt = self.attempt.lock().unwrap().clone();
            match attempt {
                Some(attempt) if attempt.id == attempt_id => attempt,
                _ => return Err(unknown_attempt(attempt_id)),
            }
        };
        attempt.cancel.store(true, Ordering::SeqCst);
        Self::settle(
            &attempt,
            AuthState::Cancelled,
            None,
            Some(CommandError::new(
                ErrorCode::Cancelled,
                "the authorization attempt was cancelled",
            )),
        );
        let snapshot = attempt.snapshot.lock().unwrap().clone();
        Ok(snapshot)
    }

    pub(crate) fn list(&self) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.list()
    }

    pub(crate) fn select(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.select(&request.account_id)?;
        self.accounts.list()
    }

    pub(crate) fn clear_selection(&self) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.clear_selection()?;
        self.accounts.list()
    }

    pub(crate) fn shutdown(&self) {
        let attempt = self.attempt.lock().unwrap().clone();
        if let Some(attempt) = attempt {
            attempt.cancel.store(true, Ordering::SeqCst);
            Self::settle(
                &attempt,
                AuthState::Cancelled,
                None,
                Some(CommandError::new(
                    ErrorCode::Cancelled,
                    "launcher shutdown cancelled the authorization attempt",
                )),
            );
        }
    }

    /// Remove one account: index first, then the credential. A failed credential
    /// deletion is reported, and the account stays removed locally.
    pub(crate) fn remove(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        let result = self.accounts.remove_with(&request.account_id, || {
            self.credentials.remove(&request.account_id)
        });
        self.cache.lock().unwrap().remove(&request.account_id);
        self.generation.fetch_add(1, Ordering::SeqCst);
        match result {
            Ok(true) => Ok(self.accounts.list()?),
            Ok(false) => Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "no stored account matches {:?}; refresh the account list",
                    request.account_id
                ),
            )),
            Err(error) => {
                Err(CommandError::new(
                    error.code,
                    format!(
                        "account {} was removed from the list, but its credential file could not be deleted: {}; retry remove",
                        request.account_id, error.message
                    ),
                ))
            }
        }
    }

    /// A version's login choice takes precedence over the shell's default account.
    pub(crate) async fn launch_identity(
        &self,
        explicit_account_id: Option<&str>,
        version_login: Option<&VersionLogin>,
    ) -> Result<Option<LaunchIdentity>, CommandError> {
        if version_login == Some(&VersionLogin::Offline) {
            return Ok(None);
        }
        self.ensure_reconciled()?;
        let account_generation = self.accounts.generation()?;
        let requested = explicit_account_id
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let account_id = match version_login {
            Some(VersionLogin::Online {
                account_id: Some(id),
            }) => Some(id.trim().to_string()),
            Some(VersionLogin::Online { account_id: None }) => {
                let selected = self.accounts.list()?.selected_account_id.ok_or_else(|| {
                    CommandError::invalid_argument(
                        "this version requires online login; select a Microsoft account",
                    )
                })?;
                Some(selected)
            }
            Some(VersionLogin::Inherit) if requested.is_none() => {
                self.accounts.list()?.selected_account_id
            }
            _ => requested.map(str::to_string),
        };
        let Some(account_id) = account_id else {
            return Ok(None);
        };
        let summary = self.accounts.find(&account_id)?.ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                format!("no stored account matches {account_id:?}; pick an account again"),
            )
        })?;
        if summary.needs_reauth {
            return Err(CommandError::new(
                ErrorCode::NeedsReauth,
                format!(
                    "account {} needs to be authorized again before it can launch",
                    summary.player_name
                ),
            ));
        }
        if let Some(cached) = self.fresh_cached(&account_id) {
            self.accounts.expect_generation(account_generation)?;
            return Ok(Some(cached));
        }
        // Single-flight: the winner refreshes and publishes the rotated
        // credential; a waiter re-reads the cache first and must not refresh
        // the old token a second time.
        let gate = {
            let mut gates = self.refreshes.lock().unwrap();
            Arc::clone(gates.entry(account_id.clone()).or_default())
        };
        let _guard = gate.lock().await;
        if let Some(cached) = self.fresh_cached(&account_id) {
            self.accounts.expect_generation(account_generation)?;
            return Ok(Some(cached));
        }
        let refresh_token = self.credentials.load(&account_id).map_err(|error| {
            CommandError::new(
                error.code,
                format!(
                    "cannot read the stored credential for {}: {}",
                    summary.player_name, error.message
                ),
            )
        })?;
        let client_id = match self.settings.resolve_client_id(None) {
            Ok(id) => id,
            Err(error) => return Err(error),
        };
        let generation = self.generation.load(Ordering::SeqCst);
        let outcome = match self.flow.refresh(&refresh_token, &client_id).await {
            Ok(outcome) => outcome,
            Err(error) => {
                if error.code == ErrorCode::NeedsReauth {
                    let _ = self.accounts.mark_needs_reauth(&account_id, true);
                }
                return Err(error);
            }
        };
        if self.generation.load(Ordering::SeqCst) != generation {
            return Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "account {account_id} was removed while its credential was refreshing; pick an account again"
                ),
            ));
        }
        let summary = outcome.identity.summary();
        if let Err(error) = self.accounts.upsert_credential(
            account_generation,
            &summary,
            true,
            || self.credentials.save(&account_id, &outcome.refresh_token),
            || self.credentials.remove(&account_id).map(|_| ()),
        ) {
            *self.reconciled.lock().unwrap() = false;
            return Err(CommandError::new(
                error.code,
                format!(
                    "cannot record the account after refreshing it: {}",
                    error.message
                ),
            ));
        }
        let identity = LaunchIdentity::from_outcome(&outcome.identity);
        self.cache.lock().unwrap().insert(
            account_id,
            CachedToken {
                expires_at: outcome.identity.expires_at,
                identity: identity.clone(),
            },
        );
        Ok(Some(identity))
    }

    fn fresh_cached(&self, account_id: &str) -> Option<LaunchIdentity> {
        let now = std::time::Instant::now();
        let cache = self.cache.lock().unwrap();
        let cached = cache.get(account_id)?;
        if cached
            .expires_at
            .checked_sub(std::time::Duration::from_secs(60))
            .is_some_and(|refresh_at| refresh_at > now)
        {
            Some(cached.identity.clone())
        } else {
            None
        }
    }
}

fn next_attempt_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("auth-{nanos}-{counter}")
}

fn unknown_attempt(attempt_id: &str) -> CommandError {
    CommandError::new(
        ErrorCode::InvalidArgument,
        format!("unknown authorization attempt: {attempt_id}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(uuid: &str) -> MinecraftIdentity {
        MinecraftIdentity {
            account_id: format!("msa-{uuid}"),
            player_name: "Player".to_string(),
            player_uuid: uuid.to_string(),
            access_token: "token".to_string(),
            xuid: None,
            client_id: "client".to_string(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(3_600),
        }
    }

    #[test]
    fn launch_identities_carry_no_refresh_token_and_redact_debug() {
        let identity = LaunchIdentity::from_outcome(&identity("u1"));
        assert_eq!(identity.player_name, "Player");
        assert_eq!(identity.access_token, "token");
        assert_eq!(identity.client_id, "client");
        let rendered = format!("{identity:?}");
        assert!(!rendered.contains("token\""), "{rendered}");
        assert!(rendered.contains("<redacted>"), "{rendered}");
    }

    #[test]
    fn the_refresh_margin_uses_a_monotonic_deadline() {
        let now = std::time::Instant::now();
        let fresh = CachedToken {
            expires_at: now + std::time::Duration::from_secs(61),
            identity: LaunchIdentity::from_outcome(&identity("u1")),
        };
        assert!(fresh
            .expires_at
            .checked_sub(std::time::Duration::from_secs(60))
            .is_some_and(|refresh_at| refresh_at > now));
        let stale = CachedToken {
            expires_at: now + std::time::Duration::from_secs(59),
            identity: LaunchIdentity::from_outcome(&identity("u2")),
        };
        assert!(!stale
            .expires_at
            .checked_sub(std::time::Duration::from_secs(60))
            .is_some_and(|refresh_at| refresh_at > now));
    }
}
