use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use ylmcl_core::install_plan::{
    apply_asset_index, apply_asset_index_bytes, merge_standard, resolve_install_plan, AssetLayout,
    ChecksumPolicy, ChecksumRef, FileRole, InstallPlan, InstallRequest, InstanceOverrides,
    LaunchProfile, LoaderKind, LoaderRegistry, LoaderSelection, PlanError, PlanPaths, PlanWarning,
    RuleEnvironment, SafeRelativePath, TargetRoot, VersionDocument, VersionGraph,
};
use ylmcl_core::{
    resolve_legacy_launch_plan, resolve_library, LaunchOptions, LaunchPaths, LibraryUrlPolicy,
};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn document(id: &str, json: Value) -> VersionDocument {
    VersionDocument {
        id: id.to_string(),
        json,
    }
}

fn load_graph() -> VersionGraph {
    let versions = fixtures().join("game/versions");
    let mut graph = VersionGraph::new();
    for entry in fs::read_dir(&versions).unwrap() {
        let entry = entry.unwrap();
        if !entry.file_type().unwrap().is_dir() {
            continue;
        }
        for file in fs::read_dir(entry.path()).unwrap() {
            let path = file.unwrap().path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            let json: Value = serde_json::from_str(&text).unwrap();
            let Some(id) = json.get("id").and_then(Value::as_str) else {
                continue;
            };
            let _ = graph.insert(id.to_string(), json);
        }
    }
    graph
}

fn launch_profile() -> LaunchProfile {
    LaunchProfile {
        player_name: "FixturePlayer".to_string(),
        memory_mb: 6144,
        width: 1280,
        height: 720,
        server: Some("example.org:25566".to_string()),
        extra_jvm: Some("-Dfixture.extra=jvm".to_string()),
        extra_game: Some("--fixture-extra game".to_string()),
        ..LaunchProfile::default()
    }
}

