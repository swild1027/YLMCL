//! Guards for the frozen M4-0 inputs.
//!
//! These files come from upstream, not from this implementation. The tests
//! only assert the facts M4-1/M4-3 need; they do not claim an installer or a
//! pack is supported.

use std::path::{Path, PathBuf};

use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = fixture_path(name);
    let bytes =
        std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/m4")
        .join(name)
}

fn count(value: &Value, field: &str) -> usize {
    value
        .get(field)
        .and_then(Value::as_object)
        .map(|object| object.len())
        .unwrap_or_else(|| panic!("{field} is not an object"))
}

#[test]
fn the_forge_installer_sample_records_steps_and_the_inherited_game() {
    let profile = fixture("forge-1.20.1-47.2.0/install_profile.json");
    assert_eq!(profile["spec"], 1);
    assert_eq!(profile["minecraft"], "1.20.1");
    assert_eq!(
        profile["processors"].as_array().map(Vec::len),
        Some(10),
        "the installer step count is the sample M4-1 consumes"
    );
    assert_eq!(count(&profile, "data"), 13);
    let version = fixture("forge-1.20.1-47.2.0/version.json");
    assert_eq!(version["id"], "1.20.1-forge-47.2.0");
    assert_eq!(version["inheritsFrom"], "1.20.1");
    assert_eq!(
        version["mainClass"],
        "cpw.mods.bootstraplauncher.BootstrapLauncher"
    );
}

#[test]
fn the_neoforge_installer_sample_records_steps_and_the_inherited_game() {
    let profile = fixture("neoforge-1.21.1-21.1.265/install_profile.json");
    assert_eq!(profile["spec"], 1);
    assert_eq!(profile["minecraft"], "1.21.1");
    assert_eq!(profile["processors"].as_array().map(Vec::len), Some(10));
    assert_eq!(count(&profile, "data"), 10);
    let version = fixture("neoforge-1.21.1-21.1.265/version.json");
    assert_eq!(version["id"], "neoforge-21.1.265");
    assert_eq!(version["inheritsFrom"], "1.21.1");
    assert_eq!(
        version["mainClass"],
        "cpw.mods.bootstraplauncher.BootstrapLauncher"
    );
}

#[test]
fn the_mrpack_sample_declares_its_dependencies_and_hashed_files() {
    let index = fixture("fo-5.4.1-index.json");
    assert_eq!(index["formatVersion"], 1);
    assert_eq!(index["game"], "minecraft");
    assert_eq!(index["dependencies"]["minecraft"], "1.20.1");
    assert_eq!(index["dependencies"]["fabric-loader"], "0.14.23");
    let files = index["files"].as_array().expect("files is an array");
    assert_eq!(files.len(), 51);
    for file in files {
        assert!(file["path"].as_str().is_some(), "every file path exists");
        assert!(
            file["hashes"]["sha1"].as_str().is_some(),
            "every file declares a SHA-1"
        );
        assert!(
            !file["downloads"]
                .as_array()
                .map(Vec::is_empty)
                .unwrap_or(true),
            "every file declares a download source"
        );
    }
    let pack = fixture_path("fabulously-optimized-5.4.1.mrpack");
    assert!(pack.is_file(), "the local pack sample is kept");
    assert_eq!(
        std::fs::metadata(&pack).map(|meta| meta.len()).ok(),
        Some(58960)
    );
}
