use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ylmcl_core::{build_classpath_with, LaunchPaths, LaunchPlan, Library};

fn scratch_dir() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp");
    fs::create_dir_all(&base).unwrap();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("classpath-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn library(name: &str, relative_path: &str, is_native: bool, native_key: Option<&str>) -> Library {
    Library {
        name: name.to_string(),
        relative_path: relative_path.to_string(),
        url: None,
        sha1: None,
        size: 0,
        is_native,
        native_key: native_key.map(str::to_string),
        extract_exclude: Vec::new(),
    }
}

fn native_path(relative: &str) -> PathBuf {
    PathBuf::from(relative.replace('/', "\\"))
}

#[test]
fn build_classpath_with_is_reachable_from_outside_the_crate() {
    let dir = scratch_dir();
    let game = dir.join("game");
    let home = dir.join("home");
    let libraries = game.join("libraries");
    let relative = "com/example/lib/1.0/lib-1.0.jar";
    let jar = libraries.join(native_path(relative));
    fs::create_dir_all(jar.parent().unwrap()).unwrap();
    fs::write(&jar, b"jar").unwrap();
    let native_relative = "com/example/native/1.0/native-1.0-natives-windows.jar";
    let native_jar = libraries.join(native_path(native_relative));
    fs::create_dir_all(native_jar.parent().unwrap()).unwrap();
    fs::write(&native_jar, b"native").unwrap();
    let client_jar = game.join("versions/1.8.9/1.8.9.jar");
    fs::create_dir_all(client_jar.parent().unwrap()).unwrap();
    fs::write(&client_jar, b"client").unwrap();

    let paths = LaunchPaths::new(&game, &home);
    let libs = vec![
        library("com.example:lib:1.0", relative, false, None),
        library(
            "com.example:native:1.0:natives-windows",
            native_relative,
            true,
            Some("natives-windows"),
        ),
    ];
    let classpath = build_classpath_with(&paths, &libs, &[], &client_jar, &|path: &Path| {
        path.exists()
    })
    .unwrap();
    assert_eq!(classpath, vec![jar, client_jar.clone()]);

    let mut plan = LaunchPlan {
        compatible_java_majors: Vec::new(),
        folder: "1.8.9".to_string(),
        id: "1.8.9".to_string(),
        main_class: "net.minecraft.client.main.Main".to_string(),
        java_major: 8,
        isolation: false,
        game_dir: game.clone(),
        jar_id: "1.8.9".to_string(),
        assets_index: "1.8".to_string(),
        classpath: vec![
            game.join("libraries/com/example/lib/1.0/lib-1.0.jar"),
            game.join("libraries/com/example/missing/1.0/missing-1.0.jar"),
        ],
        jvm_args: Vec::new(),
        game_args: Vec::new(),
        natives_dir: game.join("natives"),
        native_archives: Vec::new(),
        client_jar,
    };
    plan.retain_existing();
    assert_eq!(plan.classpath.len(), 1);
    assert!(plan.classpath[0].exists());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_unsafe_relative_path_is_rejected_on_the_launch_side_too() {
    let dir = scratch_dir();
    let paths = LaunchPaths::new(dir.join("game"), dir.join("home"));
    let libs = vec![library(
        "com.example:escape:1.0",
        "../../outside/escape-1.0.jar",
        false,
        None,
    )];
    let error = build_classpath_with(
        &paths,
        &libs,
        &[],
        &dir.join("game/versions/1.8.9/1.8.9.jar"),
        &|_| true,
    )
    .unwrap_err();
    assert!(matches!(error, ylmcl_core::PlanError::UnsafePath { .. }));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn classpath_accepts_matching_native_artifacts_in_both_coordinate_forms() {
    let root = std::env::temp_dir();
    let paths = LaunchPaths::new(&root, &root);
    for args in [
        vec![],
        vec![serde_json::json!(
            "-Djava.library.path=${natives_directory}/java"
        )],
    ] {
        for (artifact, explicit) in [
            ("org.lwjgl:lwjgl-natives-windows:3.3.3", false),
            ("org.lwjgl:lwjgl:3.3.3:natives-windows", true),
        ] {
            let libs = vec![
                library(artifact, "win64.jar", explicit, None),
                library(
                    "org.lwjgl:lwjgl-natives-windows-x86:3.3.3",
                    "wrong-x86.jar",
                    false,
                    None,
                ),
                library(
                    "org.lwjgl:lwjgl:3.3.3:natives-windows-arm64",
                    "wrong-arm.jar",
                    false,
                    None,
                ),
                library(
                    "org.lwjgl:lwjgl-natives-linux:3.3.3",
                    "wrong-os.jar",
                    false,
                    None,
                ),
                library("other:some-natives-common:1", "portable.jar", false, None),
            ];
            let cp = build_classpath_with(&paths, &libs, &args, &root.join("game.jar"), &|_| true)
                .unwrap();
            let names: Vec<_> = cp
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy())
                .collect();
            if explicit && args.is_empty() {
                assert_eq!(
                    names,
                    ["portable.jar", "game.jar"],
                    "legacy extract-only native"
                );
            } else {
                assert_eq!(names, ["win64.jar", "portable.jar", "game.jar"]);
            }
        }
    }
}
