use crate::{
    maintenance,
    preferences::Preferences,
    service::{field, now, read_optional, store},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn key(value: &str) -> Result<&str, String> {
    if value.is_empty()
        || value.len() > 80
        || !value.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err("记录编号无效".into());
    }
    Ok(value)
}

pub(crate) fn preview(root: &Path, dir: &Path, req: &Value) -> Result<Value, String> {
    let revision = field(req, "revision")?;
    let changes = maintenance::validate(root, &dir.join("maintenance"), revision)?;
    let java = field(req, "java")?;
    let executable = Path::new(java);
    if !executable.is_absolute() || !executable.is_file() {
        return Err("请选择有效的 Java 可执行文件".into());
    }
    let jar = field(req, "jar")?;
    let preferences = Preferences::load(dir)?;
    let plan = crate::jvm::plan(root, jar, &preferences)?;
    let launch = plan.target;
    let options = plan.options;
    let material = if launch.first().is_some_and(|a| a == "-jar") {
        launch.get(1).map(String::as_str)
    } else {
        launch.first().and_then(|a| a.strip_prefix('@'))
    };
    let target = material.ok_or("找不到启动材料")?;
    let settings = json!([
        req["id"],
        java,
        launch,
        options,
        revision,
        preferences.jvm_policy,
        preferences.java,
        preferences.jar,
        maintenance::optional_hash(executable)?,
        maintenance::optional_hash(&root.join(target))?
    ]);
    let token = hex::encode(Sha256::digest(settings.to_string()));
    let rows: Vec<_> = changes
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            json!({
                "target":v["target"],"kind":v["kind"],"sha256":v["sha256"],"baseline":v["baseline"]
            })
        })
        .collect();
    Ok(
        json!({"serverId":req["id"],"revision":revision,"settingsToken":token,"changes":rows,
        "jar":jar,"java":java,"heap":heap(&options)}),
    )
}
pub(crate) fn heap(options: &[String]) -> Option<&str> {
    options
        .iter()
        .rev()
        .find_map(|s| ylmcl_core::jvm::max_heap(s))
}

pub(crate) struct Steps {
    file: PathBuf,
    record: Value,
}
impl Steps {
    pub(crate) fn begin(dir: &Path, id: &str, plan: Value) -> Result<Self, String> {
        let records = dir.join("maintenance-records");
        fs::create_dir_all(&records).map_err(|e| e.to_string())?;
        let mut steps = Self {
            file: records.join(format!("{}.json", key(id)?)),
            record: json!({"id":id,"plan":plan,"startedAt":now(),"steps":[]}),
        };
        steps.done("validated", Value::Null)?;
        store(&dir.join("latest-maintenance.json"), &json!(id))?;
        Ok(steps)
    }
    pub(crate) fn done(&mut self, step: &str, detail: Value) -> Result<(), String> {
        self.record["steps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"step":step,"time":now(),"detail":detail}));
        store(&self.file, &self.record)
    }
}
pub(crate) fn read_record(dir: &Path, id: Option<&str>) -> Result<Value, String> {
    let latest;
    let token = match id {
        Some(s) => key(s)?,
        None => {
            latest = read_optional(&dir.join("latest-maintenance.json"))?;
            match latest.as_str() {
                Some(s) => key(s)?,
                None => return Ok(Value::Null),
            }
        }
    };
    let mut record = read_optional(
        &dir.join("maintenance-records")
            .join(format!("{token}.json")),
    )?;
    if record.is_null() {
        return Ok(record);
    }
    let receipt = read_optional(&dir.join("requests").join(format!("{token}.json")))?;
    record["state"] = json!(if receipt.get("error").is_some() {
        "failed"
    } else if receipt.get("value").is_some() {
        "complete"
    } else {
        "unconfirmed"
    });
    record["error"] = receipt["error"].clone();
    Ok(record)
}

pub(crate) const START_ATTEMPT_FILE: &str = "start-attempt.json";
pub(crate) const LAUNCH_EVIDENCE_FILE: &str = "launch-evidence.json";

/// Launch facts are committed with the attempt. The separately published
/// projection remains a compatible reader and a recovery path if only that
/// write succeeded. Neither a pending intent nor an older projection proves
/// this generation launched.
pub(crate) fn latest_launch(dir: &Path) -> Result<Value, String> {
    let mut attempt = read_optional(&dir.join(START_ATTEMPT_FILE))?;
    let saved = attempt
        .get_mut("lastLaunch")
        .map(Value::take)
        .unwrap_or_default();
    let Some(generation) = attempt["generation"].as_str() else {
        return read_optional(&dir.join(LAUNCH_EVIDENCE_FILE));
    };
    let failed_before_spawn = attempt["failed"] == true && attempt["stage"] != "process_started";
    if saved["generation"].as_str().is_some()
        && (saved["generation"] == generation || failed_before_spawn)
    {
        return Ok(saved);
    }
    let legacy = read_optional(&dir.join(LAUNCH_EVIDENCE_FILE))?;
    if legacy["generation"] == generation || failed_before_spawn {
        return Ok(legacy);
    }
    Err("最近一次启动的运行证据尚未保存，不能使用上一代记录".into())
}

pub(crate) fn run_evidence(dir: &Path) -> Result<Value, String> {
    let mut record = latest_launch(dir)?;
    if let Some(run) = record["generation"].as_str() {
        let run = key(run)?.to_owned();
        record["readyAt"] = read_optional(&dir.join("output").join(format!("{run}-ready.json")))?;
        record["checkedInGame"] =
            read_optional(&dir.join("output").join(format!("{run}-checked.json")))?;
    }
    Ok(record)
}
pub(crate) fn copies(data: &Path, id: &str, backup: &str) -> Result<Value, String> {
    crate::notebook::snapshot(&data.join("servers").join(id), backup)?;
    let mut rows = Vec::new();
    for item in crate::registry::instances(data)?.as_array().unwrap() {
        let dir = data.join("servers").join(field(item, "id")?);
        let origin = read_optional(&dir.join("clone.json"))?;
        if origin["source"] == id && origin["backupId"] == backup {
            rows.push(json!({"id":item["id"],"name":item["name"],"root":item["root"],"run":run_evidence(&dir)?}));
        }
    }
    Ok(json!(rows))
}
