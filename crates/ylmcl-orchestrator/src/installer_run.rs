//! Structured execution of the installer processor steps.
//!
//! The caller owns the transaction: this module extracts the installer's
//! `data/` entries into a staging root, runs the planned tool commands with an
//! explicit Java, bounds their output and lifetime, verifies declared outputs
//! and reports what ran. It never commits a file and never guesses a Java from
//! the game version.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use ylmcl_core::libraries::maven_path;
use ylmcl_download::CancelToken;
use ylmcl_storage::{sha1_file, sha1_file_blocking};

use crate::installer::{InstallerProfile, InstallerSide, PlanArg, PlanContext, PlannedStep};
use crate::zip::extract_file;

/// Everything one installer run needs before the first processor starts.
pub struct InstallerRunConfig {
    pub side: InstallerSide,
    /// The explicit installer Java. It is not derived from the game version.
    pub java: PathBuf,
    /// Staging root; `{ROOT}` resolves here.
    pub root: PathBuf,
    pub installer_jar: PathBuf,
    pub minecraft_jar: PathBuf,
    pub libraries: PathBuf,
    pub log_dir: PathBuf,
    pub timeout: Duration,
    pub output_limit_bytes: usize,
    /// The published root of the previous install (the game directory). It is
    /// read only to seed products whose recorded SHA-1 still matches; nothing
    /// else is copied and no file is trusted without that check.
    pub previous_root: Option<PathBuf>,
    /// Product hashes recorded after a previous successful installer run, keyed
    /// by the path relative to both the staging and the published root.
    pub recorded_products: BTreeMap<PathBuf, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputReport {
    pub path: PathBuf,
    pub sha1_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepReport {
    pub tool: String,
    /// False when every declared output was already valid.
    pub ran: bool,
    pub log: Option<PathBuf>,
    pub outputs: Vec<OutputReport>,
    pub output_truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallerRunReport {
    pub steps: Vec<StepReport>,
    /// Every product this run wrote or restored, relative to the staging root,
    /// with its actual SHA-1. The caller persists it so a later repair can
    /// prove a no-outputs step still owns the same bytes before skipping it.
    pub products: BTreeMap<PathBuf, String>,
}

/// One file a step writes through a declared output or an output flag.
///
/// Only Maven products and literal paths under the staging root have a shared
/// staging/published layout; anything else cannot be seeded or skipped safely.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StepProduct {
    relative: PathBuf,
    declared_sha1: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum InstallerRunError {
    #[error("installer profile is invalid: {0}")]
    Profile(String),
    #[error("installer file operation failed: {0}")]
    Io(String),
    #[error("installer needs library {0}, but it is not present")]
    MissingLibrary(String),
    #[error("installer tool {0} does not declare a Main-Class")]
    MissingMainClass(String),
    #[error("cannot start the installer Java {program}: {reason}")]
    Spawn { program: String, reason: String },
    #[error("installer step {tool} timed out; see {log}")]
    Timeout { tool: String, log: PathBuf },
    #[error("installer step {tool} was cancelled; see {log}")]
    Cancelled { tool: String, log: PathBuf },
    #[error("installer step {tool} exited with {code:?}; see {log}")]
    Exit {
        tool: String,
        code: Option<i32>,
        log: PathBuf,
    },
    #[error("installer step {tool} did not produce {path}")]
    MissingOutput { tool: String, path: PathBuf },
    #[error("installer step {tool} produced {path} with SHA-1 {actual}, expected {expected}")]
    BadOutput {
        tool: String,
        path: PathBuf,
        actual: String,
        expected: String,
    },
}

/// One completed step, reported in order while the run continues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepProgress {
    pub index: usize,
    pub total: usize,
    pub tool: String,
    /// False when every declared output was already valid.
    pub ran: bool,
    pub outputs: usize,
    pub output_truncated: bool,
}

/// Run every planned step without reporting individual steps.
pub async fn run_profile(
    profile: &InstallerProfile,
    config: &InstallerRunConfig,
    cancel: &CancelToken,
) -> Result<InstallerRunReport, InstallerRunError> {
    run_profile_observed(profile, config, cancel, &mut |_| {}).await
}

/// Run every planned step in order, skipping steps whose outputs are already
/// valid, and report each completed step. A non-zero exit, timeout,
/// cancellation and bad output stop the run.
pub async fn run_profile_observed(
    profile: &InstallerProfile,
    config: &InstallerRunConfig,
    cancel: &CancelToken,
    observe: &mut (dyn FnMut(&StepProgress) + Send),
) -> Result<InstallerRunReport, InstallerRunError> {
    let root = path_text(&config.root, "root")?;
    let installer = path_text(&config.installer_jar, "installer jar")?;
    let minecraft = path_text(&config.minecraft_jar, "minecraft jar")?;
    let libraries = path_text(&config.libraries, "libraries")?;
    let context = PlanContext {
        side: config.side,
        root: &root,
        installer: &installer,
        minecraft_jar: &minecraft,
        minecraft_version: &profile.minecraft,
        library_dir: &libraries,
    };
    let steps = profile
        .plan(&context)
        .map_err(|error| InstallerRunError::Profile(error.to_string()))?;
    let data_root = config.root.join(".ylmcl-installer");
    extract_file(&config.installer_jar, &data_root, &[], None)
        .map_err(|error| InstallerRunError::Io(format!("extract installer: {error}")))?;

    let mut report = InstallerRunReport::default();
    for (index, step) in steps.iter().enumerate() {
        let products = step_products(step, config);
        let mut verified = BTreeMap::new();
        let already_valid = match &products {
            Some(products) => match observe_products(products, config).await? {
                Some(proof) => {
                    verified = proof;
                    true
                }
                None => match seed_products(products, config).await? {
                    Some(proof) => {
                        verified = proof;
                        true
                    }
                    None => false,
                },
            },
            // A step with an unmappable declared output keeps the pre-existing
            // declared-only check; it is never skipped on a partial product set.
            None => outputs_are_valid(step, config).await?,
        };
        if already_valid {
            let step_report = StepReport {
                tool: step.tool.clone(),
                ran: false,
                log: None,
                outputs: output_reports(step, config, &verified).await?,
                output_truncated: false,
            };
            report.products.extend(verified);
            observe(&StepProgress {
                index,
                total: steps.len(),
                tool: step_report.tool.clone(),
                ran: false,
                outputs: step_report.outputs.len(),
                output_truncated: false,
            });
            report.steps.push(step_report);
            continue;
        }
        let log = config.log_dir.join(format!("installer-{index}.log"));
        let tool_jar = resolve_coordinate(&step.tool, &config.libraries)?;
        let main_class = read_main_class(&tool_jar, &step.tool)?;

        let mut classpath = Vec::new();
        classpath.push(tool_jar.clone());
        for coordinate in &step.classpath {
            classpath.push(resolve_coordinate(coordinate, &config.libraries)?);
        }
        let mut args: Vec<OsString> = vec![
            OsString::from("-cp"),
            OsString::from(join_classpath(&classpath)),
            OsString::from(&main_class),
        ];
        // A Maven coordinate after an output flag is where the processor
        // writes, not an input it must already find. Treating both the same
        // made a fresh run demand its own output before creating it.
        let mut output_value = false;
        for arg in &step.args {
            args.push(resolve_arg(arg, config, &data_root, output_value)?);
            output_value = matches!(arg, PlanArg::Text(text) if is_output_flag(text));
        }
        let limits = CommandLimit {
            timeout: config.timeout,
            output_limit_bytes: config.output_limit_bytes,
            log: &log,
        };
        let truncated = run_command(
            &step.tool,
            &config.java,
            &args,
            &config.root,
            &limits,
            cancel,
        )
        .await?;
        if let Some(products) = products.as_deref() {
            record_products(products, config, &mut verified).await?;
        }
        for output in &step.outputs {
            verify_output(output, &step.tool, config, &verified).await?;
        }
        let step_report = StepReport {
            tool: step.tool.clone(),
            ran: true,
            log: Some(log),
            outputs: output_reports(step, config, &verified).await?,
            output_truncated: truncated,
        };
        report.products.extend(verified);
        observe(&StepProgress {
            index,
            total: steps.len(),
            tool: step_report.tool.clone(),
            ran: true,
            outputs: step_report.outputs.len(),
            output_truncated: truncated,
        });
        report.steps.push(step_report);
    }
    Ok(report)
}

fn path_text(path: &Path, what: &str) -> Result<String, InstallerRunError> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| InstallerRunError::Io(format!("{what} path is not Unicode")))
}

