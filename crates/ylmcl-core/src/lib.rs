//! ARCH-BOUNDARY(core): Pure version/rule/plan authority. Extend VersionGraph and
//! LoaderAdapter/Registry here; never add shell, account storage or task ownership.
//! See docs/ARCHITECTURE.md for the cross-module maintenance index.
mod arguments;
mod context;
mod error;
pub mod install_plan;
pub mod launch;
pub mod libraries;
mod values;

pub use error::{PlanError, PlanResult};

pub use install_plan::{
    apply_asset_index, resolve_install_plan, resolve_instance_document, AssetIndexPlan,
    AssetLayout, AssetObject, AssetPlan, ChecksumPolicy, ChecksumRef, DownloadSource, FileRole,
    InstallPlan, InstallRequest, InstallTarget, InstanceDocument, InstanceOverrides,
    JavaRequirement, LaunchProfile, LoaderKind, LoaderRegistry, LoaderSelection, NativePlan,
    PlanError as InstallPlanError, PlanIdentity, PlanLayout, PlanPaths, PlanWarning, PlannedFile,
    RuleEnvironment, SafeRelativePath, TargetRoot, VersionDocument, VersionGraph,
};
pub use launch::{
    build_classpath_with, resolve_legacy_launch_plan, LaunchOptions, LaunchPaths, LaunchPlan,
    Library,
};
pub use libraries::{
    maven_path, resolve_library, resolve_native_classifier, LibraryUrlPolicy, ResolvedLibrary,
    DEFAULT_MAVEN_BASE,
};
pub use values::{offline_uuid, safe_name};
