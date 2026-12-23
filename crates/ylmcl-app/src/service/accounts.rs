//! Account commands. Only the account service handles credentials.
use crate::{auth_service, AppService};
use std::sync::Arc;
use ylmcl_contract::{
    AccountTargetRequest, AccountsResponse, AuthAttemptSnapshot, AuthAttemptTargetRequest,
    CommandError, ErrorCode, StartAuthRequest,
};

impl AppService {
    pub(crate) fn require_auth(&self) -> Result<&Arc<auth_service::OnlineAccounts>, CommandError> {
        self.auth.as_ref().ok_or_else(|| {
            CommandError::new(
                ErrorCode::InvalidArgument,
                "this service has no data directory; online accounts need one",
            )
        })
    }

    /// Start one device-code authorization. At most one attempt is in flight;
    /// starting another cancels the previous one.
    pub async fn start_auth(
        &self,
        request: StartAuthRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        if self.lifecycle.is_closing() {
            return Err(CommandError::new(
                ErrorCode::Cancelled,
                "launcher is shutting down",
            ));
        }
        let auth = self.require_auth()?;
        let snapshot = auth.start(request.client_id.as_deref()).await?;
        if self.lifecycle.is_closing() {
            let cancelled = auth.cancel(&snapshot.attempt_id)?;
            return Ok(cancelled);
        }
        Ok(snapshot)
    }

    pub fn auth_status(
        &self,
        request: &AuthAttemptTargetRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        self.require_auth()?.status(&request.attempt_id)
    }

    pub fn cancel_auth(
        &self,
        request: &AuthAttemptTargetRequest,
    ) -> Result<AuthAttemptSnapshot, CommandError> {
        self.require_auth()?.cancel(&request.attempt_id)
    }

    pub fn accounts(&self) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.list()
    }

    pub async fn start_littleskin(
        &self,
        request: &ylmcl_contract::StartLittleSkinRequest,
    ) -> Result<ylmcl_contract::LittleSkinLogin, CommandError> {
        self.lifecycle.check_open()?;
        self.require_auth()?.start_littleskin(request).await
    }

    pub fn abandon_littleskin_profile(&self, attempt_id: &str) -> Result<(), CommandError> {
        self.require_auth()?.abandon_littleskin_profile(attempt_id);
        Ok(())
    }

    pub async fn select_littleskin_profile(
        &self,
        request: &ylmcl_contract::SelectLittleSkinProfileRequest,
    ) -> Result<ylmcl_contract::LittleSkinLogin, CommandError> {
        self.lifecycle.check_open()?;
        self.require_auth()?
            .select_littleskin_profile(request)
            .await
    }

    pub fn create_offline_account(&self, name: &str) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.create_offline(name)
    }

    pub fn select_account(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.select(request)
    }

    pub fn remove_account(
        &self,
        request: &AccountTargetRequest,
    ) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.remove(request)
    }

    pub fn clear_account_selection(&self) -> Result<AccountsResponse, CommandError> {
        self.require_auth()?.clear_selection()
    }
}