fn resolve_coordinate(coordinate: &str, libraries: &Path) -> Result<PathBuf, InstallerRunError> {
    let coordinate = coordinate
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    let relative = maven_path(coordinate)
        .ok_or_else(|| InstallerRunError::MissingLibrary(coordinate.to_string()))?;
    let path = libraries.join(relative);
    if !path.is_file() {
        return Err(InstallerRunError::MissingLibrary(coordinate.to_string()));
    }
    Ok(path)
}

fn is_output_flag(text: &str) -> bool {
    matches!(text, "--output" | "--to" | "--slim" | "--extra")
}

fn resolve_arg(
    arg: &PlanArg,
    config: &InstallerRunConfig,
    data_root: &Path,
    output_value: bool,
) -> Result<OsString, InstallerRunError> {
    // Convert only the process arguments. Keep the planned output paths
    // identical to the staging root for artifact tracking and verification.
    use ylmcl_core::jvm::argument_path;
    Ok(match arg {
        PlanArg::Text(text) => OsString::from(argument_path(Path::new(text))),
        PlanArg::Maven(coordinate) if output_value => OsString::from(argument_path(
            &libraries_path(coordinate, &config.libraries),
        )),
        PlanArg::Maven(coordinate) => OsString::from(argument_path(&resolve_coordinate(
            coordinate,
            &config.libraries,
        )?)),
        PlanArg::InstallerEntry(entry) => {
            let path = data_root.join(entry);
            if !path.exists() {
                return Err(InstallerRunError::Io(format!(
                    "installer entry {entry} is missing after extraction"
                )));
            }
            OsString::from(argument_path(&path))
        }
    })
}

fn join_classpath(paths: &[PathBuf]) -> String {
    let separator = if cfg!(windows) { ";" } else { ":" };
    ylmcl_core::jvm::classpath_argument(paths, separator)
}

