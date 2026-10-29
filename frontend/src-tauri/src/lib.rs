/// Window controls and user-triggered skin-directory/provider navigation.
/// Game/auth business integration still waits for the separately reviewed v1 contract.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .run(tauri::generate_context!())
}
