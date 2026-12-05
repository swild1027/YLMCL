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

pub(crate) fn allowed_versions(
    policy: &JavaSelection,
    recommended: i32,
    compatible: &[i32],
) -> Result<(i32, Vec<i32>), CommandError> {
    let JavaSelection::Range { min, max } = policy else {
        return Ok((recommended, compatible.to_vec()));
    };
    let mut allowed = std::iter::once(recommended)
        .chain(compatible.iter().copied())
        .filter(|v| (*min..=*max).contains(v));
    let major = allowed.next().ok_or_else(|| CommandError::invalid_argument(format!("配置的 Java 主版本范围 {min}–{max} 与游戏要求 {recommended}（兼容 {compatible:?}）没有交集。")))?;
    Ok((major, allowed.collect()))
}

fn status(
    instance: &instances::LoadedInstance,
    runtimes: &[JavaRuntime],
    defaults: &ylmcl_contract::LaunchDefaults,
) -> Result<InstanceJavaStatus, CommandError> {
    let policy = defaults.effective(&instance.document.settings).java;
    let configured_path = if policy == JavaSelection::Bundled {
        instance.runtime_version().ok().map(|v| {
            instance
                .version_dir(&v)
                .join("runtime")
                .join("bin")
                .join(java::exe())
        })
    } else {
        policy.path().map(std::path::Path::to_path_buf)
    };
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
    let (recommended_major, compatible_majors, policy_issue) = match requirement {
        Some((major, compatible)) => match allowed_versions(&policy, major, &compatible) {
            Ok((m, mut c)) => {
                if !c.contains(&m) {
                    c.insert(0, m);
                }
                (Some(m), c, None)
            }
            Err(e) => (None, vec![], Some(e.message)),
        },
        None => (None, Vec::new(), None),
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
    Ok(InstanceJavaStatus {
        selection: instance.document.settings.java.clone(),
        policy_issue,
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
            let defaults = instances::launch_defaults(&data)?;
            registry
                .instances
                .iter()
                .filter(|instance| instance_id.as_deref().is_none_or(|id| id == instance.id()))
                .map(|instance| status(instance, &runtimes, &defaults))
                .collect()
        })
        .await
        .map_err(java::error)?
    }

    /// A version-settings draft changes only its Java rule. Preserve unrelated
    /// edits (notes, memory, window, etc.) and reject a concurrent Java change.
    pub fn save_instance_java_policy(
        &self,
        instance_id: &str,
        expected: JavaSelection,
        next: JavaSelection,
    ) -> Result<JavaSelection, CommandError> {
        let instance = self.try_change_version_settings(instance_id, |settings| {
            if settings.java != expected {
                return Err(CommandError::invalid_argument(
                    "此实例的 Java 规则已在别处修改，请重新读取再保存。",
                ));
            }
            settings.java = next;
            Ok(())
        })?;
        Ok(instance.document.settings.java)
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

#[cfg(test)]
mod preference_tests {
    use super::*;
    #[test]
    fn range_intersects_game_requirement_without_choosing_unrelated_majors() {
        let range = JavaSelection::Range { min: 18, max: 21 };
        assert_eq!(
            allowed_versions(&range, 17, &[8, 21]).unwrap(),
            (21, vec![])
        );
        assert!(allowed_versions(&range, 17, &[8]).is_err());
        assert_eq!(
            allowed_versions(&range, 21, &[17, 20]).unwrap(),
            (21, vec![20])
        );
    }
}
