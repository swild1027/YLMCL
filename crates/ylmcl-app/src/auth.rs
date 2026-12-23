//! Microsoft account authorization: device code -> Xbox Live -> XSTS ->
//! Minecraft Services -> profile.
//!
//! ARCH-BOUNDARY(app/auth): owns the network conversation and the short-lived
//! tokens. It does not decide which account launches and it never writes the
//! credential store by itself; the caller (the application service) owns the
//! account index, the protected credential and cancellation.
//!
//! Only the device-code public-client flow is implemented, matching the old C#
//! launcher and M2-0: consumers devicecode/token endpoints, scope
//! "XboxLive.signin offline_access". There is no client secret and no browser
//! callback in this build.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use ylmcl_contract::{CommandError, ErrorCode};

/// The application id the old launcher shipped. It is a public identifier, not
/// a secret; an environment override exists for development and tests.
pub(crate) const BUILTIN_CLIENT_ID: &str = "c3801878-ea67-45e9-8c07-0cfecf381042";

/// Environment override for the public client id (same name the old launcher
/// used).
pub(crate) const CLIENT_ID_ENV: &str = "YLMCL_MS_CLIENT_ID";

pub(crate) const AUTH_SCOPE: &str = "XboxLive.signin offline_access";

/// Endpoint set. Production values are the defaults; tests point these at a
/// local server, so the flow never needs a second implementation.
#[derive(Debug, Clone)]
pub struct AuthSettings {
    pub device_code_url: String,
    pub token_url: String,
    pub xbl_url: String,
    pub xsts_url: String,
    pub mc_login_url: String,
    pub mc_entitlements_url: String,
    pub mc_profile_url: String,
    /// Public client id configured for this build; resolved before the flow.
    pub client_id: Option<String>,
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self {
            device_code_url: "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode"
                .to_string(),
            token_url: "https://login.microsoftonline.com/consumers/oauth2/v2.0/token".to_string(),
            xbl_url: "https://user.auth.xboxlive.com/user/authenticate".to_string(),
            xsts_url: "https://xsts.auth.xboxlive.com/xsts/authorize".to_string(),
            mc_login_url: "https://api.minecraftservices.com/authentication/login_with_xbox"
                .to_string(),
            mc_entitlements_url: "https://api.minecraftservices.com/entitlements/mcstore"
                .to_string(),
            mc_profile_url: "https://api.minecraftservices.com/minecraft/profile".to_string(),
            client_id: None,
        }
    }
}

impl AuthSettings {
    /// Explicit setting, then the environment override, then the built-in id.
    pub(crate) fn resolve_client_id(&self, explicit: Option<&str>) -> Result<String, CommandError> {
        for candidate in [
            explicit.map(str::trim),
            self.client_id.as_deref().map(str::trim),
            std::env::var(CLIENT_ID_ENV).ok().as_deref().map(str::trim),
            Some(BUILTIN_CLIENT_ID),
        ]
        .into_iter()
        .flatten()
        {
            if !candidate.is_empty() {
                return Ok(candidate.to_string());
            }
        }
        Err(CommandError::new(
            ErrorCode::AuthNotConfigured,
            "no Microsoft client id is configured: set one in the service config, or export YLMCL_MS_CLIENT_ID",
        ))
    }
}

/// What the UI may show while the user authorizes. The device code itself is
/// deliberately not part of this struct's public surface beyond the field
/// needed for polling; it never leaves the backend process.
#[derive(Clone)]
pub(crate) struct DeviceCodeStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub interval_seconds: u64,
    pub expires_in_seconds: u64,
}

impl std::fmt::Debug for DeviceCodeStart {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceCodeStart")
            .field("device_code", &"<redacted>")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("interval_seconds", &self.interval_seconds)
            .field("expires_in_seconds", &self.expires_in_seconds)
            .finish()
    }
}

/// One successfully authorized account, short-lived: the Minecraft access token
/// is used only to build launch arguments.
#[derive(Clone)]
pub(crate) struct AuthOutcome {
    pub identity: MinecraftIdentity,
    /// Rotated refresh credential; the caller persists it before replacing the
    /// old record.
    pub refresh_token: String,
}

