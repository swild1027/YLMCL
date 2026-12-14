use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use ylmcl_core::launch::GarbageCollector;
use ylmcl_core::{resolve_legacy_launch_plan, LaunchOptions, LaunchPaths, LaunchPlan};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn normalize_classpath(plan: &LaunchPlan, game: &Path, libraries: &Path) -> Vec<String> {
    plan.classpath
        .iter()
        .map(|path| {
            if let Ok(rel) = path.strip_prefix(libraries) {
                format!("lib:{}", slash(rel))
            } else if let Ok(rel) = path.strip_prefix(game) {
                format!("game:{}", slash(rel))
            } else {
                slash(path)
            }
        })
        .collect()
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].as_str())
}

// The local fixture uses ordinary Windows drive paths. The filesystem
// plan retains canonical paths, but Java must get the ordinary spelling.
fn java_fixture(p: &Path) -> String {
    let path = slash(p);
    path.strip_prefix("//?/").unwrap_or(&path).to_owned()
}

fn normalize_arg(
    arg: &str,
    plan: &LaunchPlan,
    game: &Path,
    libraries: &Path,
    home: &Path,
    temp: &Path,
    classpath: &str,
) -> String {
    if arg.replace('\\', "/") == classpath.replace('\\', "/") {
        return "<CLASSPATH>".to_string();
    }
    let arg = arg.replace('\\', "/");
    let game_dir = java_fixture(game);
    let libraries_dir = java_fixture(libraries);
    let home_dir = java_fixture(home);
    let temp_dir = java_fixture(temp);
    let assets_dir = java_fixture(&game.join("assets"));
    if arg == game_dir || arg == java_fixture(&plan.game_dir) {
        return "<GAME>".to_string();
    }
    if arg == assets_dir {
        return if plan.isolation {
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
    // A clean checkout may not carry an empty fixtures/home directory; create
    // it rather than making the suite depend on one that exists only locally.
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let libraries = game.join("libraries");

    let golden_text = fs::read_to_string(root.join("golden/launch-plans.json")).unwrap();
    let golden: Vec<Value> = serde_json::from_str(&golden_text).unwrap();
    let expected = golden
        .iter()
        .find(|item| item["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("missing golden scenario {name}"));

    let folder = expected["folder"].as_str().unwrap();
    let options = LaunchOptions {
        player_name: "FixturePlayer".to_string(),
        memory_mb: 6144,
        width: 1280,
        height: 720,
        server: Some("example.org:25566".to_string()),
        extra_jvm: Some("-Dfixture.extra=jvm".to_string()),
        extra_game: Some("--fixture-extra game".to_string()),
        ..Default::default()
    };
    let paths = LaunchPaths::new(&game, &home).with_temp_dir(&temp);
    let plan = resolve_legacy_launch_plan(&paths, folder, &options).unwrap_or_else(|e| {
        panic!("resolve {name} failed: {e}");
    });

    assert_eq!(plan.id, expected["id"].as_str().unwrap(), "{name} id");
    assert_eq!(
        plan.main_class,
        expected["mainClass"].as_str().unwrap(),
        "{name} mainClass"
    );
    assert_eq!(
        plan.java_major,
        expected["javaMajor"].as_i64().unwrap() as i32,
        "{name} javaMajor"
    );
    assert_eq!(
        plan.isolation,
        expected["isolation"].as_bool().unwrap(),
        "{name} isolation"
    );
    let actual_game_dir = slash(&plan.game_dir).replace(&slash(&game), "<GAME>");
    assert_eq!(
        actual_game_dir,
        expected["gameDir"].as_str().unwrap(),
        "{name} gameDir"
    );
    assert_eq!(
        plan.jar_id,
        expected["jarId"].as_str().unwrap(),
        "{name} jarId"
    );
    assert_eq!(
        plan.assets_index,
        expected["assetsIndex"].as_str().unwrap(),
        "{name} assetsIndex"
    );

    let expected_cp: Vec<String> = expected["classpath"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        normalize_classpath(&plan, &game, &libraries),
        expected_cp,
        "{name} classpath"
    );

    let assets_arg = arg_value(&plan.game_args, "--assetsDir")
        .unwrap_or_else(|| panic!("{name} missing --assetsDir"));
    assert_eq!(
        Path::new(assets_arg),
        Path::new(&java_fixture(&game.join("assets"))),
        "{name} assets root must be the fixture game root"
    );
    if plan.isolation {
        assert!(
            !Path::new(assets_arg).starts_with(java_fixture(&plan.game_dir)),
            "{name} isolated assets root must not be inside the instance game dir"
        );
    }

    let classpath = plan.classpath_string();
    let normalize_all = |args: &[String]| -> Vec<String> {
        args.iter()
            .map(|arg| normalize_arg(arg, &plan, &game, &libraries, &home, &temp, &classpath))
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
fn a_1024mb_plan_drops_the_version_default_initial_heap() {
    let game = fixtures().join("game");
    let home = fixtures().join("home");
    let temp = fixtures().join("temp");
    let paths = LaunchPaths::new(&game, &home).with_temp_dir(&temp);
    let options = LaunchOptions {
        memory_mb: 1024,
        extra_jvm: None,
        ..Default::default()
    };
    let plan = resolve_legacy_launch_plan(&paths, "26.3", &options).unwrap();
    assert!(plan.jvm_args.iter().any(|arg| arg == "-Xmx1024M"));
    assert!(plan.jvm_args.iter().any(|arg| arg == "-Xms512M"));
    assert!(!plan.jvm_args.iter().any(|arg| arg == "-Xms2G"));
    assert!(!plan.jvm_args.iter().any(|arg| arg == "-Xmx4G"));
    assert_eq!(
        plan.jvm_args
            .iter()
            .filter(|arg| arg.starts_with("-Xmx"))
            .count(),
        1
    );
}

#[test]
fn an_explicit_isolation_decision_moves_only_the_writable_directory() {
    let root = fixtures();
    let game = fs::canonicalize(root.join("game")).unwrap();
    let home_path = root.join("home");
    fs::create_dir_all(&home_path).unwrap();
    let home = fs::canonicalize(&home_path).unwrap();
    let temp_path = root.join("temp");
    fs::create_dir_all(&temp_path).unwrap();
    let temp = fs::canonicalize(&temp_path).unwrap();
    let paths = LaunchPaths::new(&game, &home).with_temp_dir(&temp);

    let mut options = LaunchOptions {
        isolation: Some(false),
        ..LaunchOptions::default()
    };
    let shared = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    options.isolation = Some(true);
    let isolated = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();

    assert!(!shared.isolation);
    assert!(isolated.isolation);
    assert_eq!(shared.game_dir, game);
    assert_eq!(
        isolated.game_dir,
        game.join("versions").join("1.20.1").join("game")
    );
    assert_eq!(
        shared.classpath, isolated.classpath,
        "isolation must not duplicate the shared library classpath"
    );
    assert_eq!(shared.natives_dir, isolated.natives_dir);
    assert_eq!(shared.assets_index, isolated.assets_index);
}

#[test]
fn matches_legacy_launch_plans() {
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
fn an_incomplete_online_identity_is_an_error_not_an_offline_fallback() {
    let paths = LaunchPaths::new(fixtures().join("game"), fixtures().join("home"))
        .with_temp_dir(fixtures().join("temp"));
    for options in [
        LaunchOptions {
            account_type: "microsoft".to_string(),
            access_token: Some("token".to_string()),
            uuid: None,
            ..Default::default()
        },
        LaunchOptions {
            account_type: "microsoft".to_string(),
            access_token: None,
            uuid: Some("069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string()),
            ..Default::default()
        },
    ] {
        let error = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap_err();
        assert!(
            matches!(error, ylmcl_core::PlanError::InvalidIdentity { .. }),
            "{error}"
        );
    }
}

#[test]
fn launch_debug_projections_never_contain_credentials_or_raw_arguments() {
    let options = LaunchOptions {
        account_type: "microsoft".to_string(),
        access_token: Some("MC-SECRET".to_string()),
        uuid: Some("069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string()),
        extra_jvm: Some("-Dsecret=JVM-SECRET".to_string()),
        extra_game: Some("--secret GAME-SECRET".to_string()),
        ..Default::default()
    };
    let profile = ylmcl_core::LaunchProfile {
        access_token: Some("MC-SECRET".to_string()),
        ..Default::default()
    };
    let paths = LaunchPaths::new(fixtures().join("game"), fixtures().join("home"))
        .with_temp_dir(fixtures().join("temp"));
    let plan = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    let rendered = format!("{options:?} {profile:?} {plan:?}");
    for secret in ["MC-SECRET", "JVM-SECRET", "GAME-SECRET"] {
        assert!(!rendered.contains(secret), "{rendered}");
    }
    assert!(rendered.contains("redacted"), "{rendered}");
}

#[test]
fn legacy_heap_is_not_a_distribution_default() {
    let paths = LaunchPaths::new(fixtures().join("game"), fixtures().join("home"));
    let mut options = LaunchOptions {
        extra_jvm: Some("-Xmx6G -XX:MinHeapSize=640M".into()),
        ..Default::default()
    };
    let heaps = |opts: &LaunchOptions| {
        resolve_legacy_launch_plan(&paths, "1.20.1", opts)
            .unwrap()
            .jvm_args
            .into_iter()
            .filter(|s| ylmcl_core::jvm::is_heap(s))
            .collect::<Vec<_>>()
    };
    assert_eq!(heaps(&options), ["-Xmx6G", "-XX:MinHeapSize=640M"]);
    options.memory_mb = 4096;
    assert_eq!(heaps(&options), ["-Xmx4096M", "-XX:MinHeapSize=640M"]);
}

#[test]
fn per_version_arguments_keep_token_boundaries_and_use_the_selected_heap_and_gc() {
    let mut options = LaunchOptions {
        memory_mb: 2304,
        jvm_arguments: Some(vec![
            "-Dlauncher.test=two words".into(),
            "-Xmx8G".into(),
            "-XX:+UseSerialGC".into(),
        ]),
        game_arguments: vec!["--example".into(), "two words".into()],
        garbage_collector: GarbageCollector::StandardG1,
        ..Default::default()
    };
    let paths = LaunchPaths::new(fixtures().join("game"), fixtures().join("home"));
    let plan = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    assert_eq!(arg_value(&plan.game_args, "--example"), Some("two words"));
    assert!(plan
        .jvm_args
        .iter()
        .any(|arg| arg == "-Dlauncher.test=two words"));
    assert_eq!(
        plan.jvm_args
            .iter()
            .filter(|arg| arg.starts_with("-Xmx"))
            .collect::<Vec<_>>(),
        vec!["-Xmx2304M"],
    );
    assert!(plan.jvm_args.iter().any(|arg| arg == "-XX:+UseG1GC"));
    assert!(!plan.jvm_args.iter().any(|arg| arg == "-XX:+UseSerialGC"));

    let manual = vec![
        "-XX:+UseZGC".into(),
        "-XX:+ZGenerational".into(),
        "-XX:ZUncommitDelay=60".into(),
        "-XX:G1ReservePercent=15".into(),
        "-Dlanguage=zh".into(),
    ];
    options.jvm_arguments = Some(manual.clone());
    let g1 = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    assert!(!g1
        .jvm_args
        .iter()
        .any(|a| a.contains("ZGenerational") || a.contains("ZUncommit")));
    options.garbage_collector = GarbageCollector::GenerationalZgc;
    let z = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    assert!(z.jvm_args.contains(&"-XX:+UseZGC".into()));
    assert!(!z
        .jvm_args
        .iter()
        .any(|a| a.contains("G1Reserve") || a.contains("ZGenerational")));
    assert_eq!(options.jvm_arguments, Some(manual));
    options.jvm_arguments = Some(vec!["-XX:MinHeapSize=4G".into()]);
    assert!(resolve_legacy_launch_plan(&paths, "1.20.1", &options).is_err());
    options.jvm_arguments = Some(vec!["-XX:+UseSerialGC".into()]);
    options.garbage_collector = GarbageCollector::Unspecified;
    let plan = resolve_legacy_launch_plan(&paths, "1.20.1", &options).unwrap();
    assert!(!plan.jvm_args.iter().any(|arg| arg == "-XX:+UseG1GC"));
    assert!(plan.jvm_args.iter().any(|arg| arg == "-XX:+UseSerialGC"));
}
