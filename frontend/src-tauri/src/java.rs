//! Transport only: the shared service owns Java selection and installation.
use std::{path::PathBuf, sync::Arc};
use tauri::State;
use ylmcl_app::AppService;
use ylmcl_contract::{CommandError, JavaCatalogRequest, JavaInventory, JavaRelease};
#[tauri::command]
pub async fn list_java(service: State<'_, Arc<AppService>>) -> Result<JavaInventory, CommandError> {
    service.java_inventory(false).await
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
pub async fn forget_java(
    service: State<'_, Arc<AppService>>,
    path: PathBuf,
) -> Result<JavaInventory, CommandError> {
    service.forget_java(path).await
}
#[tauri::command]
pub async fn remove_managed_java(
    service: State<'_, Arc<AppService>>,
    id: String,
) -> Result<(), CommandError> {
    service.remove_managed_java(id).await
}
#[tauri::command]
pub async fn java_catalog(
    service: State<'_, Arc<AppService>>,
    request: JavaCatalogRequest,
) -> Result<Vec<JavaRelease>, CommandError> {
    service.java_catalog(request).await
}
