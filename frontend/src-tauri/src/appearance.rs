use serde_json::Value;
use tauri::AppHandle;
use ylmcl_app::AppService;
use ylmcl_contract::{AppearanceSnapshot, AppearanceTarget, CommandError, UpdateAppearanceRequest};

use crate::instances::with_service;

fn view(service: &AppService, mut snapshot: AppearanceSnapshot) -> Result<Value, CommandError> {
    let digest = snapshot
        .png
        .take()
        .map(|png| service.appearance_image_key(&png))
        .transpose()?;
    let mut result = serde_json::json!(snapshot);
    if let Some(digest) = digest {
        result["image_digest"] = Value::String(digest);
    }
    Ok(result)
}

#[tauri::command]
pub async fn get_appearance(
    app: AppHandle,
    target: AppearanceTarget,
) -> Result<Value, CommandError> {
    with_service(app, move |service| {
        view(service, service.appearance(target)?)
    })
    .await
}

#[tauri::command]
pub async fn update_appearance(
    app: AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, CommandError> {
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
        view(service, service.update_appearance(update)?)
    })
    .await
}
