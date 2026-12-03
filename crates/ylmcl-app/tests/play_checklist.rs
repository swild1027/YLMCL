use serde_json::{json, Value};
use ylmcl_app::AppService;

fn entry(id: &str, client: bool, digest: &str) -> Value {
    json!({"id":id, "version":"1.0", "source":"fabric_mod_json", "client_only":client,"sha1":digest.repeat(40)})
}
fn list(game: &str, mods: Vec<Value>) -> String {
    json!({"format":1,"game":game,"declared_vanilla":false,"unknown_components":0,"loaders":{"fabric":"0.16"},"mods":mods,"unknown_files":0}).to_string()
}
#[test]
fn byte_differences_client_only_and_missing_evidence_have_separate_results() {
    let local = list(
        "1.20.1",
        vec![
            entry("same", false, "a"),
            entry("pack", false, "b"),
            entry("hud", true, "c"),
            entry("extra", false, "d"),
        ],
    );
    let other = list(
        "1.21.1",
        vec![entry("same", false, "a"), entry("pack", false, "e")],
    );
    let result = AppService::compare_play_checklists(&local, &other).unwrap();
    assert_eq!(result.matching_mods, 1);
    assert_eq!(result.differences.len(), 3);
    assert!(result.client_only[0].contains("hud"));
    assert!(result
        .differences
        .iter()
        .any(|item| item.contains("只有你的清单列出 extra")));
    let mut vanilla: Value = serde_json::from_str(&local).unwrap();
    vanilla["declared_vanilla"] = json!(true);
    vanilla["loaders"] = json!({});
    let declared = AppService::compare_play_checklists(&vanilla.to_string(), &local).unwrap();
    assert!(declared
        .differences
        .iter()
        .any(|s| s.contains("登记为原版")));
    let duplicate = list(
        "1.20.1",
        vec![entry("same", false, "a"), entry("same", false, "b")],
    );
    let duplicates = AppService::compare_play_checklists(&local, &duplicate).unwrap();
    assert_eq!(duplicates.matching_files, 2); // two actual matching hashes, even under different labels
    assert_eq!(duplicates.matching_mods, 1);
}
#[test]
fn imported_files_cannot_supply_paths_private_fields_or_unbounded_contents() {
    let local = list("1.20.1", vec![]);
    for bad in [
        list("C:/Users/me", vec![]),
        local.replace("\"format\":1", "\"format\":9"),
        local.replace("\"mods\":[]", "\"token\":\"private\",\"mods\":[]"),
        " ".repeat(2 * 1024 * 1024 + 1),
    ] {
        assert!(AppService::compare_play_checklists(&local, &bad).is_err());
    }
}

fn opaque_list(files: &[(&str, char)]) -> Value {
    json!({"format":2, "game":"1.7.10","declared_vanilla":false,"unknown_components":0,
        "loaders":{"forge":"10"},"mods":[],"unknown_files":0,
        "fingerprint_only":files.iter().map(|(n,h)|json!({"file_name":n,"sha1":h.to_string().repeat(40)})).collect::<Vec<_>>()})
}

#[test]
fn renamed_replaced_missing_and_duplicate_files_use_actual_bytes() {
    let a = opaque_list(&[
        ("old.jar", 'a'),
        ("update.jar", 'b'),
        ("duplicate.jar", 'a'),
        ("only.jar", 'c'),
    ]);
    let b = opaque_list(&[("改名.jar", 'a'), ("update.jar", 'd')]);
    let result = AppService::compare_play_checklists(&a.to_string(), &b.to_string()).unwrap();
    assert_eq!(result.matching_files, 1);
    assert_eq!(result.matching_mods, 0);
    assert_eq!(result.differences.len(), 3);
    assert!(result
        .differences
        .iter()
        .any(|v| v.contains("文件内容不同") && v.contains("update.jar")));
    assert!(result
        .differences
        .iter()
        .any(|v| v.contains("只有你的清单") && v.contains("only.jar")));
    assert!(result.unknown.is_empty());
    let same = AppService::compare_play_checklists(&a.to_string(), &a.to_string()).unwrap();
    assert_eq!(same.matching_files, 4);
    assert!(same.differences.is_empty() && same.unknown.is_empty());
}
#[test]
fn old_manifest_can_match_bytes_but_cannot_prove_absence_for_omissions() {
    let new = opaque_list(&[("legacy.jar", 'a'), ("extra.jar", 'c')]);
    let mut old: Value =
        serde_json::from_str(&list("1.7.10", vec![entry("real", false, "a")])).unwrap();
    old["loaders"] = json!({"forge":"10"});
    old["unknown_files"] = json!(1);
    let compared = AppService::compare_play_checklists(&new.to_string(), &old.to_string()).unwrap();
    assert_eq!(compared.matching_files, 1);
    assert!(compared.differences.is_empty());
    assert!(compared.unknown.iter().any(|v| v.contains("extra.jar")));
    for bad in [
        "mods/sub.jar",
        "C:\\private.jar",
        "https://example.test/secret.jar",
        "abc\n.jar",
    ] {
        assert!(
            AppService::validate_play_checklist(&opaque_list(&[(bad, 'a')]).to_string()).is_err()
        );
    }
}
