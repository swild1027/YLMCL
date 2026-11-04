//! M3-0 sample guard: the frozen upstream metadata must keep planning into the
//! facts this slice recorded, and the current gaps must stay visible instead of
//! being papered over. No network, no production change.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use ylmcl_core::{
    resolve_install_plan, resolve_instance_document, resolve_legacy_launch_plan, ChecksumPolicy,
    ChecksumRef, InstallRequest, InstanceOverrides, LaunchOptions, LaunchPaths, LaunchProfile,
    LoaderKind, LoaderRegistry, LoaderSelection, PlanError, PlanPaths, PlanWarning,
    RuleEnvironment, VersionGraph,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/m3")
}

fn sample(name: &str) -> Value {
    let path = fixtures().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn request(root_id: &str) -> InstallRequest {
    let base = std::env::temp_dir().join("ylmcl-m3-samples");
    InstallRequest {
        root_id: root_id.to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(base.clone(), base),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    }
}

fn graph(id: &str, json: Value) -> VersionGraph {
    let mut graph = VersionGraph::new();
    graph.insert(id, json).unwrap();
    graph
}

/// Each vanilla sample plans from its own document. The Java major and the
/// legacy argument style come from upstream metadata, not from this repository.
#[test]
fn the_frozen_vanilla_samples_plan_from_their_own_metadata() {
    let cases = [
        (
            "vanilla-1.8.9.json",
            "1.8.9",
            8,
            "1.8",
            "minecraftArguments",
        ),
        ("vanilla-1.20.1.json", "1.20.1", 17, "5", "arguments"),
        ("vanilla-1.21.1.json", "1.21.1", 21, "17", "arguments"),
    ];
    for (file, id, java_major, assets, style) in cases {
        let json = sample(file);
        let document = json.clone();
        let graph = graph(id, document);
        let plan = resolve_install_plan(&graph, &request(id))
            .unwrap_or_else(|error| panic!("{id} plan: {error}"));

        assert_eq!(plan.identity.id, id, "{id} id");
        assert_eq!(plan.identity.loader, LoaderKind::Standard, "{id} loader");
        assert_eq!(plan.java.major, java_major, "{id} java major");
        assert_eq!(plan.identity.assets_index, assets, "{id} asset index");
        assert_eq!(
            plan.client.target.relative.as_str(),
            format!("versions/{id}/{id}.jar"),
            "{id} client target"
        );
        assert!(
            plan.asset_index.is_some(),
            "{id} must keep the declared asset index"
        );

        let warning = plan
            .warnings
            .iter()
            .find(|warning| matches!(warning, PlanWarning::MissingAssetIndex { .. }));
        assert!(
            warning.is_some(),
            "{id} must report that its asset index objects were not supplied"
        );

        // Both argument styles reach the same final game arguments, with every
        // placeholder resolved by the plan and no template left behind.
        assert!(
            plan.game_args.iter().any(|arg| arg == "--username"),
            "{id} game arguments: {:?}",
            plan.game_args
        );
        for arg in &plan.game_args {
            assert!(
                !arg.contains("${"),
                "{id} left an unresolved placeholder in {arg:?}"
            );
        }

        match style {
            "minecraftArguments" => {
                assert!(
                    json.get("minecraftArguments")
                        .and_then(Value::as_str)
                        .is_some(),
                    "{id} must keep its legacy argument template"
                );
                assert!(
                    plan.game_args.iter().any(|arg| arg == "--gameDir"),
                    "{id} legacy arguments must include --gameDir"
                );
            }
            _ => {
                assert!(
                    json.get("arguments").is_some(),
                    "{id} must keep its structured arguments"
                );
            }
        }
    }
}

/// A loader profile inherits from a game version. Core is pure: it must refuse
/// a parent it was never given instead of guessing one.
#[test]
fn a_fabric_profile_without_its_parent_is_refused() {
    let loader_id = "fabric-loader-0.20.1-1.20.1";
    let graph = graph(loader_id, sample("fabric-1.20.1-loader-0.20.1.json"));
    let error = resolve_install_plan(&graph, &request(loader_id)).unwrap_err();
    assert_eq!(
        error,
        PlanError::UnknownVersion("1.20.1".to_string()),
        "the app must fetch the inherited parent before planning"
    );
}

/// With the parent supplied, the profile merges into the inherited
/// main class, Java and client jar. The install plan itself stops on the
/// checksum gap this slice records: the Fabric profile declares no SHA-1 for
/// `net.fabricmc:intermediary`, and the app's `RequireDeclared` policy refuses
/// to invent one.
#[test]
fn a_fabric_profile_with_its_parent_merges_but_the_plan_stops_on_a_checksum_gap() {
    let loader_id = "fabric-loader-0.20.1-1.20.1";
    let mut graph = VersionGraph::new();
    graph
        .insert("1.20.1", sample("vanilla-1.20.1.json"))
        .unwrap();
    graph
        .insert(loader_id, sample("fabric-1.20.1-loader-0.20.1.json"))
        .unwrap();
    let chain = graph.chain(loader_id).unwrap();
    let registry = LoaderRegistry::new();
    let adapter = registry.select(&chain);
    assert_eq!(adapter.kind(), LoaderKind::Fabric);
    let environment = RuleEnvironment::default();
    let parent = adapter.merge(None, chain[1], &environment).unwrap();
    let merged = adapter
        .merge(Some(&parent), chain[0], &environment)
        .unwrap();
    assert_eq!(
        merged.main_class,
        "net.fabricmc.loader.impl.launch.knot.KnotClient"
    );
    assert_eq!(merged.java_major, 17);
    assert_eq!(
        merged.jar_id, "1.20.1",
        "the loader profile has no client download and inherits the parent jar"
    );
    for name in [
        "net.fabricmc:fabric-loader:0.20.1",
        "net.fabricmc:intermediary:1.20.1",
    ] {
        assert!(
            merged.libraries.iter().any(|library| library.name == name),
            "the merged libraries must contain {name}"
        );
    }

    let error = resolve_install_plan(&graph, &request(loader_id)).unwrap_err();
    assert_eq!(
        error,
        PlanError::MissingChecksum {
            path: "net.fabricmc:intermediary:1.20.1".to_string()
        },
        "RequireDeclared must name the artifact whose hash it cannot verify"
    );
}

/// With the sidecar policy, both loader-owned artifacts get a declared
/// checksum source, and the merged document the installer writes is the same
/// document the launch path reads. This is the install/launch fact parity the
/// M3-1 slice requires for inheritance.
#[test]
fn a_fabric_sample_plans_with_sidecars_and_launches_from_the_merged_document() {
    let loader_id = "fabric-loader-0.20.1-1.20.1";
    let mut graph = VersionGraph::new();
    graph
        .insert("1.20.1", sample("vanilla-1.20.1.json"))
        .unwrap();
    graph
        .insert(loader_id, sample("fabric-1.20.1-loader-0.20.1.json"))
        .unwrap();
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(format!(
            "m3-fabric-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    let game = base.join("game");
    let home = base.join("home");
    let temp = base.join("temp");
    let version_dir = game.join("versions").join(loader_id);
    std::fs::create_dir_all(&version_dir).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&temp).unwrap();

    let mut request = request(loader_id);
    request.paths = PlanPaths::new(game.clone(), home.clone()).with_temp_dir(temp.clone());
    request.checksum_policy = ChecksumPolicy::AllowMavenSidecar;
    let plan = resolve_install_plan(&graph, &request).unwrap();
    assert_eq!(plan.identity.loader, LoaderKind::Fabric);
    assert_eq!(plan.java.major, 17);
    assert_eq!(plan.identity.jar_id, "1.20.1");
    for artifact in ["fabric-loader-0.20.1.jar", "intermediary-1.20.1.jar"] {
        let library = plan
            .libraries
            .iter()
            .find(|file| file.target.relative.as_str().ends_with(artifact))
            .unwrap_or_else(|| panic!("missing {artifact} in the install plan"));
        match &library.checksum {
            ChecksumRef::MavenSidecarSha1 { sidecar_url } => assert!(
                sidecar_url.ends_with(&format!("{artifact}.sha1")),
                "{sidecar_url}"
            ),
            other => panic!("{artifact} must use a declared sidecar, got {other:?}"),
        }
    }

    let instance = resolve_instance_document(&graph, &request).unwrap();
    std::fs::write(
        version_dir.join(format!("{loader_id}.json")),
        serde_json::to_vec_pretty(&instance.json).unwrap(),
    )
    .unwrap();

    let paths = LaunchPaths::new(&game, &home).with_temp_dir(&temp);
    let launch = resolve_legacy_launch_plan(&paths, loader_id, &LaunchOptions::default()).unwrap();
    assert_eq!(launch.id, loader_id);
    assert_eq!(launch.main_class, plan.identity.main_class);
    assert_eq!(launch.java_major, plan.java.major);
    assert_eq!(launch.jar_id, plan.identity.jar_id);
    assert_eq!(launch.assets_index, plan.identity.assets_index);
    assert_eq!(
        launch.game_args, plan.game_args,
        "install and launch must consume the same inherited game arguments"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// The matrix may mark download/install verified only with recorded evidence,
/// and no combination may claim a full launch or management stage yet.
#[test]
fn the_support_matrix_claims_no_unproven_runtime_stage() {
    let matrix = sample("support-matrix.json");
    let combinations = matrix["combinations"].as_array().unwrap();
    for expected in [
        "vanilla-1.8.9-java8",
        "vanilla-1.20.1-java17",
        "vanilla-1.21.1-java21",
        "fabric-1.20.1-loader-0.20.1",
    ] {
        assert!(
            combinations
                .iter()
                .any(|combination| combination["combination"] == expected),
            "the frozen M3 combination {expected} is missing"
        );
    }
    for combination in combinations {
        let name = combination["combination"].as_str().unwrap();
        for stage in ["download", "install"] {
            let status = combination["stages"][stage].as_str().unwrap();
            assert!(
                matches!(status, "unverified" | "verified"),
                "{name} {stage} has an unknown status {status}"
            );
        }
        for stage in ["launch", "management"] {
            let status = combination["stages"][stage].as_str().unwrap();
            assert_ne!(
                status, "verified",
                "{name} must not claim {stage} before playable/relaunch evidence"
            );
        }
        assert!(
            combination["gaps"]
                .as_array()
                .is_some_and(|gaps| !gaps.is_empty()),
            "{name} must name its current gap"
        );
    }
}
