use crate::{java, AppService};
use std::path::{Path, PathBuf};
use ylmcl_contract::{CommandError, JavaDeletePreview, JavaInventory};

fn invalid_root() -> CommandError {
    CommandError::invalid_argument("无法确认独立 Java 的安装目录，请通过原安装来源卸载。")
}

fn physical(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 == 0
        }
        #[cfg(not(windows))]
        {
            !metadata.file_type().is_symlink()
        }
    })
}

fn runtime_root(executable: &Path) -> Result<PathBuf, CommandError> {
    let resolved = std::fs::canonicalize(executable).map_err(java::error)?;
    let bin = resolved.parent().ok_or_else(invalid_root)?;
    let root = bin.parent().ok_or_else(invalid_root)?;
    if !root.is_dir()
        || root.parent().is_none()
        || java::key(&resolved) != java::key(&root.join("bin").join(java::exe()))
        || ![resolved.as_path(), bin, root].into_iter().all(physical)
    {
        return Err(invalid_root());
    }
    Ok(root.to_path_buf())
}

fn validate_standalone(root: &Path, executable: &Path) -> Result<(), CommandError> {
    let observation = crate::java_probe::probe(executable).map_err(java::error)?;
    let home = observation.home.as_deref().map(java::key);
    let root_key = java::key(root);
    let legacy_jdk = observation.major == 8 && home.as_ref() == Some(&root_key.join("jre"));
    if home.as_ref() != Some(&root_key) && !legacy_jdk {
        return Err(invalid_root());
    }
    let jvm = if cfg!(windows) {
        [
            "bin/server/jvm.dll",
            "bin/client/jvm.dll",
            "jre/bin/server/jvm.dll",
            "jre/bin/client/jvm.dll",
        ]
    } else {
        [
            "lib/server/libjvm.so",
            "lib/server/libjvm.dylib",
            "jre/lib/amd64/server/libjvm.so",
            "jre/lib/server/libjvm.dylib",
        ]
    };
    let release = root.join("release");
    let legacy = root.join("lib/rt.jar");
    if !(release.is_file() && physical(&release)
        || observation.major == 8 && legacy.is_file() && physical(&legacy))
        || !jvm
            .into_iter()
            .map(|p| root.join(p))
            .any(|p| p.is_file() && physical(&p) && java::key(&p).starts_with(&root_key))
    {
        return Err(invalid_root());
    }
    for entry in std::fs::read_dir(root).map_err(java::error)? {
        let entry = entry.map_err(java::error)?;
        let name = entry.file_name();
        let name = name.to_string_lossy().to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "bin"
                | "conf"
                | "db"
                | "demo"
                | "include"
                | "jmods"
                | "jre"
                | "legal"
                | "lib"
                | "man"
                | "sample"
                | "release"
                | "src.zip"
                | "javafx-src.zip"
                | "copyright"
                | "license"
                | "readme"
                | "assembly_exception"
                | "welcome.html"
        ) && !["license.", "readme.", "thirdparty", "assembly_exception."]
            .iter()
            .any(|prefix| name.starts_with(prefix))
        {
            return Err(invalid_root());
        }
    }
    if root
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("jre"))
        && root.parent().is_some_and(|parent| {
            parent.join("bin").join(java::exe()).is_file() && parent.join("lib/tools.jar").is_file()
        })
    {
        return Err(CommandError::invalid_argument(
            "此 Java 8 运行时属于外层 JDK，请删除该 JDK。",
        ));
    }
    Ok(())
}

fn describe(
    data: &Path,
    runtime: &ylmcl_contract::JavaRuntime,
) -> Result<JavaDeletePreview, CommandError> {
    let root = if let Some(id) = &runtime.managed_id {
        java::root(data).join("runtimes").join(id)
    } else {
        runtime_root(&runtime.path)?
    };
    let key = java::key(&root);
    let mut instances = Vec::new();
    for instance in crate::instances::list(data)?.instances {
        let settings = crate::version_settings::overrides(data, &instance.id)?;
        if crate::java_settings::configured_path(&settings, instance.java.as_ref())
            .is_some_and(|path| java::key(&path).starts_with(&key))
        {
            instances.push(settings.display_name.unwrap_or(instance.name));
        }
    }
    Ok(JavaDeletePreview {
        path: runtime.path.clone(),
        root,
        version: runtime.version.clone(),
        instances,
    })
}

impl AppService {
    pub async fn java_delete_preview(
        &self,
        path: PathBuf,
    ) -> Result<JavaDeletePreview, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let runtime = java::known_runtime(&data, &path)?;
            describe(&data, &runtime)
        })
        .await
        .map_err(java::error)?
    }

    pub async fn delete_java(
        &self,
        path: PathBuf,
        confirmed_root: PathBuf,
    ) -> Result<JavaInventory, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        let managed = tokio::task::spawn_blocking(move || {
            let _inventory = java::lock(&data)?;
            let runtime = java::known_runtime(&data, &path)?;
            let preview = describe(&data, &runtime)?;
            if java::literal_key(&confirmed_root) != java::literal_key(&preview.root) {
                return Err(CommandError::invalid_argument(
                    "Java 安装位置已变化，请重新确认。",
                ));
            }
            if runtime.managed_id.is_some() {
                return Ok(runtime.managed_id);
            }
            let _runtime = java::external_lease(&data, &runtime.path, false)?;
            #[cfg(windows)]
            if crate::java_process::runtime_in_use(&preview.root).map_err(java::error)? {
                return Err(CommandError::invalid_argument(
                    "该 Java 正在运行，请退出相关进程后重试。",
                ));
            }
            #[cfg(windows)]
            if crate::java_windows::uninstall_registered(&preview.root)? {
                if runtime.path.is_file() {
                    return Err(java::error("卸载程序已退出，但 Java 文件仍存在。"));
                }
                return Ok(None);
            }
            validate_standalone(&preview.root, &runtime.path)?;
            if java::literal_key(&runtime_root(&runtime.path)?) != java::literal_key(&preview.root)
            {
                return Err(CommandError::invalid_argument(
                    "Java 安装目录已变化，请重新确认。",
                ));
            }
            std::fs::remove_dir_all(&preview.root).map_err(java::error)?;
            Ok(None)
        })
        .await
        .map_err(java::error)??;
        if let Some(id) = managed {
            self.remove_managed_java_inner(id, true).await?;
        }
        self.java_inventory(false).await
    }

    pub async fn java_executable(&self, path: PathBuf) -> Result<PathBuf, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let runtime = java::known_runtime(&data, &path)?;
            if !runtime.path.is_file() {
                return Err(CommandError::invalid_argument(
                    "Java 文件已不存在，请重新扫描。",
                ));
            }
            Ok(runtime.path)
        })
        .await
        .map_err(java::error)?
    }
}