fn read_main_class(tool_jar: &Path, tool: &str) -> Result<String, InstallerRunError> {
    const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
    let archive_error = |error: &dyn std::fmt::Display| {
        InstallerRunError::Io(format!("read {} manifest: {error}", tool_jar.display()))
    };
    let file = File::open(tool_jar).map_err(|error| archive_error(&error))?;
    let mut archive = ::zip::ZipArchive::new(file).map_err(|error| archive_error(&error))?;
    let manifest = match archive.by_name("META-INF/MANIFEST.MF") {
        Ok(manifest) => manifest,
        Err(::zip::result::ZipError::FileNotFound) => {
            return Err(InstallerRunError::MissingMainClass(tool.to_owned()));
        }
        Err(error) => return Err(archive_error(&error)),
    };
    let mut bytes = Vec::new();
    manifest
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| archive_error(&error))?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(archive_error(&"manifest exceeds 1 MiB"));
    }
    let text = String::from_utf8_lossy(&bytes);
    parse_manifest_main_class(&text)
        .ok_or_else(|| InstallerRunError::MissingMainClass(tool.to_string()))
}

/// Read `Main-Class` from a manifest, joining folded continuation lines.
pub fn parse_manifest_main_class(manifest: &str) -> Option<String> {
    let mut current = String::new();
    for line in manifest.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(continuation) = line.strip_prefix(' ') {
            current.push_str(continuation);
            continue;
        }
        if let Some(value) = current.strip_prefix("Main-Class:") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        current = line.to_string();
    }
    current
        .strip_prefix("Main-Class:")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn output_path(output: &PlanArg, config: &InstallerRunConfig, data_root: &Path) -> PathBuf {
    match output {
        PlanArg::Text(text) => PathBuf::from(text),
        PlanArg::Maven(coordinate) => libraries_path(coordinate, &config.libraries),
        PlanArg::InstallerEntry(entry) => data_root.join(entry),
    }
}

fn libraries_path(coordinate: &str, libraries: &Path) -> PathBuf {
    let coordinate = coordinate
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    match maven_path(coordinate) {
        Some(relative) => libraries.join(relative),
        None => PathBuf::from(coordinate),
    }
}

async fn outputs_are_valid(
    step: &PlannedStep,
    config: &InstallerRunConfig,
) -> Result<bool, InstallerRunError> {
    for output in &step.outputs {
        let path = output_path(
            &output.target,
            config,
            &config.root.join(".ylmcl-installer"),
        );
        if !path.is_file() {
            return Ok(false);
        }
        if let Some(expected) = &output.sha1 {
            match sha1_file(&path).await {
                Ok(actual) if actual.eq_ignore_ascii_case(expected) => {}
                _ => return Ok(false),
            }
        } else {
            // The destination exists, but an unmapped and unchecksummed
            // output does not have a prior product proof.
            return Ok(false);
        }
    }
    Ok(!step.outputs.is_empty())
}

/// The products a step owns, or `None` when a declared output cannot be mapped
/// onto the shared staging/published layout.
///
/// Only output flags whose value is a Maven coordinate become products: that
/// path is identical in `staging/libraries` and `game/libraries`. A processor
/// that writes an unlisted side file is therefore never skipped on an
/// incomplete product set; profiles in this build declare or flag every
/// published output.
fn step_products(step: &PlannedStep, config: &InstallerRunConfig) -> Option<Vec<StepProduct>> {
    let mut products: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    for output in &step.outputs {
        let relative = product_relative(&output.target, config)?;
        products
            .entry(relative)
            .or_insert_with(|| output.sha1.clone());
    }
    let mut output_value = false;
    for arg in &step.args {
        if output_value {
            if let PlanArg::Maven(coordinate) = arg {
                if let Some(relative) = maven_product_relative(coordinate) {
                    products.entry(relative).or_insert(None);
                }
            }
        }
        output_value = matches!(arg, PlanArg::Text(text) if is_output_flag(text));
    }
    Some(
        products
            .into_iter()
            .map(|(relative, declared_sha1)| StepProduct {
                relative,
                declared_sha1,
            })
            .collect(),
    )
}

fn product_relative(target: &PlanArg, config: &InstallerRunConfig) -> Option<PathBuf> {
    match target {
        PlanArg::Maven(coordinate) => maven_product_relative(coordinate),
        PlanArg::Text(text) => Path::new(text)
            .strip_prefix(&config.root)
            .ok()
            .map(Path::to_path_buf),
        PlanArg::InstallerEntry(_) => None,
    }
}

fn maven_product_relative(coordinate: &str) -> Option<PathBuf> {
    let coordinate = coordinate
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']');
    maven_path(coordinate).map(|relative| Path::new("libraries").join(relative))
}

/// True only when every product exists with a declared or recorded SHA-1 that
/// matches. A product without either hash keeps the step running: existence
/// alone does not prove the bytes are the ones the installer intended.
async fn observe_products(
    products: &[StepProduct],
    config: &InstallerRunConfig,
) -> Result<Option<BTreeMap<PathBuf, String>>, InstallerRunError> {
    if products.is_empty() {
        return Ok(None);
    }
    let mut proof = BTreeMap::new();
    for product in products {
        let path = config.root.join(&product.relative);
        if !path.is_file() {
            return Ok(None);
        }
        let expected = product.declared_sha1.as_deref().or_else(|| {
            config
                .recorded_products
                .get(&product.relative)
                .map(String::as_str)
        });
        let Some(expected) = expected else {
            return Ok(None);
        };
        let actual = sha1_file(&path)
            .await
            .map_err(|error| InstallerRunError::Io(error.to_string()))?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Ok(None);
        }
        proof.insert(product.relative.clone(), actual);
    }
    Ok(Some(proof))
}

