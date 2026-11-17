use crate::{instances, java, AppService};
use std::path::PathBuf;
use ylmcl_contract::{CommandError, InstanceJavaStatus, JavaRuntime, JavaSelection};
use ylmcl_core::{resolve_java_requirement, LaunchPaths};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LaunchJavaMode {
    Check,
    Download,
    ReplaceMissing,
    Force,
}

fn status(
    instance: &instances::LoadedInstance,
    runtimes: &[JavaRuntime],
) -> Result<InstanceJavaStatus, CommandError> {
    let configured_path = instance
        .document
        .settings
        .java
        .path()
        .map(std::path::Path::to_path_buf);
    let configured_key = configured_path.as_deref().map(java::key);
    let game_dir = instance.game_dir();
    let mut paths = LaunchPaths::new(&game_dir, &game_dir);
    if instance.preserves_existing_layout() {
        paths = paths.with_local_writable_dir(&game_dir);
    }
    let requirement = instance
        .runtime_version()
        .ok()
        .and_then(|folder| resolve_java_requirement(&paths, &folder).ok());
    let (recommended_major, mut compatible_majors) = match requirement {
        Some((major, compatible)) => (Some(major), compatible),
        None => (None, Vec::new()),
    };
    let runtime = if let Some(path) = configured_key {
        runtimes
            .iter()
            .find(|r| r.available && path == java::key(&r.path))
    } else if let Some(major) = recommended_major {
        runtimes
            .iter()
            .filter(|r| java::matches(r, major, &compatible_majors, false))
            .min_by_key(|r| (r.major != Some(major), std::cmp::Reverse(r.major)))
    } else {
        None
    }
    .cloned();
    if compatible_majors.is_empty() {
        compatible_majors.extend(recommended_major);
    }
    Ok(InstanceJavaStatus {
        instance_id: instance.id().into(),
        recommended_major,
        compatible_majors,
        configured_path,
        runtime,
    })
}

impl AppService {
    pub async fn instance_java_statuses(
        &self,
        instance_id: Option<String>,
    ) -> Result<Vec<InstanceJavaStatus>, CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let registry = instances::load_registry(&data)?;
            let runtimes = java::current_runtimes(&data)?;
            registry
                .instances
                .iter()
                .filter(|instance| instance_id.as_deref().is_none_or(|id| id == instance.id()))
                .map(|instance| status(instance, &runtimes))
                .collect()
        })
        .await
        .map_err(java::error)?
    }

    pub async fn set_instance_java(
        &self,
        instance_id: String,
        path: Option<PathBuf>,
    ) -> Result<(), CommandError> {
        let data = self.require_data_dir()?.to_path_buf();
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            let path = path
                .map(|path| {
                    let runtime = java::known_runtime(&data, &path)?;
                    if !runtime.available || !runtime.path.is_file() {
                        return Err(CommandError::invalid_argument(
                            "此 Java 已不可用，请重新扫描。",
                        ));
                    }
                    Ok(runtime.path)
                })
                .transpose()?;
            service.change_version_settings(&instance_id, |settings| {
                settings.java =
                    path.map_or(JavaSelection::Auto, |path| JavaSelection::Path { path });
            })?;
            Ok(())
        })
        .await
        .map_err(java::error)?
    }
}
