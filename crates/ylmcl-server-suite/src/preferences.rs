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
        let mut temp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut temp, self).map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist(dir.join("preferences.json"))
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    fn normalize(&mut self) {
        let legacy = self.legacy_memory_mib.take();
        self.jvm_args
            .get_or_insert_with(|| format!("-Xmx{}M", legacy.unwrap_or(1024)));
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
