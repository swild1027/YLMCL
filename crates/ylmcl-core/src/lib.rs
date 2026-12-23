//! ARCH-BOUNDARY(core): Pure version/rule/plan authority. Extend VersionGraph and
//! LoaderAdapter/Registry here; never add shell, account storage or task ownership.
//! See docs/ARCHITECTURE.md for the cross-module maintenance index.
mod arguments;
mod context;
pub mod environment;
mod error;
pub mod install_plan;
pub mod isolation;
pub mod jvm;
pub mod launch;
pub mod libraries;
pub mod material_map;
pub mod modrinth;
pub mod pack_repair;
pub mod product_version;
mod values;
pub mod world;

pub use error::{PlanError, PlanResult};
pub use isolation::{IsolationFacts, IsolationPolicy, IsolationUnknown};

pub use install_plan::{
    apply_asset_index, resolve_install_plan, resolve_instance_document, AssetIndexPlan,
    AssetLayout, AssetObject, AssetPlan, ChecksumPolicy, ChecksumRef, DownloadSource, FileRole,
    InstallPlan, InstallRequest, InstallTarget, InstanceDocument, InstanceOverrides,
    JavaRequirement, LaunchProfile, LoaderKind, LoaderRegistry, LoaderSelection, NativePlan,
    PlanError as InstallPlanError, PlanIdentity, PlanLayout, PlanPaths, PlanWarning, PlannedFile,
    RuleEnvironment, SafeRelativePath, TargetRoot, VersionDocument, VersionGraph,
};
pub use launch::{
    build_classpath_with, resolve_java_requirement, resolve_legacy_launch_plan,
    LaunchNativeArchive, LaunchOptions, LaunchPaths, LaunchPlan, Library,
};
pub use libraries::{
    maven_path, resolve_library, resolve_native_classifier, LibraryUrlPolicy, ResolvedLibrary,
    DEFAULT_MAVEN_BASE,
};
pub use modrinth::{
    count_by_top_level, overrides_prefix, parse_index, ModpackError, ModpackPlan, PackFile,
    PackLoader, MODRINTH_INDEX_ENTRY, MODRINTH_OVERRIDES_DIR,
};
pub use values::{is_windows_reserved, offline_uuid, safe_name};
