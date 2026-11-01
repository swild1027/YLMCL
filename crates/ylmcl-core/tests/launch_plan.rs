use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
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
    let game_dir = slash(game);
    let libraries_dir = slash(libraries);
    let home_dir = slash(home);
    let temp_dir = slash(temp);
    let assets_dir = slash(&game.join("assets"));
    if arg == game_dir || arg == slash(&plan.game_dir) {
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
        fullscreen: false,
        demo: false,
        server: Some("example.org:25566".to_string()),
        extra_jvm: Some("-Dfixture.extra=jvm".to_string()),
        extra_game: Some("--fixture-extra game".to_string()),
        account_type: "offline".to_string(),
        access_token: None,
        uuid: None,
        client_id: None,
        xuid: None,
        java_major_override: 0,
        authlib_injector_path: None,
        yggdrasil_api_root: None,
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
        game.join("assets"),
        "{name} assets root must be the fixture game root"
    );
    if plan.isolation {
        assert!(
            !Path::new(assets_arg).starts_with(&plan.game_dir),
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