/// Copy recorded products from the previous install into staging. Returns true
/// only when every product was present and matched its recorded hash; a
/// partial copy is harmless because the step runs and overwrites it.
async fn seed_products(
    products: &[StepProduct],
    config: &InstallerRunConfig,
) -> Result<Option<BTreeMap<PathBuf, String>>, InstallerRunError> {
    use ylmcl_storage::{atomic::AtomicFile, Integrity, StorageError};
    let Some(previous_root) = config.previous_root.as_deref() else {
        return Ok(None);
    };
    if products.is_empty() {
        return Ok(None);
    }
    let mut proof = BTreeMap::new();
    for product in products {
        let Some(expected) = product
            .declared_sha1
            .as_ref()
            .or_else(|| config.recorded_products.get(&product.relative))
        else {
            return Ok(None);
        };
        let source = previous_root.join(&product.relative);
        let mut source = match tokio::fs::File::open(&source).await {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(InstallerRunError::Io(e.to_string())),
        };
        let target = config.root.join(&product.relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| InstallerRunError::Io(error.to_string()))?;
        }
        let io = |e: StorageError| InstallerRunError::Io(e.to_string());
        let integrity = Integrity::sha1(expected, None).map_err(io)?;
        let mut output = AtomicFile::create(&target, integrity).await.map_err(io)?;
        output.copy_from(&mut source).await.map_err(io)?;
        match output.commit_with_sha1().await {
            Ok(digest) => {
                proof.insert(product.relative.clone(), digest);
            }
            Err(StorageError::ChecksumMismatch { .. } | StorageError::SizeMismatch { .. }) => {
                return Ok(None)
            }
            Err(e) => return Err(io(e)),
        }
    }
    Ok(Some(proof))
}

/// Hash every product the step left in staging, including restored ones, so the
/// next repair can reuse exactly these bytes.
async fn record_products(
    products: &[StepProduct],
    config: &InstallerRunConfig,
    recorded: &mut BTreeMap<PathBuf, String>,
) -> Result<(), InstallerRunError> {
    for product in products {
        let path = config.root.join(&product.relative);
        if !path.is_file() {
            continue;
        }
        let sha1 = sha1_file(&path)
            .await
            .map_err(|error| InstallerRunError::Io(error.to_string()))?;
        recorded.insert(product.relative.clone(), sha1);
    }
    Ok(())
}

async fn verify_output(
    output: &crate::installer::PlannedOutput,
    tool: &str,
    config: &InstallerRunConfig,
    proof: &BTreeMap<PathBuf, String>,
) -> Result<(), InstallerRunError> {
    let path = output_path(
        &output.target,
        config,
        &config.root.join(".ylmcl-installer"),
    );
    if !path.is_file() {
        return Err(InstallerRunError::MissingOutput {
            tool: tool.to_string(),
            path,
        });
    }
    if let Some(expected) = &output.sha1 {
        let actual = match product_relative(&output.target, config).and_then(|p| proof.get(&p)) {
            Some(digest) => digest.clone(),
            None => sha1_file(&path)
                .await
                .map_err(|error| InstallerRunError::Io(error.to_string()))?,
        };
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(InstallerRunError::BadOutput {
                tool: tool.to_string(),
                path,
                actual,
                expected: expected.clone(),
            });
        }
    }
    Ok(())
}

async fn output_reports(
    step: &PlannedStep,
    config: &InstallerRunConfig,
    proof: &BTreeMap<PathBuf, String>,
) -> Result<Vec<OutputReport>, InstallerRunError> {
    let data_root = config.root.join(".ylmcl-installer");
    let mut reports = Vec::new();
    for output in &step.outputs {
        let path = output_path(&output.target, config, &data_root);
        let verified = match &output.sha1 {
            Some(expected) => {
                match product_relative(&output.target, config).and_then(|p| proof.get(&p)) {
                    Some(actual) => actual.eq_ignore_ascii_case(expected),
                    None => sha1_file(&path)
                        .await
                        .is_ok_and(|actual| actual.eq_ignore_ascii_case(expected)),
                }
            }
            None => path.is_file(),
        };
        reports.push(OutputReport {
            path,
            sha1_verified: verified,
        });
    }
    Ok(reports)
}

/// One file an installer produced inside the staging root, relative to that
/// root and already hashed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedProducts {
    pub fingerprint: String,
    pub products: BTreeMap<PathBuf, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallerArtifact {
    pub relative: PathBuf,
    pub path: PathBuf,
    pub sha1: String,
}

