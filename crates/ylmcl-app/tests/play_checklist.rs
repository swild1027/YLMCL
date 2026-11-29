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
    assert_eq!(result.differences.len(), 2);
    assert!(result.client_only[0].contains("hud"));
    assert!(result.unknown[0].contains("extra"));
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
    assert!(AppService::compare_play_checklists(&local, &duplicate)
        .unwrap()
        .unknown
        .iter()
        .any(|s| s.contains("重复")));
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
