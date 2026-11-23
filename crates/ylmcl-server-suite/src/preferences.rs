use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Preferences {
    pub java: Option<PathBuf>,
    pub jar: String,
    pub memory_mib: u32,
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
            memory_mib: 1024,
            clients: Vec::new(),
            commands: vec!["list".into(), "save-all".into()],
            order: ["showWorlds", "showBackups", "showMaintenance"]
                .map(String::from)
                .to_vec(),
            show_worlds: true,
            show_backups: true,
            show_maintenance: true,
        }
    }
}
impl Preferences {
    pub fn load(dir: &Path) -> Result<Self, String> {
        match fs::read(dir.join("preferences.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| e.to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
        }
    }
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        if self.order.len() != 3
            || !["showWorlds", "showBackups", "showMaintenance"]
                .iter()
                .all(|k| self.order.iter().any(|v| v == k))
        {
            return Err("概览模块排序无效".into());
        }
        if !(256..=131072).contains(&self.memory_mib) {
            return Err("堆内存应在 256 至 131072 MiB 之间".into());
        }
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
}
