//! Forge 10.13.4.1614 used repository roots and a default Mojang repository.
//! These are distribution facts, not a pack-name exception. Derivation and
//! revalidation are documented in docs/research/BETA-INSTALL-FLOW.md.
use super::{Component, ProfileReplacement};
use serde_json::Value;
use ylmcl_core::maven_path;

const VERSION: &str = "10.13.4.1614";
const CLIENT: &str = "e80d9b3bf5085002218d4be59e668bac718abbc6";
const FORGE: &str = "https://maven.minecraftforge.net/";
const MOJANG: &str = "https://libraries.minecraft.net/";

// Coordinates, original repository, verified JAR SHA-1, byte length. No JARs
// or external launch directives are bundled with the launcher.
const ARTIFACTS: &[(&str, &str, &str, u64)] = &[
    (
        "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal",
        FORGE,
        "25fd97f72beca728112256938e03e8105b1b78cc",
        3018833,
    ),
    (
        "com.typesafe.akka:akka-actor_2.11:2.3.3",
        FORGE,
        "ed62e9fc709ca0f2ff1a3220daa8b70a2870078e",
        2514991,
    ),
    (
        "com.typesafe:config:1.2.1",
        FORGE,
        "f771f71fdae3df231bcd54d5ca2d57f0bf93f467",
        219554,
    ),
    (
        "org.scala-lang:scala-actors-migration_2.11:1.1.0",
        FORGE,
        "dfa8bc42b181d5b9f1a5dd147f8ae308b893eb6f",
        58018,
    ),
    (
        "org.scala-lang:scala-compiler:2.11.1",
        FORGE,
        "56ea2e6c025e0821f28d73ca271218b8dd04926a",
        13449765,
    ),
    (
        "org.scala-lang.plugins:scala-continuations-library_2.11:1.0.2",
        FORGE,
        "0e517c53a7e9acd6b1668c5a35eccbaa3bab9aac",
        25365,
    ),
    (
        "org.scala-lang.plugins:scala-continuations-plugin_2.11.1:1.0.2",
        FORGE,
        "f361a3283452c57fa30c1ee69448995de23c60f7",
        206575,
    ),
    (
        "org.scala-lang:scala-library:2.11.1",
        FORGE,
        "0e11da23da3eabab9f4777b9220e60d44c1aab6a",
        5538130,
    ),
    (
        "org.scala-lang:scala-parser-combinators_2.11:1.0.1",
        FORGE,
        "f05d7345bf5a58924f2837c6c1f4d73a938e1ff0",
        419701,
    ),
    (
        "org.scala-lang:scala-reflect:2.11.1",
        FORGE,
        "6580347e61cc7f8e802941e7fde40fa83b8badeb",
        4372892,
    ),
    (
        "org.scala-lang:scala-swing_2.11:1.0.1",
        FORGE,
        "b1cdd92bd47b1e1837139c1c53020e86bb9112ae",
        726500,
    ),
    (
        "org.scala-lang:scala-xml_2.11:1.0.2",
        FORGE,
        "7a80ec00aec122fba7cd4e0d4cdd87ff7e4cb6d0",
        648679,
    ),
    (
        "lzma:lzma:0.0.1",
        MOJANG,
        "521616dc7487b42bef0e803bd2fa3faf668101d7",
        5762,
    ),
    (
        "com.google.guava:guava:17.0",
        MOJANG,
        "9c6ef172e8de35fd8d4d8783e4821e57cdef7445",
        2243036,
    ),
];

pub(super) fn applies(
    component: &Component,
    game: Option<&str>,
    base: Option<&ProfileReplacement>,
) -> bool {
    component.uid == "net.minecraftforge"
        && component.version.as_deref() == Some(VERSION)
        && game == Some("1.7.10")
        && base.is_some_and(|b| b.client_sha1 == CLIENT)
}

