use super::{Counts, Rollback, verified_restore};
use serde_json::json;

#[test]
fn confirmation_only_names_what_the_server_will_restore() {
    let mut v = json!({"token":"ack","count":1,"targets":["server.properties"],"preservesPlayerLedgers":true});
    let legacy: Rollback = serde_json::from_value(v.clone()).unwrap();
    legacy.check(true, true).unwrap();
    assert_eq!(legacy.action(), "按清单恢复 1 处");
    v["byScope"] = json!({"world":0,"config":1});
    let only_config: Rollback = serde_json::from_value(v.clone()).unwrap();
    only_config.check(true, true).unwrap();
    assert!(only_config.check(true, false).is_err());
    assert_eq!(only_config.action(), "仅恢复配置与模组 1 处");
    v["byScope"] = json!({"world":1,"config":0});
    let only_world: Rollback = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(only_world.action(), "仅恢复地图 1 处");
    v["byScope"] = json!({"world":u64::MAX,"config":2});
    let invalid: Rollback = serde_json::from_value(v).unwrap();
    assert!(invalid.check(true, true).is_err());
}

#[test]
fn a_conflicting_or_incomplete_receipt_cannot_display_success() {
    let mut response = json!({"backupId":"backup-a","count":1,"safetyBackupId":"backup-before","byScope":{"world":0,"config":1}});
    let expected = Some(Counts {
        world: 0,
        config: 1,
    });
    let summary = verified_restore(&response, "backup-a", 1, expected).unwrap();
    assert!(summary.contains("地图未改动"));
    assert!(verified_restore(&response, "backup-b", 1, expected).is_err());
    assert!(verified_restore(&response, "backup-a", 2, expected).is_err());
    response["byScope"] = json!({"world":1,"config":0});
    assert!(verified_restore(&response, "backup-a", 1, expected).is_err());
    response.as_object_mut().unwrap().remove("byScope");
    assert!(verified_restore(&response, "backup-a", 1, expected).is_err());
    assert!(verified_restore(&response, "backup-a", 1, None).is_ok());
    response.as_object_mut().unwrap().remove("safetyBackupId");
    assert!(verified_restore(&response, "backup-a", 1, None).is_err());
}
