//! ARCH-BOUNDARY(app): the M5-2A acquisition boundary.
//!
//! The wire shapes are frozen in `ylmcl-contract`. This module only names the
//! **existing** use cases those shapes reuse, and offers pure validation
//! helpers. It owns no job, no catalog state, no source registry and no
//! persistence. Real queries, per-version component resolution and the
//! one-confirmation install land in M5-2B..2F.
//!
//! Source boundary: a community-source adapter translates service semantics
//! (project/version/file ids, paging, declared hash algorithm, dependencies,
//! environment and category capability). It never becomes the owner of the
//! version graph, the download/cache policy, the install transaction or the
//! job's terminal truth, and it never reorders official authentication.

use ylmcl_contract::{
    AcquisitionTaskKind, AcquisitionTaskRef, CommandError, ErrorCode, InstallTarget,
    InstanceSummary, StartInstallResponse,
};

/// The existing command/use-case names each acquisition kind maps to. This is
/// a fixed mapping, not a registry: adding a category never creates a new
/// task scheduler or a second install path.
pub fn existing_use_cases(kind: AcquisitionTaskKind) -> &'static [&'static str] {
    match kind {
        AcquisitionTaskKind::CreateAndInstall => &["create_instance", "start_install"],
        AcquisitionTaskKind::InstallIntoInstance => &["start_install"],
        AcquisitionTaskKind::ImportModpack => &["import_modpack", "start_instance_install"],
    }
}

/// Wrap the job id the existing `start_install` already returned. Status and
/// terminal truth stay in `JobStatusSnapshot`/the job channel; nothing here
/// starts, polls, cancels or duplicates a job.
pub fn task_ref_from_start_install(
    response: &StartInstallResponse,
    kind: AcquisitionTaskKind,
    dedupe_key: impl Into<String>,
    target: InstallTarget,
) -> Result<AcquisitionTaskRef, CommandError> {
    let task = AcquisitionTaskRef {
        job_id: response.job_id.clone(),
        kind,
        dedupe_key: dedupe_key.into(),
        resume_of: None,
        target,
    };
    task.validate()?;
    Ok(task)
}

/// Re-check the target before a preview is submitted. A deleted or replaced
/// instance, or a target that no longer matches the previewed one, is
/// refused instead of writing into another instance. World existence is a
/// real M5-2F use case; this helper only freezes the target shape.
pub fn validate_target(
    target: &InstallTarget,
    instance: Option<&InstanceSummary>,
) -> Result<(), CommandError> {
    target.validate()?;
    match target {
        InstallTarget::ExistingInstance { instance_id }
        | InstallTarget::World { instance_id, .. } => match instance {
            Some(summary) if summary.id == *instance_id => Ok(()),
            Some(summary) => Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!(
                    "the previewed target {} no longer matches the resolved instance {}; re-resolve before installing",
                    instance_id, summary.id
                ),
            )),
            None => Err(CommandError::new(
                ErrorCode::InvalidArgument,
                format!("the previewed target instance {instance_id} no longer exists"),
            )),
        },
        InstallTarget::NewInstance { .. } | InstallTarget::FilesOnly => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use ylmcl_contract::{InstanceSource, OfflineIdentity};

    fn instance(id: &str) -> InstanceSummary {
        InstanceSummary {
            schema_version: 1,
            id: id.to_string(),
            name: "demo".to_string(),
            game_dir: PathBuf::from("<workspace>/instances/demo"),
            source: InstanceSource::default(),
            components: Vec::new(),
            java: None,
            identity: OfflineIdentity {
                name: "Player".to_string(),
                uuid: "offline-demo".to_string(),
            },
            memory_mb: None,
            isolation_policy: None,
            effective_isolation: None,
            install_revision: 0,
            installed: false,
            selected: false,
            created_unix_ms: 0,
            updated_unix_ms: 0,
        }
    }

    #[test]
    fn every_acquisition_kind_points_at_existing_use_cases() {
        for kind in [
            AcquisitionTaskKind::CreateAndInstall,
            AcquisitionTaskKind::InstallIntoInstance,
            AcquisitionTaskKind::ImportModpack,
        ] {
            let uses = existing_use_cases(kind);
            assert!(!uses.is_empty());
            assert!(uses.iter().all(|name| matches!(
                *name,
                "create_instance" | "start_install" | "import_modpack" | "start_instance_install"
            )));
        }
        assert_eq!(
            existing_use_cases(AcquisitionTaskKind::CreateAndInstall).len(),
            2
        );
    }

    #[test]
    fn a_task_ref_keeps_the_existing_job_id_without_claiming_a_status() {
        let response = StartInstallResponse {
            job_id: "job-example-001".to_string(),
        };
        let task = task_ref_from_start_install(
            &response,
            AcquisitionTaskKind::InstallIntoInstance,
            "dedupe:existing-1-20-1",
            InstallTarget::ExistingInstance {
                instance_id: "inst-example-001".to_string(),
            },
        )
        .unwrap();
        assert_eq!(task.job_id, response.job_id);
        assert!(task.resume_of.is_none());
        task.validate().unwrap();

        let empty = task_ref_from_start_install(
            &StartInstallResponse {
                job_id: " ".to_string(),
            },
            AcquisitionTaskKind::InstallIntoInstance,
            "dedupe:existing-1-20-1",
            InstallTarget::FilesOnly,
        )
        .unwrap_err();
        assert_eq!(empty.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn a_changed_or_missing_target_is_refused_before_any_write() {
        let target = InstallTarget::ExistingInstance {
            instance_id: "inst-example-001".to_string(),
        };
        assert!(validate_target(&target, Some(&instance("inst-example-001"))).is_ok());
        let changed = validate_target(&target, Some(&instance("inst-example-002"))).unwrap_err();
        assert_eq!(changed.code, ErrorCode::InvalidArgument);
        assert!(changed.message.contains("re-resolve"), "{changed}");
        let missing = validate_target(&target, None).unwrap_err();
        assert_eq!(missing.code, ErrorCode::InvalidArgument);

        // A world target is an explicit 2F extension point, not an implemented
        // world check; the instance still has to match.
        let world = InstallTarget::World {
            instance_id: "inst-example-001".to_string(),
            world_id: "world-example-001".to_string(),
        };
        assert!(validate_target(&world, Some(&instance("inst-example-001"))).is_ok());
        assert!(validate_target(&InstallTarget::FilesOnly, None).is_ok());
        assert!(!InstallTarget::FilesOnly.records_installed());
    }
}
