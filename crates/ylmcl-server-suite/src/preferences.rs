use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const OVERVIEW_ORDER: [&str; 3] = ["showWorlds", "showBackups", "showMaintenance"];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Preferences {
    pub java: Option<PathBuf>,
    pub jar: String,
    #[serde(rename = "memoryMib", skip_serializing)]
    legacy_memory_mib: Option<u32>,
    pub jvm_args: Option<String>,
    // Older managers persisted the placeholder -Xmx1024M even on imported servers.
    pub explicit_heap: bool,
    pub jvm_policy: ylmcl_contract::JvmPolicy,
    pub commands: Vec<String>,
    pub clients: Vec<String>,
    pub order: Vec<String>,
    pub show_worlds: bool,
    pub show_backups: bool,
    pub show_maintenance: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            java: None,
            jar: String::new(),
            legacy_memory_mib: None,
            jvm_args: None,
            explicit_heap: false,
            jvm_policy: Default::default(),
            clients: Vec::new(),
            commands: vec!["list".into(), "save-all".into()],
            order: OVERVIEW_ORDER.map(String::from).to_vec(),
            show_worlds: true,
            show_backups: true,
            show_maintenance: true,
        }
    }
}
impl Preferences {
    /// Resolve the same managed target in the editor and the overview.
    /// A saved managed target with null Java is an explicit automatic choice.
    pub(crate) fn apply_launch(&mut self, launch: Option<crate::modpacks::Launch>) {
        if let Some(launch) = launch {
            if self.jar != crate::modpacks::MANAGED_TARGET && self.java.is_none() {
                self.java = Some(launch.java);
            }
            self.jar = crate::modpacks::MANAGED_TARGET.into();
        }
    }

    pub fn reset_overview(&mut self) {
        self.order = OVERVIEW_ORDER.map(String::from).to_vec();
        self.show_worlds = true;
        self.show_backups = true;
        self.show_maintenance = true;
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let mut preferences: Self = match fs::read(dir.join("preferences.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }?;
        preferences.normalize();
        Ok(preferences)
    }
    pub fn save(&mut self, dir: &Path) -> Result<(), String> {
        self.normalize();
        if self.order.len() != 3
            || !OVERVIEW_ORDER
                .iter()
                .all(|k| self.order.iter().any(|v| v == k))
        {
            return Err("概览模块排序无效".into());
        }
        self.jvm_options()?;
        if self.java.as_ref().is_some_and(|p| !p.is_absolute())
            || !self.jar.is_empty() && !super::inspect::filename(&self.jar)
        {
            return Err("启动路径无效".into());
        }
        if self.commands.len() > 16
            || self
                .commands
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control))
        {
            return Err("最多可保存 16 条单行快捷命令".into());
        }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        ylmcl_storage::write_json_atomic_blocking(dir.join("preferences.json"), self)
            .map_err(|e| e.to_string())
    }
    fn normalize(&mut self) {
        let legacy = self.legacy_memory_mib.take();
        self.jvm_args
            .get_or_insert_with(|| format!("-Xmx{}M", legacy.unwrap_or(1024)));
    }
    /// Legacy profiles eagerly stored the launcher's 1 GiB placeholder. For
    /// a stock Forge script show the file's ceiling until a user edits it.
    pub fn editor_args(&self, root: &Path) -> String {
        let saved = self.jvm_args.as_deref().unwrap_or("-Xmx1024M");
        if !self.explicit_heap
            && saved == "-Xmx1024M"
            && self.jar != crate::modpacks::MANAGED_TARGET
            && !self.jar.to_ascii_lowercase().ends_with(".jar")
        {
            if let Some(loader) =
                crate::modpacks::stock_loader(root).filter(|l| self.jar == l.entry)
            {
                if let Some(max) = crate::duty::heap(&loader.options) {
                    return format!("-Xmx{max}");
                }
            }
        }
        saved.to_owned()
    }
    pub fn jvm_options(&self) -> Result<Vec<String>, String> {
        super::jvm::options(self.jvm_args.as_deref().unwrap_or("-Xmx1024M"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_existing_heap_setting_and_writes_only_new_options() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("preferences.json");
        fs::write(&file, r#"{"memoryMib":3072}"#).unwrap();
        let mut preferences = Preferences::load(dir.path()).unwrap();
        assert_eq!(preferences.jvm_options().unwrap(), ["-Xmx3072M"]);
        preferences.save(dir.path()).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(saved["jvmArgs"], "-Xmx3072M");
        assert!(saved.get("memoryMib").is_none());
    }
}
