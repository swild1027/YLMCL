//! The Microsoft account use case: one in-flight device-code attempt, the
//! account index, the protected credential and the on-demand refresh.
//!
//! ARCH-BOUNDARY(app/auth_service): this is the only place that decides when a
//! credential is saved, when an account is marked signed-out and which identity
//! a launch uses. The network conversation lives in `auth`, the secret bytes in
//! `credentials`, the summaries in `accounts`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use ylmcl_contract::{
    AccountSummary, AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthState,
    CommandError, ErrorCode, LittleSkinLogin, LittleSkinProfile, SelectLittleSkinProfileRequest,
    StartLittleSkinRequest, VersionLogin,
};

use crate::accounts::AccountsStore;
use crate::auth::{AuthFlow, AuthSettings, MinecraftIdentity};
use crate::credentials::CredentialStore;
use crate::littleskin::{LittleSkin, Session, ACCOUNT_PREFIX};

/// The identity facts one launch needs. No refresh credential.
#[derive(Clone)]
pub(crate) struct LaunchIdentity {
    pub player_name: String,
    pub player_uuid: String,
    pub access_token: Option<String>,
    pub client_id: String,
    pub xuid: Option<String>,
    pub injector: Option<std::path::PathBuf>,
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
            access_token: Some(identity.access_token.clone()),
            client_id: identity.client_id.clone(),
            xuid: identity.xuid.clone(),
            injector: None,
        }
    }
}

struct AttemptState {
    id: String,
    snapshot: Mutex<AuthAttemptSnapshot>,
    cancel: AtomicBool,
}

struct CachedToken {
    expires_at: std::time::Instant,
    identity: LaunchIdentity,
}

// The ticket is reserved *before* the first await. Only the latest request
// may install a poller, expose a profile chooser or publish credentials.
// Never hold the gate over a network wait.
struct SignIn<T> {
    latest: Option<String>,
    current: Option<T>,
    closed: bool,
}

impl<T> Default for SignIn<T> {
    fn default() -> Self {
        Self {
            latest: None,
            current: None,
            closed: false,
        }
    }
}
impl<T> SignIn<T> {
    fn begin(&mut self) -> Result<String, CommandError> {
        if self.closed {
            return Err(CommandError::new(ErrorCode::Cancelled, "启动器正在退出。"));
        }
        let id = next_attempt_id();
        self.latest = Some(id.clone());
        Ok(id)
    }

    fn check(&self, id: &str) -> Result<(), CommandError> {
        if self.closed || self.latest.as_deref() != Some(id) {
            Err(CommandError::new(
                ErrorCode::Cancelled,
                "这次登录已取消或已被新的登录替代。",
            ))
        } else {
            Ok(())
        }
    }
}

struct ProfileChoice {
    generation: u64,
    expires_at: std::time::Instant,
    login: crate::littleskin::Login,
}