impl std::fmt::Debug for AuthOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthOutcome")
            .field("identity", &self.identity)
            .field("refresh_token", &"<redacted>")
            .finish()
    }
}

#[derive(Clone)]
pub(crate) struct MinecraftIdentity {
    pub account_id: String,
    pub player_name: String,
    pub player_uuid: String,
    pub access_token: String,
    pub xuid: Option<String>,
    pub client_id: String,
    pub expires_at: Instant,
}

impl std::fmt::Debug for MinecraftIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MinecraftIdentity")
            .field("account_id", &self.account_id)
            .field("player_name", &self.player_name)
            .field("player_uuid", &self.player_uuid)
            .field("access_token", &"<redacted>")
            .field("xuid", &self.xuid)
            .field("client_id", &self.client_id)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl MinecraftIdentity {
    pub(crate) fn summary(&self) -> ylmcl_contract::AccountSummary {
        ylmcl_contract::AccountSummary {
            account_id: self.account_id.clone(),
            player_name: self.player_name.clone(),
            player_uuid: self.player_uuid.clone(),
            needs_reauth: false,
        }
    }
}

/// The device-code flow over the shared HTTP client.
pub(crate) struct AuthFlow {
    client: reqwest::Client,
    settings: AuthSettings,
}

impl AuthFlow {
    pub(crate) fn new(client: reqwest::Client, settings: AuthSettings) -> Self {
        Self { client, settings }
    }