/// Resolve only a bare, recognized coordinate with the exact documented
/// repository. Never discard a supplied URL, hash, path, rule or local hint.
pub(super) fn complete(patch_version: Option<&str>, library: &mut Value) -> bool {
    if patch_version != Some(VERSION) {
        return false;
    }
    let Some(item) = library.as_object() else {
        return false;
    };
    if item.keys().any(|k| !matches!(k.as_str(), "name" | "url")) {
        return false;
    }
    let Some(name) = item.get("name").and_then(Value::as_str) else {
        return false;
    };
    let Some(&(_, base, sha, size)) = ARTIFACTS.iter().find(|e| e.0 == name) else {
        return false;
    };
    match item.get("url") {
        None if base == MOJANG => {}
        Some(Value::String(url)) if url == base => {}
        _ => return false,
    }
    let Some(path) = maven_path(name) else {
        return false;
    };
    let url = format!("{base}{path}");
    library["downloads"] =
        serde_json::json!({"artifact":{"url":url,"path":path,"sha1":sha,"size":size}});
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn the_compatibility_scope_requires_both_exact_components_and_the_official_game() {
        let mut component = Component {
            uid: "net.minecraftforge".into(),
            version: Some(VERSION.into()),
        };
        let mut profile = ProfileReplacement {
            client_sha1: CLIENT.into(),
            java_major: 17,
            compatible_java_majors: vec![17],
            minecraft_arguments: String::new(),
        };
        assert!(applies(&component, Some("1.7.10"), Some(&profile)));
        assert!(!applies(&component, Some("1.7.10"), None));
        assert!(!applies(&component, Some("1.8"), Some(&profile)));
        component.uid = "another.loader".into();
        assert!(!applies(&component, Some("1.7.10"), Some(&profile)));
        component.uid = "net.minecraftforge".into();
        component.version = Some("10.13.4.1613".into());
        assert!(!applies(&component, Some("1.7.10"), Some(&profile)));
        component.version = Some(VERSION.into());
        profile.client_sha1 = "different client".into();
        assert!(!applies(&component, Some("1.7.10"), Some(&profile)));
    }
    #[test]
    fn old_coordinates_keep_the_declared_origin_and_byte_identity() {
        let mut seen = std::collections::HashSet::new();
        for &(name, base, sha, size) in ARTIFACTS {
            assert!(seen.insert(name));
            let mut row = json!({"name":name});
            if base == FORGE {
                row["url"] = json!(base);
            }
            assert!(complete(Some(VERSION), &mut row));
            let artifact = &row["downloads"]["artifact"];
            assert_eq!(
                artifact["url"],
                format!("{base}{}", maven_path(name).unwrap())
            );
            assert_eq!(artifact["sha1"], sha);
            assert_eq!(artifact["size"], size);
            assert!(super::super::verified_artifact(artifact));
        }
        assert_eq!(seen.len(), 14);
    }
    #[test]
    fn other_coordinates_paths_versions_and_conflicting_evidence_stay_unresolved() {
        let mut candidates = vec![
            json!({"name":"com.google.guava:guava:17.0","url":"https://other.invalid/"}),
            json!({"name":"com.google.guava:guava:17.0","url":null}),
            json!({"name":"com.google.guava:guava:17.0","downloads":{"artifact":{"sha1":"changed"}}}),
            json!({"name":"com.google.guava:guava:17.0","rules":[]}),
            json!({"name":"com.google.guava:guava:17.0","MMC-hint":"local"}),
            json!({"name":"com.google.guava:guava:18.0"}),
            json!({"name":"org.scala-lang:scala-library:2.11.1"}),
            json!({"name":"org.scala-lang:scala-library:2.11.1","url":"https://maven.minecraftforge.net/extra/"}),
        ];
        let original = candidates.clone();
        for row in &mut candidates {
            assert!(!complete(Some(VERSION), row));
        }
        assert_eq!(candidates, original);
        let mut valid = json!({"name":"lzma:lzma:0.0.1"});
        assert!(!complete(Some("10.13.4.1613"), &mut valid));
        assert!(!complete(None, &mut valid));
    }
}
