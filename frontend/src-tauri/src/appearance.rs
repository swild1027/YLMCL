use serde_json::Value;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use ylmcl_app::AppService;
use ylmcl_contract::{AppearanceSnapshot, AppearanceTarget, CommandError, UpdateAppearanceRequest};

use crate::instances::with_service;

fn view(service: &AppService, mut snapshot: AppearanceSnapshot) -> Result<Value, CommandError> {
    let legacy = snapshot.png.as_ref().is_some_and(|p| {
        p.len() >= 24
            && u32::from_be_bytes(p[16..20].try_into().unwrap()) / 2
                == u32::from_be_bytes(p[20..24].try_into().unwrap())
    });
    let digest = snapshot
        .png
        .take()
        .map(|png| service.appearance_image_key(&png))
        .transpose()?;
    let mut result = serde_json::json!(snapshot);
    if let Some(digest) = digest {
        result["legacy"] = Value::Bool(legacy);
        result["image_digest"] = Value::String(digest);
    }
    Ok(result)
}

#[tauri::command]
pub async fn get_appearance(
    app: AppHandle,
    target: AppearanceTarget,
    preview: Option<bool>,
) -> Result<Value, CommandError> {
    with_service(app, move |service| {
        view(
            service,
            service.local_appearance(target, preview.unwrap_or(false))?,
        )
    })
    .await
}

#[tauri::command]
pub async fn get_cached_account_skin(
    app: AppHandle,
    account_id: String,
) -> Result<Option<Value>, CommandError> {
    with_service(app, move |service| {
        service
            .cached_equipped_skin(account_id)?
            .map(|snapshot| view(service, snapshot))
            .transpose()
    })
    .await
}

#[tauri::command]
pub async fn get_account_skin(
    service: tauri::State<'_, std::sync::Arc<AppService>>,
    account_id: String,
) -> Result<Value, CommandError> {
    let snapshot = service.equipped_account_skin(account_id).await?;
    let service = service.inner().clone();
    tauri::async_runtime::spawn_blocking(move || view(&service, snapshot))
        .await
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?
}

#[tauri::command]
pub async fn skin_history_retention(app: AppHandle) -> Result<bool, CommandError> {
    with_service(app, AppService::skin_history_retention).await
}

#[tauri::command]
pub async fn set_skin_history_retention(app: AppHandle, enabled: bool) -> Result<(), CommandError> {
    with_service(app, move |service| {
        service.set_skin_history_retention(enabled)
    })
    .await
}

#[tauri::command]
pub async fn open_skin_history(app: AppHandle) -> Result<(), CommandError> {
    let path = with_service(app.clone(), AppService::skin_history_directory).await?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|error| CommandError::invalid_argument(format!("无法打开历史皮肤文件夹：{error}")))
}

#[tauri::command]
pub async fn update_appearance(
    app: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, CommandError> {
    let preview = request.headers().get("x-preview").is_some_and(|v| v == "1");
    let header = request
        .headers()
        .get("x-appearance")
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| CommandError::invalid_argument("missing appearance target"))?;
    let decoded = percent_encoding::percent_decode_str(header)
        .decode_utf8()
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let mut update: UpdateAppearanceRequest = serde_json::from_str(&decoded)
        .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(CommandError::invalid_argument("expected a binary skin"));
    };
    if bytes.len() > 256 * 1024 {
        return Err(CommandError::invalid_argument("skin exceeds 256 KiB"));
    }
    update.png = (!bytes.is_empty()).then(|| bytes.clone());
    with_service(app, move |service| {
        view(service, service.update_local_appearance(update, preview)?)
    })
    .await
}