    /// Ask Microsoft for a device code. A rejected registration is reported as
    /// AuthNotConfigured, not as a generic network failure.
    pub(crate) async fn start_device_code(
        &self,
        client_id: &str,
    ) -> Result<DeviceCodeStart, CommandError> {
        let response = self
            .client
            .post(&self.settings.device_code_url)
            .form(&[("client_id", client_id), ("scope", AUTH_SCOPE)])
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        let body: Value = read_json_response(response).await.map_err(|error| {
            network_failure(format!("device code response is not JSON: {error}"))
        })?;
        if !status.is_success() {
            let error = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown_error");
            let description = body
                .get("error_description")
                .and_then(Value::as_str)
                .unwrap_or("");
            let code = match error {
                "invalid_client" | "unauthorized_client" => ErrorCode::AuthNotConfigured,
                _ => ErrorCode::NetworkFailed,
            };
            return Err(CommandError::new(
                code,
                format!(
                    "Microsoft rejected the device code request: {error} (HTTP {status}){}{}",
                    if description.is_empty() { "" } else { ": " },
                    description
                ),
            ));
        }
        let user_code = text(&body, "user_code")?;
        let device_code = text(&body, "device_code")?;
        let verification_uri = device_page(body.get("verification_uri").and_then(Value::as_str))?;
        let interval_seconds = body
            .get("interval")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1);
        let expires_in_seconds = body
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(900)
            .max(60);
        Ok(DeviceCodeStart {
            device_code,
            user_code,
            verification_uri,
            interval_seconds,
            expires_in_seconds,
        })
    }

    /// Poll the token endpoint until the user finishes, then run the whole
    /// Xbox/Minecraft chain. Cancellation is cooperative: the caller flips the
    /// flag and this loop returns Cancelled without any further network call.
    pub(crate) async fn wait_for_account(
        &self,
        start: &DeviceCodeStart,
        client_id: &str,
        cancelled: &AtomicBool,
        on_verifying: impl Fn(),
    ) -> Result<AuthOutcome, CommandError> {
        let deadline = Instant::now()
            .checked_add(Duration::from_secs(start.expires_in_seconds))
            .ok_or_else(|| network_failure("invalid device code lifetime"))?;
        let mut interval = Duration::from_secs(start.interval_seconds);
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Err(cancelled_error());
            }
            if Instant::now() >= deadline {
                return Err(CommandError::new(
                    ErrorCode::AuthExpired,
                    "the device code expired before the account was authorized; start a new attempt",
                ));
            }
            tokio::time::sleep(interval.min(deadline.saturating_duration_since(Instant::now())))
                .await;
            if Instant::now() >= deadline {
                continue;
            }
            if cancelled.load(Ordering::SeqCst) {
                return Err(cancelled_error());
            }
            let response = self
                .client
                .post(&self.settings.token_url)
                .form(&[
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ("client_id", client_id),
                    ("device_code", start.device_code.as_str()),
                ])
                .send()
                .await
                .map_err(network_failure)?;
            let status = response.status();
            let body: Value = read_json_response(response)
                .await
                .map_err(|error| network_failure(format!("token response is not JSON: {error}")))?;
            if status.is_success() {
                let ms_token = body
                    .get("access_token")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        CommandError::new(
                            ErrorCode::NetworkFailed,
                            "the Microsoft token response carried no access_token",
                        )
                    })?;
                let refresh_token = body
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        CommandError::new(
                            ErrorCode::AuthRejected,
                            "Microsoft returned no refresh_token; the application must allow the public client flow with offline_access, otherwise the account cannot be remembered",
                        )
                    })?
                    .to_string();
                on_verifying();
                return self.chain(ms_token, refresh_token, client_id).await;
            }
            let error = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown_error");
            match error {
                "authorization_pending" => continue,
                "slow_down" => {
                    interval = interval.saturating_add(Duration::from_secs(5));
                    continue;
                }
                "expired_token" => {
                    return Err(CommandError::new(
                        ErrorCode::AuthExpired,
                        "the device code expired before the account was authorized; start a new attempt",
                    ))
                }
                "access_denied" => {
                    return Err(CommandError::new(
                        ErrorCode::AuthRejected,
                        "the Microsoft account (or its consent prompt) was declined",
                    ))
                }
                "invalid_grant" => {
                    return Err(CommandError::new(
                        ErrorCode::NeedsReauth,
                        "Microsoft rejected the authorization grant; authorize the account again",
                    ))
                }
                _ => {
                    return Err(CommandError::new(
                        ErrorCode::NetworkFailed,
                        format!("Microsoft token polling failed: {error} (HTTP {status})"),
                    ))
                }
            }
        }
    }

    /// Exchange a stored refresh credential. Returns the rotated refresh token
    /// so the caller can persist it before the old one is dropped.
    pub(crate) async fn refresh(
        &self,
        refresh_token: &str,
        client_id: &str,
    ) -> Result<AuthOutcome, CommandError> {
        let response = self
            .client
            .post(&self.settings.token_url)
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", client_id),
                ("refresh_token", refresh_token),
                ("scope", AUTH_SCOPE),
            ])
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        let body: Value = read_json_response(response)
            .await
            .map_err(|error| network_failure(format!("refresh response is not JSON: {error}")))?;
        if !status.is_success() {
            let error = body
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown_error");
            let code = match error {
                "invalid_grant" | "interaction_required" | "consent_required" => {
                    ErrorCode::NeedsReauth
                }
                "invalid_client" | "unauthorized_client" => ErrorCode::AuthNotConfigured,
                _ => ErrorCode::NetworkFailed,
            };
            return Err(CommandError::new(
                code,
                format!("Microsoft refresh failed: {error} (HTTP {status})"),
            ));
        }
        let ms_token = body
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::NetworkFailed,
                    "the Microsoft refresh response carried no access_token",
                )
            })?;
        let rotated = body
            .get("refresh_token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| refresh_token.to_string());
        self.chain(ms_token, rotated, client_id).await
    }

    async fn chain(
        &self,
        ms_token: &str,
        refresh_token: String,
        client_id: &str,
    ) -> Result<AuthOutcome, CommandError> {
        let xbl = self.xbox_user_token(ms_token).await?;
        let (xsts_token, xuid) = self.xsts_token(&xbl).await?;
        let mc = self.minecraft_login(&xsts_token, &xbl.uhs).await?;
        self.require_entitlement(&mc.access_token).await?;
        let profile = self.profile(&mc.access_token).await?;
        let expires_at = Instant::now()
            .checked_add(Duration::from_secs(mc.expires_in_seconds.max(60)))
            .ok_or_else(|| {
                network_failure("Minecraft session expiry is outside the supported range")
            })?;
        Ok(AuthOutcome {
            identity: MinecraftIdentity {
                account_id: account_id_for(&profile.uuid),
                player_name: profile.name,
                player_uuid: profile.uuid,
                access_token: mc.access_token,
                xuid,
                client_id: client_id.to_string(),
                expires_at,
            },
            refresh_token,
        })
    }

    async fn xbox_user_token(&self, ms_token: &str) -> Result<XboxUserToken, CommandError> {
        let body = json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={ms_token}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        });
        let response = self
            .client
            .post(&self.settings.xbl_url)
            .json(&body)
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        let value: Value = read_json_response(response).await.map_err(|error| {
            network_failure(format!("Xbox user token response is not JSON: {error}"))
        })?;
        if !status.is_success() {
            return Err(CommandError::new(
                auth_error_code(status.as_u16()),
                format!("Xbox Live refused the Microsoft token (HTTP {status})"),
            ));
        }
        let token = value
            .get("Token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                CommandError::new(ErrorCode::NetworkFailed, "Xbox Live returned no user token")
            })?
            .to_string();
        let uhs = display_claim(&value, "uhs").ok_or_else(|| {
            CommandError::new(
                ErrorCode::NetworkFailed,
                "Xbox Live returned no user hash (uhs)",
            )
        })?;
        Ok(XboxUserToken { token, uhs })
    }

    async fn xsts_token(
        &self,
        xbl: &XboxUserToken,
    ) -> Result<(String, Option<String>), CommandError> {
        let body = json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl.token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        });
        let response = self
            .client
            .post(&self.settings.xsts_url)
            .json(&body)
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        let value: Value = read_json_response(response)
            .await
            .map_err(|error| network_failure(format!("XSTS response is not JSON: {error}")))?;
        if !status.is_success() {
            let xerr = value.get("XErr").and_then(Value::as_u64);
            return Err(xsts_failure(status.as_u16(), xerr));
        }
        let token = value
            .get("Token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| CommandError::new(ErrorCode::NetworkFailed, "XSTS returned no token"))?
            .to_string();
        let xuid = display_claim(&value, "xid");
        Ok((token, xuid))
    }

    async fn minecraft_login(
        &self,
        xsts_token: &str,
        uhs: &str,
    ) -> Result<MinecraftToken, CommandError> {
        let identity = format!("XBL3.0 x={uhs};{xsts_token}");
        let response = self
            .client
            .post(&self.settings.mc_login_url)
            .json(&json!({ "identityToken": identity }))
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        let value: Value = read_json_response(response).await.map_err(|error| {
            network_failure(format!("Minecraft login response is not JSON: {error}"))
        })?;
        if !status.is_success() {
            return Err(CommandError::new(
                auth_error_code(status.as_u16()),
                format!("Minecraft Services refused the Xbox token (HTTP {status})"),
            ));
        }
        let access_token = value
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                CommandError::new(
                    ErrorCode::NetworkFailed,
                    "Minecraft Services returned no access token",
                )
            })?
            .to_string();
        let expires_in_seconds = value
            .get("expires_in")
            .and_then(Value::as_u64)
            .unwrap_or(86_400);
        Ok(MinecraftToken {
            access_token,
            expires_in_seconds,
        })
    }

    async fn require_entitlement(&self, access_token: &str) -> Result<(), CommandError> {
        let response = self
            .client
            .get(&self.settings.mc_entitlements_url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        if !status.is_success() {
            if status.as_u16() == 401 {
                return Err(CommandError::new(
                    ErrorCode::NeedsReauth,
                    "Minecraft Services rejected the session token while checking entitlements",
                ));
            }
            return Err(CommandError::new(
                ErrorCode::NetworkFailed,
                format!("cannot check Minecraft entitlements (HTTP {status})"),
            ));
        }
        let value: Value = read_json_response(response).await.map_err(|error| {
            network_failure(format!("entitlements response is not JSON: {error}"))
        })?;
        let owned = value
            .get("items")
            .and_then(Value::as_array)
            .map(|items| {
                items.iter().any(|item| {
                    matches!(
                        item.get("name").and_then(Value::as_str),
                        Some("product_minecraft") | Some("game_minecraft")
                    )
                })
            })
            .unwrap_or(false);
        if !owned {
            return Err(CommandError::new(
                ErrorCode::NoEntitlement,
                "this Microsoft account owns no Minecraft: Java Edition entitlement",
            ));
        }
        Ok(())
    }

    async fn profile(&self, access_token: &str) -> Result<Profile, CommandError> {
        let response = self
            .client
            .get(&self.settings.mc_profile_url)
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(network_failure)?;
        let status = response.status();
        if status.as_u16() == 404 {
            return Err(CommandError::new(
                ErrorCode::NoEntitlement,
                "this account has no Minecraft: Java Edition profile",
            ));
        }
        if !status.is_success() {
            return Err(CommandError::new(
                auth_error_code(status.as_u16()),
                format!("Minecraft profile request failed (HTTP {status})"),
            ));
        }
        let value: Value = read_json_response(response)
            .await
            .map_err(|error| network_failure(format!("profile response is not JSON: {error}")))?;
        let uuid = text(&value, "id")?;
        let name = text(&value, "name")?;
        Ok(Profile { uuid, name })
    }
}

