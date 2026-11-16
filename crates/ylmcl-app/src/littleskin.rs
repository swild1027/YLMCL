use std::path::{Path, PathBuf};

use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use ylmcl_contract::{CommandError, ErrorCode, LittleSkinProfile, StartLittleSkinRequest};

pub(crate) const API_ROOT: &str = "https://littleskin.cn/api/yggdrasil";
pub(crate) const ACCOUNT_PREFIX: &str = "littleskin-";
const INJECTOR_NAME: &str = "authlib-injector-1.2.8.jar";
const INJECTOR_URL: &str =
    "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar";
const INJECTOR_SHA256: &str = "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session {
    pub access_token: String,
    pub client_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Login {
    #[serde(flatten)]
    pub session: Session,
    pub selected_profile: Option<LittleSkinProfile>,
    #[serde(default)]
    pub available_profiles: Vec<LittleSkinProfile>,
}

pub(crate) struct LittleSkin {
    client: Client,
    tools: PathBuf,
}

impl LittleSkin {
    pub(crate) fn new(client: Client, auth_dir: &Path) -> Self {
        Self {
            client,
            tools: auth_dir.join("tools"),
        }
    }

    async fn post(&self, action: &str, body: &Value) -> Result<Response, CommandError> {
        self.client
            .post(format!("{API_ROOT}/authserver/{action}"))
            .json(body)
            .send()
            .await
            .map_err(|_| CommandError::new(ErrorCode::NetworkFailed, "无法连接 LittleSkin。"))
    }

    pub(crate) async fn authenticate(
        &self,
        request: &StartLittleSkinRequest,
    ) -> Result<Login, CommandError> {
        if request.username.trim().is_empty() || request.password.is_empty() {
            return Err(CommandError::invalid_argument(
                "请输入 LittleSkin 邮箱或角色名和密码。",
            ));
        }
        let response = self
            .post(
                "authenticate",
                &json!({
                    "agent": {"name": "Minecraft", "version": 1},
                    "username": request.username.trim(),
                    "password": request.password,
                }),
            )
            .await?;
        decode(response, ErrorCode::AuthFailed).await
    }

    pub(crate) async fn bind(
        &self,
        session: &Session,
        profile: &LittleSkinProfile,
    ) -> Result<Login, CommandError> {
        let response = self
            .post(
                "refresh",
                &json!({
                    "accessToken": session.access_token,
                    "clientToken": session.client_token,
                    "selectedProfile": profile,
                }),
            )
            .await?;
        decode(response, ErrorCode::NeedsReauth).await
    }

    pub(crate) async fn renew(&self, session: Session) -> Result<Session, CommandError> {
        let body = json!({
            "accessToken": session.access_token,
            "clientToken": session.client_token,
        });
        let response = self.post("validate", &body).await?;
        if response.status().is_success() {
            return Ok(session);
        }
        if matches!(
            response.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            let refreshed: Login =
                decode(self.post("refresh", &body).await?, ErrorCode::NeedsReauth).await?;
            return Ok(refreshed.session);
        }
        Err(status_error(response.status(), ErrorCode::NeedsReauth))
    }

    pub(crate) async fn injector(&self) -> Result<PathBuf, CommandError> {
        let path = self.tools.join(INJECTOR_NAME);
        if tokio::fs::read(&path)
            .await
            .is_ok_and(|bytes| verified(&bytes))
        {
            return Ok(path);
        }
        let bytes = async {
            self.client
                .get(INJECTOR_URL)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
        }
        .await
        .map_err(|_| {
            CommandError::new(ErrorCode::NetworkFailed, "无法下载 LittleSkin 启动组件。")
        })?;
        if !verified(&bytes) {
            return Err(CommandError::new(
                ErrorCode::InstallFailed,
                "LittleSkin 启动组件 SHA-256 校验失败。",
            ));
        }
        ylmcl_storage::write_atomic_blocking(&path, &bytes).map_err(|error| {
            CommandError::new(
                ErrorCode::InstallFailed,
                format!("无法保存 LittleSkin 启动组件：{error}"),
            )
        })?;
        Ok(path)
    }
}

fn verified(bytes: &[u8]) -> bool {
    format!("{:x}", Sha256::digest(bytes)) == INJECTOR_SHA256
}

async fn decode(response: Response, rejected: ErrorCode) -> Result<Login, CommandError> {
    if !response.status().is_success() {
        return Err(status_error(response.status(), rejected));
    }
    let login: Login = response.json().await.map_err(|_| {
        CommandError::new(ErrorCode::AuthFailed, "LittleSkin 返回了无效的登录结果。")
    })?;
    if login.session.access_token.is_empty() || login.session.client_token.is_empty() {
        return Err(CommandError::new(
            ErrorCode::AuthFailed,
            "LittleSkin 未返回有效会话。",
        ));
    }
    Ok(login)
}

fn status_error(status: StatusCode, rejected: ErrorCode) -> CommandError {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => CommandError::new(
            rejected,
            "LittleSkin 拒绝了认证，请核对登录信息或重新登录。",
        ),
        _ => CommandError::new(
            ErrorCode::NetworkFailed,
            format!("LittleSkin 请求失败（HTTP {}）。", status.as_u16()),
        ),
    }
}
