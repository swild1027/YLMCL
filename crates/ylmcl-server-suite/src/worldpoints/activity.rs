//! Last capture receipt per server. The writer lease survives page changes, not process exit.
use super::{err, online, valid_id};
use crate::service::{read_optional, store};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use ylmcl_storage::FileLease;

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Intent {
    request_id: String,
    #[serde(default)]
    name: String,
    op: Capture,
}

#[derive(Deserialize, Serialize, Clone, Copy)]
enum Capture {
    #[serde(rename = "createOnlinePoint")]
    Online,
    #[serde(rename = "createWorldPoint")]
    Stopped,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "phase",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Phase {
    Capturing,
    Packing,
    Saved { added_packed_bytes: u64 },
    Failed { error: String },
    Interrupted,
}

#[derive(Deserialize, Serialize)]
struct Activity {
    #[serde(flatten)]
    intent: Intent,
    #[serde(flatten)]
    phase: Phase,
}

impl Activity {
    fn running(&self) -> bool {
        matches!(self.phase, Phase::Capturing | Phase::Packing)
    }
    fn load(dir: &Path) -> Result<Option<Self>, String> {
        serde_json::from_value(read_optional(&dir.join("point-activity.json"))?).map_err(err)
    }
    fn save(&self, dir: &Path) -> Result<(), String> {
        store(
            &dir.join("point-activity.json"),
            &serde_json::to_value(self).map_err(err)?,
        )
    }
}

pub(crate) fn track(
    dir: &Path,
    request: &Value,
    run: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    let intent: Intent = serde_json::from_value(request.clone()).map_err(err)?;
    if !valid_id(&intent.request_id, 32) || intent.name.chars().count() > 80 {
        return Err("回退点名称或编号无效".into());
    }
    let _writer = FileLease::try_acquire(&dir.join("point-activity.lease"), false)
        .map_err(err)?
        .ok_or("这台服正在保存回退点，请查看当前任务。")?;
    let pending = online::pending_info(dir)?;
    if !pending.is_null()
        && (pending["requestId"] != intent.request_id || !matches!(intent.op, Capture::Online))
    {
        return Err("还有一次在线取点尚未收尾，请先处理原任务。".into());
    }
    let phase = match intent.op {
        Capture::Online => Phase::Capturing,
        Capture::Stopped => Phase::Packing,
    };
    let mut activity = Activity { intent, phase };
    activity.save(dir)?;
    let result = run();
    activity.phase = match &result {
        Ok(point) => Phase::Saved {
            added_packed_bytes: point["addedPackedBytes"]
                .as_u64()
                .ok_or("回退点缺少入库回执")?,
        },
        Err(reason) => Phase::Failed {
            error: reason.clone(),
        },
    };
    activity.save(dir)?;
    result
}

pub(crate) fn read(dir: &Path) -> Result<Value, String> {
    let Some(mut activity) = Activity::load(dir)? else {
        return Ok(Value::Null);
    };
    if activity.running() {
        if let Some(_idle) =
            FileLease::try_acquire(&dir.join("point-activity.lease"), true).map_err(err)?
        {
            // The writer may have finished between the first read and taking the lease.
            activity = Activity::load(dir)?.ok_or("取点记录已变化")?;
            if activity.running() {
                let id = &activity.intent.request_id;
                activity.phase = if super::point_file(&super::vault(dir), id)?
                    .try_exists()
                    .map_err(err)?
                {
                    Phase::Saved {
                        added_packed_bytes: super::read_point(&super::vault(dir), id)?
                            .added_packed_bytes,
                    }
                } else {
                    Phase::Interrupted
                };
            }
        } else if matches!(activity.phase, Phase::Capturing) {
            let pending = online::pending_info(dir)?;
            if pending["requestId"] == activity.intent.request_id && pending["sealed"] == true {
                activity.phase = Phase::Packing;
            }
        }
    }
    serde_json::to_value(activity).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::tempdir;

    #[test]
    fn observes_an_inflight_request_then_its_receipt_without_starting_a_second_copy() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path();
        let a = json!({"op":"createWorldPoint","requestId":"a".repeat(32),"name":"first"});
        let b = json!({"op":"createWorldPoint","requestId":"b".repeat(32),"name":"second"});
        assert!(read(dir).unwrap().is_null());
        track(dir, &a, || {
            let running = read(dir)?;
            assert_eq!(running["phase"], "packing");
            assert_eq!(running["requestId"], a["requestId"]);
            assert!(track(dir, &b, || panic!("duplicate execution")).is_err());
            Ok(json!({"addedPackedBytes":81}))
        })
        .unwrap();
        let saved = read(dir).unwrap();
        assert_eq!(saved["phase"], "saved");
        assert_eq!(saved["addedPackedBytes"], 81);
        assert!(track(dir, &b, || Err("disk".into())).is_err());
        assert_eq!(read(dir).unwrap()["error"], "disk");
        let file = dir.join("point-activity.json");
        store(
            &file,
            &json!({"op":"createWorldPoint","name":"","requestId":"c".repeat(32),"phase":"packing"}),
        )
        .unwrap();
        assert_eq!(read(dir).unwrap()["phase"], "interrupted");
    }
}