struct XboxUserToken {
    token: String,
    uhs: String,
}

struct MinecraftToken {
    access_token: String,
    expires_in_seconds: u64,
}

struct Profile {
    uuid: String,
    name: String,
}

fn display_claim(value: &Value, key: &str) -> Option<String> {
    value
        .get("DisplayClaims")
        .and_then(|claims| claims.get("xui"))
        .and_then(Value::as_array)
        .and_then(|users| users.first())
        .and_then(|user| user.get(key))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn auth_error_code(status: u16) -> ErrorCode {
    match status {
        401 | 403 => ErrorCode::NeedsReauth,
        429 => ErrorCode::NetworkFailed,
        _ => ErrorCode::NetworkFailed,
    }
}

fn xsts_failure(status: u16, xerr: Option<u64>) -> CommandError {
    let reason = match xerr {
        Some(2_148_916_233) => "this Microsoft account has no Xbox profile",
        Some(2_148_916_235) => "Xbox Live is not available in this account's region",
        Some(2_148_916_238) => "this account is a child account; an adult must allow it",
        Some(2_148_916_239) => "this account must accept the Xbox terms first",
        _ => "Xbox Live refused the account",
    };
    let code = ErrorCode::XboxRestricted;
    CommandError::new(
        code,
        match xerr {
            Some(xerr) => format!("{reason} (XErr {xerr}, HTTP {status})"),
            None => format!("{reason} (HTTP {status})"),
        },
    )
}

// Only the device authorization browser handoff may use this URL. Never
// hand an arbitrary OS protocol or credentials in a URL to the shell.
fn device_page(value: Option<&str>) -> Result<String, CommandError> {
    let text = value
        .filter(|v| !v.is_empty())
        .unwrap_or("https://microsoft.com/devicelogin");
    let invalid = || network_failure("微软授权页面地址无效，请重新发起登录。");
    let url = reqwest::Url::parse(text).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !matches!(
            url.host_str(),
            Some(
                "microsoft.com"
                    | "www.microsoft.com"
                    | "login.microsoftonline.com"
                    | "login.live.com"
            )
        )
    {
        return Err(invalid());
    }
    Ok(url.to_string())
}

fn network_failure(message: impl std::fmt::Display) -> CommandError {
    CommandError::new(ErrorCode::NetworkFailed, message.to_string())
}

fn cancelled_error() -> CommandError {
    CommandError::new(
        ErrorCode::Cancelled,
        "the authorization attempt was cancelled",
    )
}

fn text(value: &Value, key: &str) -> Result<String, CommandError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            CommandError::new(
                ErrorCode::NetworkFailed,
                format!("the response carried no {key}"),
            )
        })
}

