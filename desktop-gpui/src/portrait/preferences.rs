//! Native counterpart of the old browser's per-identity preview checkbox.
//! Skin bytes still belong solely to AppService. Updating one identity never
//! overwrites the other identities even if another shell is open.
use std::{fs, io, path::Path};
use ylmcl_contract::AppearanceTarget;
use ylmcl_storage::{FileLease, write_atomic_blocking};
fn read(data: &Path) -> Result<Vec<AppearanceTarget>, String> {
    match fs::read(data.join("native-desktop/preview-skins.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("预览偏好格式无效：{e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}
pub fn enabled(data: &Path, target: &AppearanceTarget) -> Result<bool, String> {
    Ok(read(data)?.contains(target))
}
pub fn set(data: &Path, target: &AppearanceTarget, enabled: bool) -> Result<(), String> {
    let _guard = FileLease::acquire_exclusive(&data.join("native-desktop/preview-skins.lease"))
        .map_err(|e| e.to_string())?;
    let mut modes = read(data)?;
    if modes.contains(target) == enabled {
        return Ok(());
    }
    modes.retain(|v| v != target);
    if enabled {
        modes.push(target.clone());
    }
    write_atomic_blocking(
        data.join("native-desktop/preview-skins.json"),
        &serde_json::to_vec(&modes).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_is_scoped_and_damaged_preferences_are_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        let a = AppearanceTarget::Instance("a".into());
        let b = AppearanceTarget::Account("b".into());
        set(p, &a, true).unwrap();
        set(p, &b, true).unwrap();
        set(p, &a, false).unwrap();
        assert!(!enabled(p, &a).unwrap());
        assert!(enabled(p, &b).unwrap());
        let file = p.join("native-desktop/preview-skins.json");
        fs::write(&file, b"broken").unwrap();
        assert!(set(p, &a, true).is_err());
        assert_eq!(fs::read(file).unwrap(), b"broken");
    }
}
