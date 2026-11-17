//! Transport only: the shared service owns Java selection and installation.
use std::{path::PathBuf, sync::Arc};
use tauri::State;
use ylmcl_app::AppService;
use ylmcl_contract::{
    CommandError, InstanceJavaStatus, JavaCatalogRequest, JavaDeletePreview, JavaInventory,
    JavaRelease,
};
#[tauri::command]
pub async fn list_java(service: State<'_, Arc<AppService>>) -> Result<JavaInventory, CommandError> {
    service.java_inventory(false).await
}
#[tauri::command]
pub async fn discover_java(
    service: State<'_, Arc<AppService>>,
) -> Result<JavaInventory, CommandError> {
    service.discover_java().await
}
#[tauri::command]
pub async fn scan_java(service: State<'_, Arc<AppService>>) -> Result<JavaInventory, CommandError> {
    service.java_inventory(true).await
}
#[tauri::command]
pub async fn add_java(
    service: State<'_, Arc<AppService>>,
    path: PathBuf,
) -> Result<JavaInventory, CommandError> {
    service.add_java(path).await
}
#[tauri::command]
pub async fn java_delete_preview(
    service: State<'_, Arc<AppService>>,
    path: PathBuf,
) -> Result<JavaDeletePreview, CommandError> {
    service.java_delete_preview(path).await
}
#[tauri::command]
pub async fn delete_java(
    service: State<'_, Arc<AppService>>,
    path: PathBuf,
    confirmed_root: PathBuf,
) -> Result<JavaInventory, CommandError> {
    service.delete_java(path, confirmed_root).await
}
#[tauri::command]
pub async fn open_java_folder(
    service: State<'_, Arc<AppService>>,
    path: PathBuf,
) -> Result<(), CommandError> {
    let path = service.java_executable(path).await?;
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|error| {
        CommandError::invalid_argument(format!("无法打开 Java 所在文件夹：{error}"))
    })
}
#[tauri::command]
pub async fn instance_java_statuses(
    service: State<'_, Arc<AppService>>,
    instance_id: Option<String>,
) -> Result<Vec<InstanceJavaStatus>, CommandError> {
    service.instance_java_statuses(instance_id).await
}
#[tauri::command]
pub async fn set_instance_java(
    service: State<'_, Arc<AppService>>,
    instance_id: String,
    path: Option<PathBuf>,
) -> Result<(), CommandError> {
    service.set_instance_java(instance_id, path).await
}
#[tauri::command]
pub async fn java_catalog(
    service: State<'_, Arc<AppService>>,
    request: JavaCatalogRequest,
) -> Result<Vec<JavaRelease>, CommandError> {
    service.java_catalog(request).await
}
