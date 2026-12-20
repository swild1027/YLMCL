
use super::*;

fn info() -> Value {
    json!({"kind":"Paper","port":25565,"worlds":[],"jars":["a.jar"],"launchJar":"a.jar"})
}

#[test]
fn only_legacy_details_trigger_individual_queries() {
    let prefs = json!({"java":null,"jar":"","showWorlds":true,"showBackups":true,"showMaintenance":true,"order":["showBackups","showMaintenance","showWorlds"]});
    let mut ops = Vec::new();
    let old = context_with(|op| {
        ops.push(op.to_owned());
        Ok(match op {
            "details" => info(),
            "preferences" => prefs.clone(),
            "latestBackup" => json!({"createdAt":55}),
            "pendingSummary" => json!({"count":7}),
            "lineage" => Value::Null,
            _ => panic!("unexpected {op}"),
        })
    })
    .unwrap();
    assert_eq!(
        ops,
        [
            "details",
            "preferences",
            "latestBackup",
            "pendingSummary",
            "lineage"
        ]
    );
    let mut full = info();
    full["overview"] = json!({"preferences":prefs,"latestBackup":{"Ok":{"createdAt":55}},"pending":{"Ok":7},"lineage":null});
    let new = context_with(|op| {
        assert_eq!(op, "details");
        Ok(full.clone())
    })
    .unwrap();
    assert_eq!(old.sections, new.sections);
    assert_eq!(old.jar, new.jar);
    assert_eq!(old.backup, new.backup);
    assert_eq!(old.pending, new.pending);
    assert_eq!(old.lineage, new.lineage);
    full["overview"]["pending"] = json!({"Err":"check pending"});
    let error = context_with(|op| {
        assert_eq!(op, "details");
        Ok(full.clone())
    })
    .unwrap();
    assert_eq!(error.pending.unwrap_err(), "check pending");
    assert_eq!(error.backup.unwrap(), Some(55));
    full["overview"] = Value::Null;
    assert!(
        context_with(|op| {
            assert_eq!(op, "details");
            Ok(full.clone())
        })
        .is_err()
    );
}