fn synthetic_plan(libraries: Value) -> InstallPlan {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let client_hash = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let document = json!({
        "id": "plain",
        "mainClass": "net.minecraft.client.main.Main",
        "type": "release",
        "downloads": {
            "client": {
                "url": "https://example.test/client.jar",
                "sha1": client_hash,
                "size": 1
            }
        },
        "libraries": libraries
    });
    let mut graph = VersionGraph::new();
    graph.insert("plain".to_string(), document).unwrap();
    let request = InstallRequest {
        root_id: "plain".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    resolve_install_plan(&graph, &request).unwrap()
}

fn normalize_classpath(plan: &InstallPlan, game: &Path) -> Vec<String> {
    let libraries = game.join("libraries");
    plan.classpath
        .iter()
        .map(|path| {
            if let Ok(rel) = path.strip_prefix(&libraries) {
                format!("lib:{}", slash(rel))
            } else if let Ok(rel) = path.strip_prefix(game) {
                format!("game:{}", slash(rel))
            } else {
                slash(path)
            }
        })
        .collect()
}

// The local fixture uses ordinary Windows drive paths. The filesystem
// plan retains canonical paths, but Java must get the ordinary spelling.
fn java_fixture(p: &Path) -> String {
    let path = slash(p);
    path.strip_prefix("//?/").unwrap_or(&path).to_owned()
}

fn normalize_arg(
    arg: &str,
    plan: &InstallPlan,
    isolation: bool,
    game: &Path,
    home: &Path,
    temp: &Path,
    classpath: &str,
) -> String {
    if arg.replace('\\', "/") == classpath.replace('\\', "/") {
        return "<CLASSPATH>".to_string();
    }
    let arg = arg.replace('\\', "/");
    let game_dir = java_fixture(game);
    let libraries_dir = java_fixture(&game.join("libraries"));
    let home_dir = java_fixture(home);
    let temp_dir = java_fixture(temp);
    let assets_dir = java_fixture(&game.join("assets"));
    if arg == java_fixture(&plan.layout.game_dir) {
        return "<GAME>".to_string();
    }
    if arg == assets_dir {
        return if isolation {
            "<ASSETS>".to_string()
        } else {
            "<GAME>/assets".to_string()
        };
    }
    arg.replace(&libraries_dir, "<LIBS>")
        .replace(&home_dir, "<ROOT>")
        .replace(&temp_dir, "<TEMP>")
        .replace(&game_dir, "<GAME>")
}

fn assert_scenario(name: &str) {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();

    let golden_text = fs::read_to_string(root.join("golden/launch-plans.json")).unwrap();
    let golden: Vec<Value> = serde_json::from_str(&golden_text).unwrap();
    let expected = golden
        .iter()
        .find(|item| item["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("missing golden scenario {name}"));
    let folder = expected["folder"].as_str().unwrap();
    let isolation = expected["isolation"].as_bool().unwrap();

    let request = InstallRequest {
        root_id: folder.to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides {
            isolation,
            memory_mb: Some(6144),
            ..InstanceOverrides::default()
        },
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let plan = resolve_install_plan(&load_graph(), &request).unwrap_or_else(|e| {
        panic!("resolve {name} failed: {e}");
    });

    assert_eq!(
        plan.identity.id,
        expected["id"].as_str().unwrap(),
        "{name} id"
    );
    assert_eq!(
        plan.identity.main_class,
        expected["mainClass"].as_str().unwrap(),
        "{name} mainClass"
    );
    assert_eq!(
        plan.java.major,
        expected["javaMajor"].as_i64().unwrap() as i32,
        "{name} javaMajor"
    );
    assert_eq!(
        plan.identity.jar_id,
        expected["jarId"].as_str().unwrap(),
        "{name} jarId"
    );
    assert_eq!(
        plan.identity.assets_index,
        expected["assetsIndex"].as_str().unwrap(),
        "{name} assetsIndex"
    );
    let actual_game_dir = slash(&plan.layout.game_dir).replace(&slash(&game), "<GAME>");
    assert_eq!(
        actual_game_dir,
        expected["gameDir"].as_str().unwrap(),
        "{name} gameDir"
    );
    let assets_arg = plan
        .game_args
        .windows(2)
        .find(|pair| pair[0] == "--assetsDir")
        .map(|pair| pair[1].as_str())
        .unwrap_or_else(|| panic!("{name} missing --assetsDir"));
    assert_eq!(
        Path::new(assets_arg),
        Path::new(&java_fixture(&game.join("assets"))),
        "{name} assets root must be the fixture game root"
    );

    let expected_cp: Vec<String> = expected["classpath"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        normalize_classpath(&plan, &game),
        expected_cp,
        "{name} classpath"
    );

    let classpath = plan.classpath_string();
    let normalize_all = |args: &[String]| -> Vec<String> {
        args.iter()
            .map(|arg| normalize_arg(arg, &plan, isolation, &game, &home, &temp, &classpath))
            .collect()
    };

    let expected_jvm: Vec<String> = expected["jvmArgs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        normalize_all(&plan.jvm_args),
        expected_jvm,
        "{name} jvmArgs"
    );

    let expected_game: Vec<String> = expected["gameArgs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        normalize_all(&plan.game_args),
        expected_game,
        "{name} gameArgs"
    );
}

#[test]
fn late_instance_heap_precedes_only_the_fallback_budget() {
    let mut request = InstallRequest {
        root_id: "26.3".into(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(fixtures().join("game"), fixtures().join("home")),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let graph = load_graph();
    let heaps = |req: &InstallRequest| {
        resolve_install_plan(&graph, req)
            .unwrap()
            .jvm_args
            .into_iter()
            .filter(|s| ylmcl_core::jvm::is_heap(s))
            .collect::<Vec<_>>()
    };
    request.instance.extra_jvm = vec!["-XX:MaxHeapSize=6400M".into()];
    assert_eq!(heaps(&request), ["-XX:MaxHeapSize=6400M"]);
    request.instance.extra_jvm = vec!["-Xms5G".into()];
    assert_eq!(heaps(&request), ["-Xmx5120M", "-Xms5G"]);
    request.instance.memory_mb = Some(4096);
    assert!(resolve_install_plan(&graph, &request).is_err());
    request.instance.extra_jvm = vec!["-Xmx6G".into()];
    assert_eq!(heaps(&request), ["-Xmx4096M", "-Xms512M"]);
}

#[test]
fn applies_default_user_jvm_with_a_single_collector() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();

    let request = InstallRequest {
        root_id: "26.3".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let plan = resolve_install_plan(&load_graph(), &request).unwrap();

    let zgc = plan
        .jvm_args
        .iter()
        .filter(|arg| arg.as_str() == "-XX:+UseZGC")
        .count();
    let g1 = plan
        .jvm_args
        .iter()
        .filter(|arg| arg.as_str() == "-XX:+UseG1GC")
        .count();
    assert_eq!(
        zgc, 1,
        "Windows 10.0.22631 must select ZGC: {:?}",
        plan.jvm_args
    );
    assert_eq!(g1, 0, "G1 must not also be enabled: {:?}", plan.jvm_args);
    assert!(plan.jvm_args.iter().any(|arg| arg.starts_with("-Xms")));
    assert!(plan.jvm_args.iter().any(|arg| arg.starts_with("-Xmx")));
    assert!(plan
        .jvm_args
        .iter()
        .any(|arg| arg == "-XX:+UseStringDeduplication"));
    assert!(plan.jvm_args.iter().any(|arg| arg == "-XX:+AlwaysPreTouch"));
}

#[test]
fn conflicting_gc_flags_are_rejected() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();

    let mut graph = VersionGraph::new();
    graph
        .insert(
            "conflict",
            json!({
                "id": "conflict",
                "mainClass": "example.Main",
                "javaVersion": {"majorVersion": 17},
                "downloads": {
                    "client": {
                        "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        "size": 1,
                        "url": "https://example/client.jar"
                    }
                },
                "arguments": {
                    "jvm": ["-XX:+UseZGC", "-XX:+UseG1GC"],
                    "game": ["--version", "${version_name}"]
                }
            }),
        )
        .unwrap();

    let request = InstallRequest {
        root_id: "conflict".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    };
    let error = resolve_install_plan(&graph, &request).unwrap_err();
    assert!(
        matches!(error, PlanError::ConflictingGc(ref id) if id == "conflict"),
        "unexpected error: {error:?}"
    );
}

#[test]
fn rejects_unsafe_relative_paths() {
    for value in [
        "",
        "../evil",
        "a/../../b",
        "/abs",
        "C:/windows",
        "\\\\server\\share",
        "a//b",
        "a/ b",
        "CON",
        "com1.txt",
        "trailing.",
        "trailing ",
        "a\\b",
    ] {
        assert!(
            SafeRelativePath::parse(value).is_err(),
            "expected rejection for {value:?}"
        );
    }
    assert_eq!(
        SafeRelativePath::parse("versions/26.2-Fabric 0.19.5/26.2-Fabric 0.19.5.jar")
            .unwrap()
            .as_str(),
        "versions/26.2-Fabric 0.19.5/26.2-Fabric 0.19.5.jar"
    );
    assert!(ylmcl_core::install_plan::InstallTarget::new(TargetRoot::GameDir, "../x").is_err());
}

#[test]
fn selects_loader_adapter_by_document_content() {
    let forge = document(
        "forge",
        json!({
            "id": "forge",
            "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "libraries": [{"name": "net.minecraftforge:forge:47.4.10"}]
        }),
    );
    let neoforge = document(
        "neoforge",
        json!({
            "id": "neoforge",
            "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "libraries": [{"name": "net.neoforged:neoforge:21.1.215"}]
        }),
    );
    let fabric = document(
        "fabric",
        json!({"id": "fabric", "libraries": [{"name": "net.fabricmc:fabric-loader:0.19.5"}]}),
    );
    let plain = document(
        "plain",
        json!({"id": "plain", "mainClass": "net.minecraft.client.main.Main"}),
    );
    let registry = LoaderRegistry::new();
    assert_eq!(registry.select(&[&forge]).kind(), LoaderKind::Forge);
    assert_eq!(registry.select(&[&neoforge]).kind(), LoaderKind::NeoForge);
    assert_eq!(registry.select(&[&fabric]).kind(), LoaderKind::Fabric);
    assert_eq!(registry.select(&[&plain]).kind(), LoaderKind::Standard);
}

#[test]
fn merges_parent_first_and_replaces_libraries_in_place() {
    let parent = document(
        "parent",
        json!({
            "id": "parent",
            "mainClass": "Parent",
            "arguments": {
                "game": ["--parent"],
                "jvm": ["-Dparent=1"],
                "default-user-jvm": ["-Dparent.default=1"]
            },
            "libraries": [
                {"name": "g:a:1", "downloads": {"artifact": {"path": "g/a/1/a-1.jar", "url": "https://example/a"}}},
                {"name": "g:b:1", "downloads": {"artifact": {"path": "g/b/1/b-1.jar", "url": "https://example/b"}}}
            ]
        }),
    );
    let child = document(
        "child",
        json!({
            "id": "child",
            "inheritsFrom": "parent",
            "arguments": {
                "game": ["--child"],
                "jvm": ["-Dchild=1"],
                "default-user-jvm": ["-Dchild.default=1"]
            },
            "libraries": [
                {"name": "g:b:1", "downloads": {"artifact": {"path": "g/b/1/b-1.jar", "url": "https://example/b2"}}},
                {"name": "g:c:1", "downloads": {"artifact": {"path": "g/c/1/c-1.jar", "url": "https://example/c"}}}
            ]
        }),
    );
    let parent_merged = merge_standard(None, &parent, &RuleEnvironment::default()).unwrap();
    let merged = merge_standard(Some(&parent_merged), &child, &RuleEnvironment::default()).unwrap();
    let names: Vec<&str> = merged.libraries.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, vec!["g:a:1", "g:b:1", "g:c:1"]);
    assert_eq!(
        merged.libraries[1].url.as_deref(),
        Some("https://example/b2")
    );
    assert_eq!(merged.game_arguments[0], "--parent");
    assert_eq!(merged.game_arguments[1], "--child");
    assert_eq!(merged.jvm_arguments[0], "-Dparent=1");
    assert_eq!(merged.jvm_arguments[1], "-Dchild=1");
    assert_eq!(merged.default_user_jvm_arguments[0], "-Dparent.default=1");
    assert_eq!(merged.default_user_jvm_arguments[1], "-Dchild.default=1");
}

#[test]
fn matches_golden_install_plans() {
    for name in [
        "vanilla-1.20.1",
        "forge-1.20.1-47.4.10",
        "fabric-26.2-0.19.5",
        "modpack-atm10",
        "modpack-overlay-fabulously-optimized",
    ] {
        assert_scenario(name);
    }
}

#[test]
fn name_only_library_is_installed_by_neither_side_but_launched() {
    // A library item with only a Maven coordinate has no artifact download.
    // The installer must not invent a file, while the launcher still has to
    // put the coordinate on the classpath (the jar may have been placed there
    // by a loader or a user). This difference is intentional: do not "fix" it
    // by making the installer download a guessed artifact.
    let libraries = json!([
        { "name": "org.scala-lang:scala-library:2.11.1" }
    ]);
    let install_plan = synthetic_plan(libraries.clone());
    assert!(install_plan
        .classpath
        .iter()
        .any(|path| path.ends_with("scala-library-2.11.1.jar")));
    assert!(
        !install_plan.libraries.iter().any(|file| file
            .target
            .relative
            .as_str()
            .contains("scala-library")),
        "install must not download a library without a declared artifact"
    );

    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    fs::create_dir_all(&base).unwrap();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let game = base.join(format!("name-only-{}-{nanos}", std::process::id()));
    let home = game.join("home");
    let version_dir = game.join("versions/plain");
    fs::create_dir_all(&version_dir).unwrap();
    fs::create_dir_all(&home).unwrap();
    let document = json!({
        "id": "plain",
        "mainClass": "net.minecraft.client.main.Main",
        "type": "release",
        "downloads": {
            "client": {
                "url": "https://example.test/client.jar",
                "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "size": 1
            }
        },
        "libraries": libraries.clone()
    });
    fs::write(
        version_dir.join("plain.json"),
        serde_json::to_vec_pretty(&document).unwrap(),
    )
    .unwrap();

    let paths = LaunchPaths::new(&game, &home);
    let launch_plan =
        resolve_legacy_launch_plan(&paths, "plain", &LaunchOptions::default()).unwrap();
    let expected = game
        .join("libraries")
        .join("org/scala-lang/scala-library/2.11.1/scala-library-2.11.1.jar".replace('/', "\\"));
    assert!(
        launch_plan.classpath.contains(&expected),
        "launch must keep the name-only coordinate on the classpath"
    );

    let item = &libraries[0];
    let resolved = resolve_library(
        item,
        &RuleEnvironment::default(),
        &LibraryUrlPolicy::default(),
    )
    .unwrap()
    .expect("the name-only item is allowed");
    assert!(
        resolved.url.is_none(),
        "a name-only item must not acquire a made-up URL"
    );
    fs::remove_dir_all(&game).unwrap();
}

#[test]
fn classifier_only_native_libraries_do_not_add_a_base_artifact() {
    let plan = synthetic_plan(json!([
        {
            "name": "net.java.jinput:jinput:2.0.5",
            "downloads": {
                "artifact": {
                    "path": "net/java/jinput/jinput/2.0.5/jinput-2.0.5.jar",
                    "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size": 1,
                    "url": "https://example.test/jinput-2.0.5.jar"
                }
            }
        },
        {
            "name": "net.java.jinput:jinput-platform:2.0.5",
            "downloads": {
                "classifiers": {
                    "natives-windows": {
                        "path": "net/java/jinput/jinput-platform/2.0.5/jinput-platform-2.0.5-natives-windows.jar",
                        "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                        "size": 1,
                        "url": "https://example.test/jinput-platform-natives-windows.jar"
                    }
                }
            },
            "natives": { "windows": "natives-windows" }
        }
    ]));

    assert!(
        !plan.libraries.iter().any(|file| file
            .target
            .relative
            .as_str()
            .ends_with("jinput-platform-2.0.5.jar")),
        "a classifier-only library must not fabricate a base artifact"
    );
    assert!(
        plan.natives.iter().any(|file| file
            .archive
            .target
            .relative
            .as_str()
            .ends_with("jinput-platform-2.0.5-natives-windows.jar")),
        "the windows classifier must still be extracted"
    );
}

#[test]
fn fabric_requires_sidecar_checksum_only_when_allowed() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let base = InstallRequest {
        root_id: "26.2-Fabric 0.19.5".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let graph = load_graph();
    let error = resolve_install_plan(&graph, &base).unwrap_err();
    assert!(
        matches!(error, PlanError::MissingChecksum { .. }),
        "{error}"
    );
    let mut allowed = base;
    allowed.checksum_policy = ChecksumPolicy::AllowMavenSidecar;
    let plan = resolve_install_plan(&graph, &allowed).unwrap();
    let loader = plan
        .libraries
        .iter()
        .find(|file| file.target.relative.as_str().contains("fabric-loader"))
        .unwrap();
    match &loader.checksum {
        ChecksumRef::MavenSidecarSha1 { sidecar_url } => {
            assert!(
                sidecar_url.ends_with("fabric-loader-0.19.5.jar.sha1"),
                "{sidecar_url}"
            );
        }
        other => panic!("expected sidecar checksum, got {other:?}"),
    }
}

#[test]
fn preserves_modern_forge_module_arguments() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();

    let mut graph = VersionGraph::new();
    graph
        .insert(
            "gtnh-test",
            json!({
                "id": "gtnh-test",
                "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
                "assets": "5",
                "arguments": {
                    "jvm": [
                        "-p", "${library_directory}/cpw/mods/bootstraplauncher/1.1.2/bootstraplauncher-1.1.2.jar",
                        "--add-modules", "ALL-MODULE-PATH",
                        "--add-opens", "java.base/java.util.jar=cpw.mods.securejarhandler",
                        "--add-exports", "java.base/sun.security.util=cpw.mods.securejarhandler",
                        "-Djava.library.path=${natives_directory}",
                        "-cp", "${classpath}"
                    ],
                    "game": ["--launchTarget", "forgeclient"]
                },
                "downloads": {"client": {"url": "https://example/client.jar", "sha1": "0123456789abcdef0123456789abcdef01234567", "size": 123}},
                "libraries": []
            }),
        )
        .unwrap();

    let request = InstallRequest {
        root_id: "gtnh-test".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides {
            extra_jvm: vec!["-Dinstance.extra=jvm".to_string()],
            ..InstanceOverrides::default()
        },
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let plan = resolve_install_plan(&graph, &request).unwrap();
    let jvm = &plan.jvm_args;
    let p = jvm.iter().position(|a| a == "-p").expect("missing -p");
    assert!(jvm[p + 1].ends_with("bootstraplauncher-1.1.2.jar"));
    let modules = jvm.iter().position(|a| a == "--add-modules").unwrap();
    assert_eq!(jvm[modules + 1], "ALL-MODULE-PATH");
    let opens = jvm.iter().position(|a| a == "--add-opens").unwrap();
    assert_eq!(
        jvm[opens + 1],
        "java.base/java.util.jar=cpw.mods.securejarhandler"
    );
    let exports = jvm.iter().position(|a| a == "--add-exports").unwrap();
    assert_eq!(
        jvm[exports + 1],
        "java.base/sun.security.util=cpw.mods.securejarhandler"
    );
    assert_eq!(jvm.last().map(String::as_str), Some("-Dinstance.extra=jvm"));
}

#[test]
fn asset_index_objects_become_deterministic_downloads() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();

    let hash_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let hash_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let index = json!({
        "objects": {
            "minecraft/sounds/a.ogg": {"hash": hash_a.to_uppercase(), "size": 11},
            "minecraft/textures/b.png": {"hash": hash_b, "size": 22}
        }
    });
    let mut graph = load_graph();
    graph.insert_asset_index("5", index).unwrap();

    let request = InstallRequest {
        root_id: "1.20.1".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let plan = resolve_install_plan(&graph, &request).unwrap();
    assert_eq!(plan.assets.layout, AssetLayout::Objects);
    assert_eq!(plan.assets.objects.len(), 2);
    assert!(!plan
        .warnings
        .iter()
        .any(|warning| matches!(warning, PlanWarning::MissingAssetObjects)));

    let asset = plan
        .assets
        .objects
        .iter()
        .find(|a| a.virtual_path == "minecraft/sounds/a.ogg")
        .unwrap();
    assert_eq!(asset.sha1, [0xaa; 20]);
    assert_eq!(
        asset.download_url(Some("https://example.invalid/mirror/")),
        format!("https://example.invalid/mirror/aa/{hash_a}")
    );
    let files: Vec<_> = plan.download_files().collect();
    let asset_objects: Vec<_> = files
        .iter()
        .filter(|file| file.role == FileRole::AssetObject)
        .collect();
    assert_eq!(asset_objects.len(), 2);
    let first = asset_objects
        .iter()
        .find(|file| file.target.relative.as_str() == format!("objects/aa/{hash_a}"))
        .unwrap();
    assert_eq!(first.size, Some(11));
    assert_eq!(
        first.sources[0].url,
        format!("https://resources.download.minecraft.net/aa/{hash_a}")
    );
    assert_eq!(
        first.checksum,
        ChecksumRef::Sha1 {
            hex: hash_a.to_string()
        }
    );

    let index = files
        .iter()
        .find(|file| file.role == FileRole::AssetIndex)
        .unwrap();
    assert_eq!(index.target.relative.as_str(), "indexes/5.json");
}

#[test]
fn invalid_asset_hash_is_skipped_with_a_warning() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let request = InstallRequest {
        root_id: "1.20.1".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let mut plan = resolve_install_plan(&load_graph(), &request).unwrap();
    let good_hash = "dddddddddddddddddddddddddddddddddddddddd";
    let index = json!({
        "objects": {
            "bad/file": {"hash": "later", "size": 1},
            "good/file": {"hash": good_hash, "size": 2}
        }
    });
    apply_asset_index(&mut plan, &index).unwrap();
    assert_eq!(plan.assets.objects.len(), 1);
    assert_eq!(plan.assets.objects[0].virtual_path, "good/file");
    assert!(plan.warnings.iter().any(|warning| matches!(
        warning,
        PlanWarning::InvalidAssetHash { path, hash }
            if path == "bad/file" && hash == "later"
    )));
}

#[test]
fn asset_index_wire_parser_preserves_layout_order_and_lenient_inputs() {
    let digest = "0123456789AbCdEf0123456789AbCdEf01234567";
    let plan = synthetic_plan(json!([]));
    for bytes in [
        format!(
            r#"{{"virtual":true,"map_to_resources":true,"objects":{{"z/file":{{"hash":"{digest}","size":2}},"\u97f3/file":{{"hash":"{digest}"}},"a/file":{{"hash":"{digest}","size":1}},"invalid":{{"hash":"xyz"}},"skip":{{"hash":"x"}}}}}}"#
        ),
        format!(
            r#"{{"map_to_resources":true,"objects":{{"a/file":{{"hash":null,"hash":"{digest}","size":1}},"b/file":{{"hash":"{digest}","size":-1,"extra":true}},"ignored":["{digest}",2]}},"extension":{{}}}}"#
        ),
        format!(
            r#"{{"objects":{{"same":{{"hash":"{digest}","size":1}},"same":{{"hash":"{digest}","size":2}}}}}}"#
        ),
        format!(
            r#"{{"objects":{{"old":{{"hash":"{digest}"}}}},"objects":{{"new":{{"hash":"{digest}"}}}}}}"#
        ),
        format!(r#"[true,false,{{"not-an-object":{{"hash":"{digest}"}}}}]"#),
        r#"{"virtual":"true","objects":[{"hash":"xyz"}]}"#.into(),
        r#"{"objects":null}"#.into(),
    ] {
        let mut legacy = plan.clone();
        let mut direct = plan.clone();
        let value = serde_json::from_str(&bytes).unwrap();
        apply_asset_index(&mut legacy, &value).unwrap();
        apply_asset_index_bytes(&mut direct, bytes.as_bytes()).unwrap();
        assert_eq!(direct.assets, legacy.assets, "{bytes}");
        assert_eq!(direct.warnings, legacy.warnings, "{bytes}");
    }
}

#[test]
fn an_unreadable_index_does_not_replace_the_previous_assets() {
    let mut plan = synthetic_plan(json!([]));
    let good = br#"{"objects":{"a":{"hash":"0123456789abcdef0123456789abcdef01234567"}}}"#;
    apply_asset_index_bytes(&mut plan, good).unwrap();
    let before = plan.clone();
    for invalid in [b"{".as_slice(), br#"{"unknown":1e9999}"#.as_slice()] {
        assert!(apply_asset_index_bytes(&mut plan, invalid).is_err());
        assert_eq!(plan.assets, before.assets);
        assert_eq!(plan.warnings, before.warnings);
    }
}

#[test]
fn missing_asset_index_is_reported() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let text = fs::read_to_string(root.join("game/versions/1.20.1/1.20.1.json")).unwrap();
    let document: Value = serde_json::from_str(&text).unwrap();
    let mut graph = VersionGraph::new();
    graph.insert("1.20.1".to_string(), document).unwrap();
    let request = InstallRequest {
        root_id: "1.20.1".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let plan = resolve_install_plan(&graph, &request).unwrap();
    assert!(plan.assets.objects.is_empty());
    assert!(plan.warnings.iter().any(|warning| matches!(
        warning,
        PlanWarning::MissingAssetIndex { id } if id == "5"
    )));
}

#[test]
fn library_url_fallback_does_not_require_fabric_or_quilt_name() {
    let lib_hash = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let plan = synthetic_plan(json!([{
        "name": "com.example:demo:1.0",
        "downloads": {
            "artifact": {
                "path": "com/example/demo/1.0/demo-1.0.jar",
                "sha1": lib_hash,
                "size": 2
            }
        }
    }]));
    let library = plan
        .libraries
        .iter()
        .find(|file| file.target.relative.as_str().ends_with("demo-1.0.jar"))
        .expect("library was not planned");
    assert_eq!(
        library.sources[0].url,
        "https://libraries.minecraft.net/com/example/demo/1.0/demo-1.0.jar"
    );
}

#[test]
fn library_item_url_wins_over_the_default_maven_base() {
    let lib_hash = "cccccccccccccccccccccccccccccccccccccccc";
    let plan = synthetic_plan(json!([{
        "name": "com.example:demo:1.0",
        "url": "https://repo.example/",
        "downloads": {
            "artifact": {
                "path": "com/example/demo/1.0/demo-1.0.jar",
                "sha1": lib_hash,
                "size": 2
            }
        }
    }]));
    let library = plan
        .libraries
        .iter()
        .find(|file| file.target.relative.as_str().ends_with("demo-1.0.jar"))
        .expect("library was not planned");
    assert_eq!(
        library.sources[0].url,
        "https://repo.example/com/example/demo/1.0/demo-1.0.jar"
    );
}

#[test]
fn legacy_asset_indexes_switch_to_virtual_or_resource_layout() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    // See launch_plan.rs: a clean checkout may not carry fixtures/home.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let request = InstallRequest {
        root_id: "1.20.1".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new(&game, &home).with_temp_dir(&temp),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::RequireDeclared,
        loader: LoaderSelection::Auto,
        launch: launch_profile(),
    };
    let mut plan = resolve_install_plan(&load_graph(), &request).unwrap();
    let hash = "cccccccccccccccccccccccccccccccccccccccc";
    let virtual_index = json!({
        "virtual": true,
        "objects": {"lang/en_us.lang": {"hash": hash, "size": 3}}
    });
    apply_asset_index(&mut plan, &virtual_index).unwrap();
    assert_eq!(
        plan.assets.layout,
        AssetLayout::Virtual {
            assets_id: "5".to_string()
        }
    );
    assert_eq!(plan.assets.objects.len(), 1);
    assert_eq!(plan.assets.objects[0].virtual_path, "lang/en_us.lang");

    let resources_index = json!({
        "map_to_resources": true,
        "objects": {"lang/en_us.lang": {"hash": hash, "size": 3}}
    });
    apply_asset_index(&mut plan, &resources_index).unwrap();
    assert_eq!(plan.assets.layout, AssetLayout::MapToResources);
}
