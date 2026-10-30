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

#[test]
fn libraries_of_two_versions_are_both_kept_in_the_instance_document() {
    // 1.8.9 的官方文档同时列 lwjgl 2.9.2（仅 macOS）与 2.9.4（Windows/Linux）。
    // 旧实现按 group:artifact 合并，2.9.2 覆盖 2.9.4，写出的实例文档缺 Windows
    // 需要的 lwjgl 类，启动报 NoClassDefFoundError。版本是库身份的一部分。
    let mut graph = VersionGraph::new();
    graph
        .insert(
            "testpack",
            json!({
                "id": "testpack",
                "type": "release",
                "mainClass": "net.minecraft.client.main.Main",
                "downloads": { "client": { "sha1": "4444444444444444444444444444444444444444", "size": 2, "url": "https://example.invalid/client.jar" } },
                "libraries": [
                    {
                        "name": "org.lwjgl.lwjgl:lwjgl:2.9.4-nightly-20150209",
                        "downloads": { "artifact": { "path": "org/lwjgl/lwjgl/2.9.4/lwjgl-2.9.4.jar", "sha1": "1111111111111111111111111111111111111111", "size": 2, "url": "https://example.invalid/lwjgl-2.9.4.jar" } }
                    },
                    {
                        "name": "org.lwjgl.lwjgl:lwjgl:2.9.2-nightly-20140822",
                        "rules": [{ "action": "allow", "os": { "name": "osx" } }],
                        "downloads": { "artifact": { "path": "org/lwjgl/lwjgl/2.9.2/lwjgl-2.9.2.jar", "sha1": "2222222222222222222222222222222222222222", "size": 2, "url": "https://example.invalid/lwjgl-2.9.2.jar" } }
                    },
                    {
                        "name": "org.example:duplicate:1.0",
                        "downloads": { "artifact": { "path": "org/example/duplicate/1.0/duplicate-1.0.jar", "sha1": "3333333333333333333333333333333333333333", "size": 2, "url": "https://example.invalid/duplicate-first.jar" } }
                    },
                    {
                        "name": "org.example:duplicate:1.0",
                        "downloads": { "artifact": { "path": "org/example/duplicate/1.0/duplicate-1.0.jar", "sha1": "3333333333333333333333333333333333333333", "size": 2, "url": "https://example.invalid/duplicate-second.jar" } }
                    }
                ]
            }),
        )
        .unwrap();

    let document = resolve_instance_document(&graph, &request()).unwrap();
    let libraries = document.json["libraries"].as_array().unwrap();
    assert_eq!(
        libraries.len(),
        3,
        "两个 lwjgl 版本各留一条，完全相同的坐标只留一条"
    );
    let versions: Vec<&str> = libraries
        .iter()
        .filter(|library| {
            library["name"]
                .as_str()
                .unwrap()
                .starts_with("org.lwjgl.lwjgl:lwjgl:")
        })
        .map(|library| library["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        versions,
        vec![
            "org.lwjgl.lwjgl:lwjgl:2.9.4-nightly-20150209",
            "org.lwjgl.lwjgl:lwjgl:2.9.2-nightly-20140822"
        ]
    );
    let osx = libraries
        .iter()
        .find(|library| library["name"].as_str().unwrap().contains("2.9.2"))
        .unwrap();
    assert_eq!(
        osx["rules"][0]["os"]["name"], "osx",
        "规则必须跟着库一起留下，由运行期筛"
    );
    let duplicate = libraries
        .iter()
        .find(|library| library["name"] == "org.example:duplicate:1.0")
        .unwrap();
    assert_eq!(
        duplicate["downloads"]["artifact"]["url"], "https://example.invalid/duplicate-second.jar",
        "同一坐标仍是后者胜"
    );
}
