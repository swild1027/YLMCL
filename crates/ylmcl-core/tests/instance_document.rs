use serde_json::json;
use ylmcl_core::{
    resolve_instance_document, ChecksumPolicy, InstallRequest, InstanceOverrides, LaunchProfile,
    LoaderSelection, PlanPaths, RuleEnvironment, VersionGraph,
};

fn request() -> InstallRequest {
    InstallRequest {
        root_id: "testpack".to_string(),
        environment: RuleEnvironment::default(),
        paths: PlanPaths::new("C:/game", "C:/home"),
        instance: InstanceOverrides::default(),
        checksum_policy: ChecksumPolicy::AllowMavenSidecar,
        loader: LoaderSelection::Auto,
        launch: LaunchProfile::default(),
    }
}

fn graph() -> VersionGraph {
    let mut graph = VersionGraph::new();
    graph
        .insert(
            "parent",
            json!({
                "id": "parent",
                "type": "release",
                "mainClass": "net.minecraft.client.main.Main",
                "assets": "5",
                "assetIndex": { "id": "5", "sha1": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "size": 1, "url": "https://example.invalid/5.json" },
                "downloads": { "client": { "sha1": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "size": 10, "url": "https://example.invalid/client.jar" } },
                "libraries": [
                    { "name": "org.example:shared:1.0", "downloads": { "artifact": { "path": "org/example/shared/1.0/shared-1.0.jar", "sha1": "cccccccccccccccccccccccccccccccccccccccc", "size": 2, "url": "https://example.invalid/shared.jar" } } },
                    { "name": "org.example:parent-only:1.0", "downloads": { "artifact": { "path": "org/example/parent-only/1.0/parent-only-1.0.jar", "sha1": "dddddddddddddddddddddddddddddddddddddddd", "size": 2, "url": "https://example.invalid/parent.jar" } } }
                ],
                "arguments": { "game": ["--parent"], "jvm": ["-Dparent=1"] }
            }),
        )
        .unwrap();
    graph
        .insert(
            "testpack",
            json!({
                "id": "testpack",
                "inheritsFrom": "parent",
                "mainClass": "net.minecraftforge.client.launch.Bootstrap",
                "libraries": [
                    { "name": "org.example:shared:1.0", "downloads": { "artifact": { "path": "org/example/shared/1.0/shared-1.0.jar", "sha1": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "size": 2, "url": "https://example.invalid/shared-child.jar" } } },
                    { "name": "org.example:child-only:1.0", "downloads": { "artifact": { "path": "org/example/child-only/1.0/child-only-1.0.jar", "sha1": "ffffffffffffffffffffffffffffffffffffffff", "size": 2, "url": "https://example.invalid/child.jar" } } }
                ],
                "arguments": { "game": ["--child"], "jvm": ["-Dchild=1"] }
            }),
        )
        .unwrap();
    graph
}

#[test]
fn standalone_document_matches_effective_version() {
    let request = request();
    let document = resolve_instance_document(&graph(), &request).unwrap();

    assert_eq!(
        document.relative.as_str(),
        "versions/testpack/testpack.json"
    );
    assert!(
        document.json.get("inheritsFrom").is_none(),
        "standalone must not inherit"
    );

    let libraries = document.json["libraries"].as_array().unwrap();
    assert_eq!(
        libraries.len(),
        3,
        "parent-only, child-only and one deduplicated shared library"
    );
    let shared = libraries
        .iter()
        .find(|lib| lib["name"] == "org.example:shared:1.0")
        .unwrap();
    assert_eq!(
        shared["downloads"]["artifact"]["url"], "https://example.invalid/shared-child.jar",
        "child library must win"
    );

    assert_eq!(
        document.json["arguments"]["game"],
        json!(["--parent", "--child"])
    );
    assert_eq!(
        document.json["arguments"]["jvm"],
        json!(["-Dparent=1", "-Dchild=1"])
    );
    assert_eq!(
        document.json["mainClass"],
        "net.minecraftforge.client.launch.Bootstrap"
    );
    assert_eq!(document.json["jar"], "parent");
    assert_eq!(
        document.json["downloads"]["client"]["url"],
        "https://example.invalid/client.jar"
    );
    assert_eq!(document.json["assetIndex"]["id"], "5");
}

#[test]
fn standalone_document_uses_folder_for_id_and_rejects_no_main_class() {
    let request = request();
    let document = resolve_instance_document(&graph(), &request).unwrap();
    assert_eq!(document.json["id"], "testpack");

    let mut empty = VersionGraph::new();
    empty
        .insert("testpack", json!({ "id": "testpack" }))
        .unwrap();
    let error = resolve_instance_document(&empty, &request).unwrap_err();
    assert!(matches!(
        error,
        ylmcl_core::InstallPlanError::MissingMainClass(_)
    ));
}