fn account_id_for(uuid: &str) -> String {
    let cleaned: String = uuid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        "msa-unknown".to_string()
    } else {
        format!("msa-{cleaned}")
    }
}

const MAX_AUTH_RESPONSE_BYTES: usize = 256 * 1024;

async fn read_json_response(mut response: reqwest::Response) -> Result<Value, CommandError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_AUTH_RESPONSE_BYTES as u64)
    {
        return Err(network_failure(format!(
            "authentication response exceeds the {MAX_AUTH_RESPONSE_BYTES}-byte limit"
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_failure)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_AUTH_RESPONSE_BYTES {
            return Err(network_failure(format!(
                "authentication response exceeds the {MAX_AUTH_RESPONSE_BYTES}-byte limit"
            )));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| network_failure(format!("authentication response is not JSON: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_pages_only_open_known_https_sign_in_sites() {
        assert_eq!(
            device_page(None).unwrap(),
            "https://microsoft.com/devicelogin"
        );
        assert!(device_page(Some("https://www.microsoft.com/link")).is_ok());
        for uri in [
            "file:///tmp/example",
            "https://example.invalid",
            "http://microsoft.com",
            "https://user@microsoft.com/",
            "https://microsoft.com:4040/",
        ] {
            assert!(device_page(Some(uri)).is_err());
        }
    }

    #[test]
    fn account_ids_are_derived_from_the_java_uuid() {
        assert_eq!(
            account_id_for("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            "msa-069a79f444e94726a5befca90e38aaf5"
        );
        assert_eq!(account_id_for("-"), "msa-unknown");
    }

    #[test]
    fn client_id_resolution_prefers_the_explicit_value() {
        let settings = AuthSettings {
            client_id: Some("cfg-id".to_string()),
            ..AuthSettings::default()
        };
        assert_eq!(
            settings.resolve_client_id(Some("explicit")).unwrap(),
            "explicit"
        );
        assert_eq!(settings.resolve_client_id(None).unwrap(), "cfg-id");
    }

    #[test]
    fn xsts_errors_are_classified_as_xbox_restricted() {
        let error = xsts_failure(401, Some(2_148_916_233));
        assert_eq!(error.code, ErrorCode::XboxRestricted);
        assert!(
            error.message.contains("no Xbox profile"),
            "{}",
            error.message
        );
    }

    #[test]
    fn display_claims_read_the_first_user() {
        let value = json!({"DisplayClaims":{"xui":[{"uhs":"u","xid":"123"}]}});
        assert_eq!(display_claim(&value, "uhs").as_deref(), Some("u"));
        assert_eq!(display_claim(&value, "xid").as_deref(), Some("123"));
        assert!(display_claim(&value, "missing").is_none());
    }

    #[test]
    fn auth_debug_output_redacts_every_token() {
        let start = DeviceCodeStart {
            device_code: "DEVICE-SECRET".to_string(),
            user_code: "ABCD-EFGH".to_string(),
            verification_uri: "https://www.microsoft.com/link".to_string(),
            interval_seconds: 5,
            expires_in_seconds: 900,
        };
        let identity = MinecraftIdentity {
            account_id: "msa-1".to_string(),
            player_name: "Player".to_string(),
            player_uuid: "uuid".to_string(),
            access_token: "ACCESS-SECRET".to_string(),
            xuid: Some("123".to_string()),
            client_id: "client".to_string(),
            expires_at: Instant::now(),
        };
        let outcome = AuthOutcome {
            identity,
            refresh_token: "REFRESH-SECRET".to_string(),
        };
        let rendered = format!("{start:?} {outcome:?}");
        assert!(!rendered.contains("DEVICE-SECRET"), "{rendered}");
        assert!(!rendered.contains("ACCESS-SECRET"), "{rendered}");
        assert!(!rendered.contains("REFRESH-SECRET"), "{rendered}");
        assert!(rendered.contains("ABCD-EFGH"), "{rendered}");
    }
}