/// Hash candidate products under the two publishable game directories.
///
/// The installer runs in a staging root that starts with copies of its own
/// inputs. Diffing the tree before and after proves which files the processors
/// actually created or changed, without trusting a profile that declares no
/// outputs (NeoForge's current profile is such a case).
pub fn snapshot_artifacts(root: &Path) -> Result<BTreeMap<PathBuf, String>, InstallerRunError> {
    let mut files = BTreeMap::new();
    let mut stack = Vec::new();
    for name in ["libraries", "versions"] {
        let directory = root.join(name);
        match std::fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                stack.push(directory)
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(InstallerRunError::Io(format!(
                    "stat {}: {error}",
                    directory.display()
                )));
            }
        }
    }
    while let Some(directory) = stack.pop() {
        let entries = std::fs::read_dir(&directory).map_err(|error| {
            InstallerRunError::Io(format!("read {}: {error}", directory.display()))
        })?;
        for entry in entries {
            let entry =
                entry.map_err(|error| InstallerRunError::Io(format!("read entry: {error}")))?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|error| {
                InstallerRunError::Io(format!("stat {}: {error}", path.display()))
            })?;
            if file_type.is_dir() {
                stack.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let relative = path.strip_prefix(root).map_err(|_| {
                InstallerRunError::Io("a snapshot path escaped its root".to_string())
            })?;
            let sha1 = sha1_file_blocking(&path)
                .map_err(|error| InstallerRunError::Io(error.to_string()))?;
            files.insert(relative.to_path_buf(), sha1);
        }
    }
    Ok(files)
}

/// The files that appeared or changed since `before`.
pub fn changed_artifacts(
    root: &Path,
    before: &BTreeMap<PathBuf, String>,
) -> Result<Vec<InstallerArtifact>, InstallerRunError> {
    let after = snapshot_artifacts(root)?;
    let mut artifacts = Vec::new();
    for (relative, sha1) in after {
        if before.get(&relative) == Some(&sha1) {
            continue;
        }
        artifacts.push(InstallerArtifact {
            path: root.join(&relative),
            relative,
            sha1,
        });
    }
    Ok(artifacts)
}

/// Move verified staging artifacts to their final relative paths under
/// `destination_root`, one atomic replacement each.
///
/// A failure leaves the files already moved in place and reports the error;
/// callers publish only after every processor finished, and no commit marker
/// exists until the later install transaction succeeds, so a partial publish
/// cannot make an instance look installed.
pub async fn publish_artifacts(
    destination_root: &Path,
    artifacts: &[InstallerArtifact],
) -> Result<usize, InstallerRunError> {
    let mut published = 0usize;
    for artifact in artifacts {
        let target = destination_root.join(&artifact.relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| InstallerRunError::Io(error.to_string()))?;
        }
        ylmcl_storage::atomic::atomic_replace(&artifact.path, &target)
            .await
            .map_err(|error| InstallerRunError::Io(error.to_string()))?;
        published += 1;
    }
    Ok(published)
}

/// Bounds that every installer process shares.
pub struct CommandLimit<'a> {
    pub timeout: Duration,
    pub output_limit_bytes: usize,
    pub log: &'a Path,
}

/// Run one already-built command with bounded lifetime and output. stdout and
/// stderr are merged into one log; the file never exceeds the configured
/// limit, and the tail is replaced by a truncation marker.
async fn run_command(
    tool: &str,
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    limit: &CommandLimit<'_>,
    cancel: &CancelToken,
) -> Result<bool, InstallerRunError> {
    if let Some(parent) = limit.log.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| InstallerRunError::Io(error.to_string()))?;
    }
    let mut command = Command::new(program);
    // A GUI parent has no console for java.exe to inherit. Redirecting the
    // pipes alone would still allocate a visible console for each processor.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command
        .kill_on_drop(true)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| InstallerRunError::Spawn {
            program: program.display().to_string(),
            reason: error.to_string(),
        })?;
    let log = Arc::new(Mutex::new(LogBuffer::new(limit.output_limit_bytes)));
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let mut readers = Vec::new();
    if let Some(stdout) = stdout {
        readers.push(tokio::spawn(pump(stdout, Arc::clone(&log))));
    }
    if let Some(stderr) = stderr {
        readers.push(tokio::spawn(pump(stderr, Arc::clone(&log))));
    }

    let signal = tokio::select! {
        biased;
        _ = cancel.wait() => Signal::Cancelled,
        result = tokio::time::timeout(limit.timeout, child.wait()) => match result {
            Ok(Ok(status)) => Signal::Exited(status.code()),
            Ok(Err(error)) => return Err(InstallerRunError::Io(error.to_string())),
            Err(_) => Signal::TimedOut,
        },
    };
    if !matches!(signal, Signal::Exited(_)) {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    for reader in readers {
        let _ = reader.await;
    }
    let truncated = log.lock().map(|buffer| buffer.truncated).unwrap_or(false);
    let bytes = log
        .lock()
        .map(|buffer| buffer.bytes.clone())
        .unwrap_or_default();
    write_log(limit.log, program, args, &bytes, truncated)?;

    match signal {
        Signal::Exited(Some(0)) => Ok(truncated),
        Signal::Exited(code) => Err(InstallerRunError::Exit {
            tool: tool.to_owned(),
            code,
            log: limit.log.to_path_buf(),
        }),
        Signal::TimedOut => Err(InstallerRunError::Timeout {
            tool: tool.to_owned(),
            log: limit.log.to_path_buf(),
        }),
        Signal::Cancelled => Err(InstallerRunError::Cancelled {
            tool: tool.to_owned(),
            log: limit.log.to_path_buf(),
        }),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Exited(Option<i32>),
    TimedOut,
    Cancelled,
}

struct LogBuffer {
    bytes: Vec<u8>,
    limit: usize,
    truncated: bool,
}

impl LogBuffer {
    fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            truncated: false,
        }
    }

    fn push(&mut self, chunk: &[u8]) {
        if self.bytes.len() >= self.limit {
            self.truncated = true;
            return;
        }
        let remaining = self.limit - self.bytes.len();
        if chunk.len() > remaining {
            self.bytes.extend_from_slice(&chunk[..remaining]);
            self.truncated = true;
        } else {
            self.bytes.extend_from_slice(chunk);
        }
    }
}