/// Owns the account list and launch identity resolution for both providers.
pub(crate) struct OnlineAccounts {
    flow: AuthFlow,
    settings: AuthSettings,
    accounts: AccountsStore,
    credentials: CredentialStore,
    skin_data_dir: Option<PathBuf>,
    littleskin: LittleSkin,
    profile_choice: Mutex<SignIn<ProfileChoice>>,
    attempt: Mutex<SignIn<Arc<AttemptState>>>,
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

impl OnlineAccounts {
    pub(crate) fn new(
        strict_client: reqwest::Client,
        auth_dir: &Path,
        settings: AuthSettings,
        skin_data_dir: Option<PathBuf>,
    ) -> Self {
        Self {
            flow: AuthFlow::new(strict_client.clone(), settings.clone()),
            settings,
            accounts: AccountsStore::new(auth_dir),
            credentials: CredentialStore::new(auth_dir),
            skin_data_dir,
            littleskin: LittleSkin::new(strict_client, auth_dir),
            profile_choice: Mutex::default(),
            attempt: Mutex::default(),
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
        let attempt_id = {
            let mut gate = self.attempt.lock().unwrap();
            let id = gate.begin()?;
            if let Some(previous) = &gate.current {
                Self::abort(previous, "the previous authorization attempt was replaced");
            }
            id
        };
        let generation = self.generation.load(Ordering::SeqCst);
        let start = self.flow.start_device_code(&client_id).await?;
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
        });
        {
            let mut gate = self.attempt.lock().unwrap();
            gate.check(&state.id)?;
            gate.current = Some(Arc::clone(&state));
        }
        let this = Arc::clone(self);
        let attempt_state = state;
        tokio::spawn(async move {
            let verifying = {
                let attempt_state = Arc::clone(&attempt_state);
                move || {
                    let mut snapshot = attempt_state.snapshot.lock().unwrap();
                    if !snapshot.state.is_terminal() {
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
                    // Cancellation and publication are serialized until the account and
                    // its protected credential have one durable outcome.
                    let gate = this.attempt.lock().unwrap();
                    if gate.check(&attempt_state.id).is_err()
                        || attempt_state.cancel.load(Ordering::SeqCst)
                        || this.generation.load(Ordering::SeqCst) != generation
                    {
                        Self::settle(
                            &attempt_state,
                            AuthState::Cancelled,
                            None,
                            Some(CommandError::new(
                                ErrorCode::Cancelled,
                                "account changes cancelled the authorization attempt",
                            )),
                        );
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
                    Self::settle(
                        &attempt_state,
                        AuthState::Succeeded,
                        Some(summary.clone()),
                        None,
                    );
                    drop(gate);
                    crate::appearance::warm_equipped_skin(this.skin_data_dir.as_deref(), &summary);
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
        let mut snapshot = state.snapshot.lock().unwrap();
        if snapshot.state.is_terminal() {
            return;
        }
        snapshot.state = status;
        snapshot.account = account;
        snapshot.error = error;
    }

    fn abort(attempt: &Arc<AttemptState>, message: &str) {
        attempt.cancel.store(true, Ordering::SeqCst);
        Self::settle(
            attempt,
            AuthState::Cancelled,
            None,
            Some(CommandError::new(ErrorCode::Cancelled, message)),
        );
    }

    pub(crate) fn status(&self, attempt_id: &str) -> Result<AuthAttemptSnapshot, CommandError> {
        let gate = self.attempt.lock().unwrap();
        let attempt = gate
            .current
            .as_ref()
            .filter(|a| a.id == attempt_id)
            .ok_or_else(|| unknown_attempt(attempt_id))?;
        let snapshot = attempt.snapshot.lock().unwrap().clone();
        Ok(snapshot)
    }

    pub(crate) fn cancel(&self, attempt_id: &str) -> Result<AuthAttemptSnapshot, CommandError> {
        let gate = self.attempt.lock().unwrap();
        let attempt = gate
            .current
            .as_ref()
            .filter(|a| a.id == attempt_id)
            .ok_or_else(|| unknown_attempt(attempt_id))?;
        Self::abort(attempt, "the authorization attempt was cancelled");
        let snapshot = attempt.snapshot.lock().unwrap().clone();
        Ok(snapshot)
    }

    /// Hold the current profile identity while assigning an offline appearance.
    /// No credentials or selected-account preferences are involved.
    pub(crate) fn wardrobe_lease(&self) -> Result<ylmcl_storage::FileLease, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.lock()
    }

    pub(crate) fn list(&self) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.list()
    }

    pub(crate) async fn start_littleskin(
        &self,
        request: &StartLittleSkinRequest,
    ) -> Result<LittleSkinLogin, CommandError> {
        self.ensure_reconciled()?;
        let generation = self.accounts.generation()?;
        let attempt_id = {
            let mut gate = self.profile_choice.lock().unwrap();
            let id = gate.begin()?;
            gate.current.take();
            id
        };
        let login = self.littleskin.authenticate(request).await?;
        self.profile_choice.lock().unwrap().check(&attempt_id)?;
        if let Some(profile) = login.selected_profile {
            return self.complete_littleskin(&attempt_id, generation, profile, &login.session);
        }
        match login.available_profiles.as_slice() {
            [] => Err(CommandError::new(
                ErrorCode::AuthFailed,
                "请先在 LittleSkin 创建游戏角色。",
            )),
            [profile] => {
                let bound = self.littleskin.bind(&login.session, profile).await?;
                self.complete_littleskin(
                    &attempt_id,
                    generation,
                    bound_profile(&bound, profile)?,
                    &bound.session,
                )
            }
            profiles => {
                let result = LittleSkinLogin::ChooseProfile {
                    attempt_id: attempt_id.clone(),
                    profiles: profiles.to_vec(),
                };
                let mut gate = self.profile_choice.lock().unwrap();
                gate.check(&attempt_id)?;
                gate.current = Some(ProfileChoice {
                    generation,
                    expires_at: std::time::Instant::now() + std::time::Duration::from_secs(300),
                    login,
                });
                Ok(result)
            }
        }
    }

    /// Release the unbound login session when this profile chooser is abandoned.
    /// An old chooser cannot clear a newer pending authentication.
    pub(crate) fn abandon_littleskin_profile(&self, attempt_id: &str) {
        let mut pending = self.profile_choice.lock().unwrap();
        if pending.latest.as_deref() == Some(attempt_id) {
            pending.latest = None;
            pending.current.take();
        }
    }

    pub(crate) async fn select_littleskin_profile(
        &self,
        request: &SelectLittleSkinProfileRequest,
    ) -> Result<LittleSkinLogin, CommandError> {
        let choice = {
            let mut pending = self.profile_choice.lock().unwrap();
            pending.check(&request.attempt_id)?;
            pending
                .current
                .take()
                .ok_or_else(|| unknown_attempt(&request.attempt_id))?
        };
        if std::time::Instant::now() >= choice.expires_at {
            return Err(CommandError::new(
                ErrorCode::NeedsReauth,
                "LittleSkin 角色选择已过期，请重新登录。",
            ));
        }
        let profile = choice
            .login
            .available_profiles
            .iter()
            .find(|profile| profile.id == request.profile_id)
            .ok_or_else(|| CommandError::invalid_argument("请选择 LittleSkin 返回的角色。"))?;
        let bound = self.littleskin.bind(&choice.login.session, profile).await?;
        self.complete_littleskin(
            &request.attempt_id,
            choice.generation,
            bound_profile(&bound, profile)?,
            &bound.session,
        )
    }

    fn complete_littleskin(
        &self,
        attempt_id: &str,
        generation: u64,
        profile: LittleSkinProfile,
        session: &Session,
    ) -> Result<LittleSkinLogin, CommandError> {
        let gate = self.profile_choice.lock().unwrap();
        gate.check(attempt_id)?;
        self.save_littleskin(generation, profile, session)
    }

    fn save_littleskin(
        &self,
        generation: u64,
        profile: LittleSkinProfile,
        session: &Session,
    ) -> Result<LittleSkinLogin, CommandError> {
        let uuid = profile.id.replace('-', "").to_ascii_lowercase();
        if uuid.len() != 32
            || !uuid.bytes().all(|byte| byte.is_ascii_hexdigit())
            || profile.name.is_empty()
        {
            return Err(CommandError::new(
                ErrorCode::AuthFailed,
                "LittleSkin 返回的角色信息无效。",
            ));
        }
        let summary = AccountSummary {
            account_id: format!("{ACCOUNT_PREFIX}{uuid}"),
            player_uuid: format!(
                "{}-{}-{}-{}-{}",
                &uuid[..8],
                &uuid[8..12],
                &uuid[12..16],
                &uuid[16..20],
                &uuid[20..]
            ),
            player_name: profile.name,
            needs_reauth: false,
        };
        self.accounts.upsert_credential(
            generation,
            &summary,
            false,
            || self.save_littleskin_session(&summary.account_id, session),
            || self.credentials.remove(&summary.account_id).map(|_| ()),
        )?;
        crate::appearance::warm_equipped_skin(self.skin_data_dir.as_deref(), &summary);
        Ok(LittleSkinLogin::Ready {
            accounts: self.accounts.list()?,
        })
    }

    fn save_littleskin_session(
        &self,
        account_id: &str,
        session: &Session,
    ) -> Result<(), CommandError> {
        let secret = serde_json::to_string(session).map_err(|_| {
            CommandError::new(
                ErrorCode::CredentialStorageFailed,
                "无法编码 LittleSkin 会话。",
            )
        })?;
        self.credentials.save(account_id, &secret)
    }

    pub(crate) fn select(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.select(&request.account_id)?;
        self.accounts.list()
    }

    pub(crate) fn create_offline(&self, name: &str) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.create_offline(name)
    }
    pub(crate) fn clear_selection(&self) -> Result<AccountsResponse, CommandError> {
        self.ensure_reconciled()?;
        self.accounts.clear_selection()?;
        self.accounts.list()
    }

    pub(crate) fn shutdown(&self) {
        {
            let mut gate = self.profile_choice.lock().unwrap();
            gate.closed = true;
            gate.current.take();
        }
        let mut gate = self.attempt.lock().unwrap();
        gate.closed = true;
        if let Some(attempt) = &gate.current {
            Self::abort(
                attempt,
                "launcher shutdown cancelled the authorization attempt",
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
            if request.account_id.starts_with("offline-") {
                Ok(false)
            } else {
                self.credentials.remove(&request.account_id)
            }
        });
        if !matches!(result, Ok(false)) {
            self.cache.lock().unwrap().remove(&request.account_id);
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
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
                        "this version requires online login; select an online account",
                    )
                    .with_problem(ylmcl_contract::CommandProblem::LoginRequired)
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
            .with_problem(ylmcl_contract::CommandProblem::LoginRequired)
        })?;
        if account_id.starts_with("offline-") {
            if matches!(version_login, Some(VersionLogin::Online { .. })) {
                return Err(CommandError::invalid_argument(
                    "此实例要求在线登录，不能使用离线身份。",
                ));
            }
            self.accounts.expect_generation(account_generation)?;
            return Ok(Some(LaunchIdentity {
                player_name: summary.player_name,
                player_uuid: summary.player_uuid,
                access_token: None,
                client_id: String::new(),
                xuid: None,
                injector: None,
            }));
        }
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
        if account_id.starts_with(ACCOUNT_PREFIX) {
            let session = serde_json::from_str(&refresh_token).map_err(|_| {
                CommandError::new(
                    ErrorCode::NeedsReauth,
                    "LittleSkin 会话无法读取，请重新登录。",
                )
            })?;
            let session = match self.littleskin.renew(session).await {
                Ok(session) => session,
                Err(error) => {
                    if error.code == ErrorCode::NeedsReauth {
                        self.accounts.expect_generation(account_generation)?;
                        self.accounts.mark_needs_reauth(&account_id, true)?;
                    }
                    return Err(error);
                }
            };
            self.accounts.upsert_credential(
                account_generation,
                &summary,
                true,
                || self.save_littleskin_session(&account_id, &session),
                || self.credentials.remove(&account_id).map(|_| ()),
            )?;
            let injector = self.littleskin.injector().await?;
            self.accounts.expect_generation(account_generation)?;
            return Ok(Some(LaunchIdentity {
                player_name: summary.player_name,
                player_uuid: summary.player_uuid,
                access_token: Some(session.access_token),
                client_id: String::new(),
                xuid: None,
                injector: Some(injector),
            }));
        }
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

fn bound_profile(
    login: &crate::littleskin::Login,
    expected: &LittleSkinProfile,
) -> Result<LittleSkinProfile, CommandError> {
    login
        .selected_profile
        .as_ref()
        .filter(|profile| profile.id == expected.id)
        .cloned()
        .ok_or_else(|| CommandError::new(ErrorCode::AuthFailed, "LittleSkin 未绑定所选角色。"))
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

#[cfg(test)]
mod sign_in_tests {
    use super::*;

    #[test]
    fn old_or_closed_profile_choosers_cannot_publish_a_session() {
        let dir = tempfile::tempdir().unwrap();
        let svc = OnlineAccounts::new(
            reqwest::Client::new(),
            dir.path(),
            AuthSettings::default(),
            None,
        );
        let start = || svc.profile_choice.lock().unwrap().begin().unwrap();
        let finish = |id: &str| {
            svc.complete_littleskin(
                id,
                0,
                LittleSkinProfile {
                    id: "069a79f444e94726a5befca90e38aaf5".into(),
                    name: "Example".into(),
                },
                &Session {
                    access_token: "synthetic".into(),
                    client_token: "synthetic".into(),
                },
            )
        };
        let old = start();
        let latest = start();
        svc.abandon_littleskin_profile(&old);
        assert!(svc.profile_choice.lock().unwrap().check(&latest).is_ok());
        assert_eq!(finish(&old).unwrap_err().code, ErrorCode::Cancelled);
        svc.abandon_littleskin_profile(&latest);
        assert_eq!(finish(&latest).unwrap_err().code, ErrorCode::Cancelled);
        let last = start();
        svc.shutdown();
        assert_eq!(finish(&last).unwrap_err().code, ErrorCode::Cancelled);
        assert!(svc.list().unwrap().accounts.is_empty());
    }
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

    #[tokio::test]
    async fn named_offline_selection_persists_without_credentials_and_cannot_satisfy_online() {
        let data = tempfile::tempdir().unwrap();
        let make = || {
            crate::AppService::new(crate::AppConfig {
                data_dir: Some(data.path().to_owned()),
                ..Default::default()
            })
            .unwrap()
        };
        let app = make();
        let first = app
            .create_offline_account("Builder_One")
            .unwrap()
            .selected_account_id
            .unwrap();
        let second = app
            .create_offline_account("PlayerTwo")
            .unwrap()
            .selected_account_id
            .unwrap();
        assert!(app.create_offline_account("builder_one").is_err());
        assert!(app.create_offline_account("../bad").is_err());
        let restarted = make();
        let auth = restarted.require_auth().unwrap();
        let saved = restarted.accounts().unwrap();
        assert_eq!(saved.selected_account_id, Some(second.clone()));
        assert!(saved.accounts.iter().all(|a| !a.needs_reauth));
        let who = auth
            .launch_identity(None, Some(&VersionLogin::Inherit))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(who.player_uuid, ylmcl_core::offline_uuid("PlayerTwo"));
        assert!(who.access_token.is_none());
        assert!(auth
            .launch_identity(Some(&first), Some(&VersionLogin::Offline))
            .await
            .unwrap()
            .is_none());
        assert!(auth
            .launch_identity(None, Some(&VersionLogin::Online { account_id: None }))
            .await
            .is_err());
        assert!(auth
            .launch_identity(
                None,
                Some(&VersionLogin::Online {
                    account_id: Some(first.clone())
                })
            )
            .await
            .is_err());
        let left = restarted
            .remove_account(&AccountTargetRequest { account_id: second })
            .unwrap();
        assert_eq!(left.accounts.len(), 1);
        assert_eq!(left.accounts[0].account_id, first);
        assert!(left.selected_account_id.is_none());
    }
    #[test]
    fn launch_identities_carry_no_refresh_token_and_redact_debug() {
        let identity = LaunchIdentity::from_outcome(&identity("u1"));
        assert_eq!(identity.player_name, "Player");
        assert_eq!(identity.access_token.as_deref(), Some("token"));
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
#[cfg(windows)]
#[test]
fn littleskin_role_is_saved_in_the_shared_index_with_only_encrypted_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let service = OnlineAccounts::new(
        reqwest::Client::new(),
        dir.path(),
        AuthSettings::default(),
        None,
    );
    let profile = LittleSkinProfile {
        id: "069a79f444e94726a5befca90e38aaf5".into(),
        name: "SkinPlayer".into(),
    };
    let session = Session {
        access_token: "synthetic-game-token".into(),
        client_token: "synthetic-client-token".into(),
    };
    let LittleSkinLogin::Ready { accounts } =
        service.save_littleskin(0, profile, &session).unwrap()
    else {
        panic!("expected saved role")
    };
    let saved = &accounts.accounts[0];
    assert_eq!(saved.player_uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
    assert_eq!(
        saved.account_id,
        "littleskin-069a79f444e94726a5befca90e38aaf5"
    );
    let credential = dir
        .path()
        .join("credentials")
        .join(format!("{}.json", saved.account_id));
    let encrypted = std::fs::read_to_string(credential).unwrap();
    assert!(encrypted.contains("dpapi:"));
    assert!(!encrypted.contains("synthetic-"));
    let reopened = OnlineAccounts::new(
        reqwest::Client::new(),
        dir.path(),
        AuthSettings::default(),
        None,
    );
    let loaded: Session =
        serde_json::from_str(&reopened.credentials.load(&saved.account_id).unwrap()).unwrap();
    assert_eq!(loaded.access_token, session.access_token);
    assert_eq!(loaded.client_token, session.client_token);
    assert_eq!(reopened.list().unwrap().accounts, accounts.accounts);
}
