//! Guards for the frozen installer profiles consumed by M4-1.

use std::path::{Path, PathBuf};

use serde_json::Value;
use ylmcl_orchestrator::installer::{InstallerProfile, InstallerSide, PlanArg, PlanContext};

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

fn context(side: InstallerSide, version: &'static str) -> PlanContext<'static> {
    PlanContext {
        side,
        root: "C:/game",
        installer: "C:/installers/forge.jar",
        minecraft_jar: "C:/game/versions/1.20.1/1.20.1.jar",
        minecraft_version: version,
        library_dir: "C:/game/libraries",
    }
}

#[test]
fn the_forge_profile_plans_only_its_client_steps() {
    let profile = InstallerProfile::parse(&fixture("forge-1.20.1-47.2.0/install_profile.json"))
        .expect("forge profile");
    assert_eq!(profile.minecraft, "1.20.1");
    assert_eq!(profile.processors.len(), 10);
    assert_eq!(profile.steps_for(InstallerSide::Client).len(), 6);
    assert_eq!(profile.steps_for(InstallerSide::Server).len(), 9);

    let plan = profile
        .plan(&context(InstallerSide::Client, "1.20.1"))
        .expect("client plan");
    assert_eq!(plan.len(), 6);
    let first = &plan[0];
    assert_eq!(first.tool, "net.minecraftforge:installertools:1.3.0");
    assert_eq!(first.args[0], PlanArg::Text("--task".to_string()));
    assert!(
        matches!(&first.args[3], PlanArg::Maven(value) if value.contains("mcp_config")),
        "the input mapping is a Maven coordinate: {:?}",
        first.args
    );
    let splitter = plan
        .iter()
        .find(|step| step.tool.contains("jarsplitter"))
        .expect("client jar splitter step");
    assert_eq!(splitter.outputs.len(), 2);
    for output in &splitter.outputs {
        assert!(
            matches!(&output.target, PlanArg::Maven(_)),
            "output target is a Maven coordinate: {output:?}"
        );
        assert!(output.sha1.as_deref().is_some_and(|sha| sha.len() == 40));
    }
    let patcher = plan.last().expect("binary patcher step");
    assert!(
        matches!(&patcher.args[1], PlanArg::Maven(value) if value.contains(":srg")),
        "{:?}",
        patcher.args
    );
    assert!(
        matches!(&patcher.args[5], PlanArg::InstallerEntry(entry) if entry == "data/client.lzma"),
        "{:?}",
        patcher.args
    );
    for step in &plan {
        for arg in &step.args {
            assert!(
                !format!("{arg:?}").contains('{'),
                "no placeholder survives the plan: {arg:?}"
            );
        }
    }
}

#[test]
fn the_neoforge_profile_plans_only_its_client_steps() {
    let profile =
        InstallerProfile::parse(&fixture("neoforge-1.21.1-21.1.265/install_profile.json"))
            .expect("neoforge profile");
    assert_eq!(profile.minecraft, "1.21.1");
    assert_eq!(profile.processors.len(), 10);
    assert_eq!(profile.steps_for(InstallerSide::Client).len(), 6);
    assert_eq!(profile.steps_for(InstallerSide::Server).len(), 9);
    let plan = profile
        .plan(&context(InstallerSide::Client, "1.21.1"))
        .expect("client plan");
    assert_eq!(plan.len(), 6);
    assert!(
        matches!(&plan[0].args[3], PlanArg::Maven(value) if value.contains("neoform")),
        "{:?}",
        plan[0].args
    );
}

#[test]
fn a_game_version_mismatch_is_refused() {
    let profile = InstallerProfile::parse(&fixture("forge-1.20.1-47.2.0/install_profile.json"))
        .expect("forge profile");
    let error = profile
        .plan(&context(InstallerSide::Client, "1.21.1"))
        .expect_err("a 1.20.1 profile must not plan against 1.21.1");
    assert_eq!(
        error.to_string(),
        "installer profile minecraft is invalid: profile is for 1.20.1, not 1.21.1"
    );
}