async fn pump<R>(mut reader: R, log: Arc<Mutex<LogBuffer>>)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if let Ok(mut buffer) = log.lock() {
                    buffer.push(&chunk[..read]);
                }
            }
        }
    }
}

fn write_log(
    path: &Path,
    program: &Path,
    args: &[OsString],
    bytes: &[u8],
    truncated: bool,
) -> Result<(), InstallerRunError> {
    let mut text = format!("$ {}", program.display());
    for arg in args {
        text.push(' ');
        text.push_str(&arg.to_string_lossy());
    }
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(bytes));
    if truncated {
        text.push_str("\n[installer output truncated]\n");
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    std::fs::write(path, text).map_err(|error| InstallerRunError::Io(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_main_class_is_read_with_crlf_and_folding() {
        let manifest =
            "Manifest-Version: 1.0\r\nMain-Class: net.minecraftforge.installer.\r\n Main\r\n\r\n";
        assert_eq!(
            parse_manifest_main_class(manifest).as_deref(),
            Some("net.minecraftforge.installer.Main")
        );
        assert!(parse_manifest_main_class("Manifest-Version: 1.0\n").is_none());
    }

    #[test]
    fn a_log_is_bounded_and_marks_truncation() {
        let mut buffer = LogBuffer::new(8);
        buffer.push(b"0123456789");
        buffer.push(b"more");
        assert!(buffer.truncated);
        assert_eq!(buffer.bytes, b"01234567");
    }

    #[test]
    fn a_maven_output_path_uses_the_library_layout() {
        let path = libraries_path("net.minecraft:client:1.20.1:slim", Path::new("C:/libs"));
        assert_eq!(
            path,
            PathBuf::from("C:/libs/net/minecraft/client/1.20.1/client-1.20.1-slim.jar")
        );
    }

    fn data_dir() -> tempfile::TempDir {
        let base =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp/installer-run");
        std::fs::create_dir_all(&base).expect("create installer test dir");
        tempfile::tempdir_in(&base).expect("create temp dir in the workspace")
    }

    fn config(root: &Path) -> InstallerRunConfig {
        InstallerRunConfig {
            side: InstallerSide::Client,
            java: PathBuf::from("java"),
            root: root.to_path_buf(),
            installer_jar: root.join("installer.jar"),
            minecraft_jar: root.join("minecraft.jar"),
            libraries: root.join("libraries"),
            log_dir: root.join("logs"),
            timeout: Duration::from_secs(5),
            output_limit_bytes: 1024,
            previous_root: None,
            recorded_products: BTreeMap::new(),
        }
    }

    #[cfg(windows)]
    #[test]
    fn canonical_paths_are_adapted_for_java_only() {
        let root = Path::new(r"\\?\C:\游戏 实例");
        let config = config(root);
        let output = root.join("out.jar");
        let step = step_with_output(&output, None);
        let target = &step.outputs[0].target;
        assert_eq!(
            product_relative(target, &config).unwrap(),
            Path::new("out.jar")
        );
        assert_eq!(output_path(target, &config, root), output);
        assert_eq!(
            resolve_arg(target, &config, root, true).unwrap(),
            r"C:\游戏 实例\out.jar"
        );
        assert_eq!(
            join_classpath(&[root.join("tool.jar"), root.join("dep.jar")]),
            r"C:\游戏 实例\tool.jar;C:\游戏 实例\dep.jar"
        );
        let special = Path::new(r"\\?\C:\unusual.\tool.jar");
        assert_eq!(ylmcl_core::jvm::argument_path(special), special);
    }

    fn step_with_output(path: &Path, sha1: Option<String>) -> PlannedStep {
        PlannedStep {
            tool: "net.minecraftforge:installertools:1.3.0".to_string(),
            classpath: Vec::new(),
            args: Vec::new(),
            outputs: vec![crate::installer::PlannedOutput {
                target: PlanArg::Text(path.to_string_lossy().into_owned()),
                sha1,
            }],
        }
    }

    #[test]
    fn a_missing_tool_library_is_named_before_a_process_starts() {
        let data = data_dir();
        let libraries = data.path().join("libraries");
        std::fs::create_dir_all(&libraries).unwrap();
        let error = resolve_coordinate("net.example:tool:1.0", &libraries).unwrap_err();
        assert!(
            matches!(&error, InstallerRunError::MissingLibrary(name) if name == "net.example:tool:1.0"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn a_staging_diff_names_only_the_files_the_installer_changed() {
        let data = data_dir();
        let staging = data.path().join("staging");
        let target = data.path().join("game");
        let libraries = staging.join("libraries");
        std::fs::create_dir_all(&libraries).unwrap();
        std::fs::write(libraries.join("input.jar"), b"input").unwrap();
        let before = snapshot_artifacts(&staging).unwrap();

        std::fs::write(libraries.join("generated.jar"), b"generated").unwrap();
        std::fs::write(libraries.join("input.jar"), b"changed input").unwrap();
        std::fs::create_dir_all(staging.join(".ylmcl-installer")).unwrap();
        std::fs::write(staging.join(".ylmcl-installer/unpacked.bin"), b"private").unwrap();
        let artifacts = changed_artifacts(&staging, &before).unwrap();
        let mut names = artifacts
            .iter()
            .map(|artifact| artifact.relative.to_string_lossy().replace('\\', "/"))
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(
            names,
            vec!["libraries/generated.jar", "libraries/input.jar"]
        );

        let published = publish_artifacts(&target, &artifacts).await.unwrap();
        assert_eq!(published, 2);
        assert_eq!(
            std::fs::read(target.join("libraries/generated.jar")).unwrap(),
            b"generated"
        );
        assert_eq!(
            std::fs::read(target.join("libraries/input.jar")).unwrap(),
            b"changed input"
        );
        assert!(!libraries.join("generated.jar").exists());
    }

    #[tokio::test]
    async fn an_existing_output_is_skipped_only_when_its_checksum_matches() {
        let data = data_dir();
        let target = data.path().join("out.bin");
        std::fs::write(&target, b"good").unwrap();
        let sha = ylmcl_storage::sha1_hex(b"good");
        let config = config(data.path());
        let step = step_with_output(&target, Some(sha));
        assert!(outputs_are_valid(&step, &config).await.unwrap());
        verify_output(&step.outputs[0], &step.tool, &config, &BTreeMap::new())
            .await
            .unwrap();

        std::fs::write(&target, b"bad").unwrap();
        assert!(!outputs_are_valid(&step, &config).await.unwrap());
        let error = verify_output(&step.outputs[0], &step.tool, &config, &BTreeMap::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, InstallerRunError::BadOutput { .. }),
            "{error}"
        );
    }

    #[tokio::test]
    async fn a_missing_output_is_reported_by_path() {
        let data = data_dir();
        let target = data.path().join("never-written.bin");
        let config = config(data.path());
        let step = step_with_output(&target, None);
        assert!(!outputs_are_valid(&step, &config).await.unwrap());
        let error = verify_output(&step.outputs[0], &step.tool, &config, &BTreeMap::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, InstallerRunError::MissingOutput { .. }),
            "{error}"
        );
    }

    fn step_with_maven_output() -> PlannedStep {
        PlannedStep {
            tool: "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all".to_string(),
            classpath: Vec::new(),
            args: vec![
                PlanArg::Text("--output".to_string()),
                PlanArg::Maven("net.minecraftforge:forge:1.20.1-47.2.0:shrunk".to_string()),
            ],
            outputs: Vec::new(),
        }
    }

    #[test]
    fn an_output_flag_value_becomes_a_maven_product() {
        let data = data_dir();
        let config = config(data.path());
        let products = step_products(&step_with_maven_output(), &config).unwrap();
        assert_eq!(products.len(), 1);
        assert_eq!(
            products[0].relative,
            PathBuf::from(
                "libraries/net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0-shrunk.jar"
            )
        );
        assert_eq!(products[0].declared_sha1, None);
    }

    #[test]
    fn an_unmappable_declared_output_disables_product_skipping() {
        let data = data_dir();
        let config = config(data.path());
        let step = step_with_output(Path::new("C:/outside.bin"), None);
        assert!(step_products(&step, &config).is_none());
    }

    #[tokio::test]
    async fn a_recorded_product_is_seeded_from_the_previous_install_without_a_rerun() {
        let data = data_dir();
        let staging = data.path().join("staging");
        let previous = data.path().join("game");
        std::fs::create_dir_all(&staging).unwrap();
        let products = step_products(&step_with_maven_output(), &config(&staging)).unwrap();
        let relative = products[0].relative.clone();
        let source = previous.join(&relative);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"patched").unwrap();

        let mut config = config(&staging);
        config.previous_root = Some(previous);
        config
            .recorded_products
            .insert(relative.clone(), ylmcl_storage::sha1_hex(b"patched"));

        let seeded = seed_products(&products, &config).await.unwrap().unwrap();
        assert_eq!(
            std::fs::read(staging.join(&relative)).unwrap(),
            b"patched",
            "a matching recorded product is restored into staging"
        );
        assert_eq!(
            seeded,
            observe_products(&products, &config).await.unwrap().unwrap()
        );
    }

    #[tokio::test]
    async fn a_recorded_product_with_other_bytes_is_not_reused() {
        let data = data_dir();
        let staging = data.path().join("staging");
        let previous = data.path().join("game");
        std::fs::create_dir_all(&staging).unwrap();
        let products = step_products(&step_with_maven_output(), &config(&staging)).unwrap();
        let relative = products[0].relative.clone();
        let source = previous.join(&relative);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"patched").unwrap();

        let mut config = config(&staging);
        config.previous_root = Some(previous);
        config
            .recorded_products
            .insert(relative.clone(), ylmcl_storage::sha1_hex(b"different"));

        assert!(
            seed_products(&products, &config).await.unwrap().is_none(),
            "a hash mismatch must keep the step running"
        );
        assert!(!staging.join(&relative).exists());
        assert!(observe_products(&products, &config)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn a_product_without_a_hash_is_never_skipped_on_existence_alone() {
        let data = data_dir();
        let staging = data.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let products = step_products(&step_with_maven_output(), &config(&staging)).unwrap();
        let relative = products[0].relative.clone();
        std::fs::create_dir_all(staging.join(relative.parent().unwrap())).unwrap();
        std::fs::write(staging.join(&relative), b"unverified").unwrap();

        let config = config(&staging);
        assert!(observe_products(&products, &config)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn products_left_in_staging_are_hashed_for_the_next_run() {
        let data = data_dir();
        let staging = data.path().join("staging");
        std::fs::create_dir_all(&staging).unwrap();
        let products = step_products(&step_with_maven_output(), &config(&staging)).unwrap();
        let relative = products[0].relative.clone();
        std::fs::create_dir_all(staging.join(relative.parent().unwrap())).unwrap();
        std::fs::write(staging.join(&relative), b"fresh").unwrap();

        let config = config(&staging);
        let mut recorded = BTreeMap::new();
        record_products(&products, &config, &mut recorded)
            .await
            .unwrap();
        assert_eq!(
            recorded.get(&relative).map(String::as_str),
            Some(ylmcl_storage::sha1_hex(b"fresh").as_str())
        );
    }

    #[cfg(windows)]
    #[test]
    fn processor_console_witness() {
        if !Path::new(".ylmcl-console-witness").is_file() {
            return;
        }
        // A headless console may still have CONOUT$. Observe visibility,
        // not the presence of a handle or the redirection of the log pipes.
        #[link(name = "kernel32")]
        extern "system" {
            fn GetConsoleWindow() -> isize;
        }
        #[link(name = "user32")]
        extern "system" {
            fn IsWindowVisible(window: isize) -> i32;
        }
        // SAFETY: only query our own console handle. No ownership transfer.
        let window = unsafe { GetConsoleWindow() };
        assert!(window == 0 || unsafe { IsWindowVisible(window) } == 0);
        println!("processor-stdout");
        eprintln!("processor-hidden");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn each_processor_is_hidden_and_keeps_both_log_streams() {
        let root = data_dir();
        std::fs::write(root.path().join(".ylmcl-console-witness"), []).unwrap();
        let witness = std::env::current_exe().unwrap();
        for n in 0..6 {
            let log = root.path().join(format!("processor-{n}.log"));
            run_command(
                "console witness",
                &witness,
                &[
                    "--exact".into(),
                    "installer_run::tests::processor_console_witness".into(),
                    "--nocapture".into(),
                ],
                root.path(),
                &CommandLimit {
                    timeout: Duration::from_secs(10),
                    output_limit_bytes: 4096,
                    log: &log,
                },
                &CancelToken::default(),
            )
            .await
            .unwrap_or_else(|e| panic!("{e}: {:?}", std::fs::read_to_string(&log)));
            let text = std::fs::read_to_string(log).unwrap();
            assert!(
                text.contains("processor-hidden") && text.contains("processor-stdout"),
                "{text}"
            );
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_non_zero_exit_is_reported_with_the_log() {
        let data = data_dir();
        let log = data.path().join("step.log");
        let limit = CommandLimit {
            timeout: Duration::from_secs(5),
            output_limit_bytes: 1024,
            log: &log,
        };
        let args = vec![OsString::from("/C"), OsString::from("echo hello & exit 7")];
        let error = run_command(
            "test processor",
            Path::new("cmd.exe"),
            &args,
            data.path(),
            &limit,
            &CancelToken::default(),
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            InstallerRunError::Exit { tool, code: Some(7), log: path }
                if tool == "test processor" && path == log
        ));
        let text = std::fs::read_to_string(&log).expect("log is written");
        assert!(text.contains("hello"), "{text}");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_timeout_kills_the_child_and_keeps_the_log() {
        let data = data_dir();
        let log = data.path().join("step.log");
        let limit = CommandLimit {
            timeout: Duration::from_millis(200),
            output_limit_bytes: 1024,
            log: &log,
        };
        let args = vec![
            OsString::from("/C"),
            OsString::from("ping -n 6 127.0.0.1 > nul"),
        ];
        let error = run_command(
            "test processor",
            Path::new("cmd.exe"),
            &args,
            data.path(),
            &limit,
            &CancelToken::default(),
        )
        .await
        .expect_err("the process must not outlive its timeout");
        assert!(
            matches!(error, InstallerRunError::Timeout { .. }),
            "{error}"
        );
        assert!(log.is_file());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_cancel_stops_the_child() {
        let data = data_dir();
        let log = data.path().join("step.log");
        let limit = CommandLimit {
            timeout: Duration::from_secs(5),
            output_limit_bytes: 1024,
            log: &log,
        };
        let token = CancelToken::default();
        let signal = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            signal.cancel();
        });
        let args = vec![
            OsString::from("/C"),
            OsString::from("ping -n 6 127.0.0.1 > nul"),
        ];
        let error = run_command(
            "test processor",
            Path::new("cmd.exe"),
            &args,
            data.path(),
            &limit,
            &token,
        )
        .await
        .expect_err("a cancelled process must stop");
        assert!(
            matches!(error, InstallerRunError::Cancelled { .. }),
            "{error}"
        );
        assert!(log.is_file());
    }
}
