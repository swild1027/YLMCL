use crate::{
    duty, inspect, maintenance,
    service::{field, now, read_optional, store},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(crate) fn text<'a>(req: &'a Value, name: &str, limit: usize) -> Result<&'a str, String> {
    let s = field(req, name)?.trim();
    if s.is_empty() || s.chars().count() > limit || s.chars().any(|c| c.is_control() && c != '\n') {
        return Err(format!("请填写 {limit} 字以内的有效文字"));
    }
    Ok(s)
}
pub(crate) fn snapshot(dir: &Path, id: &str) -> Result<std::path::PathBuf, String> {
    let digits = id.strip_prefix("backup-").ok_or("备份编号无效")?;
    if digits.is_empty() || digits.len() > 40 || !digits.bytes().all(|v| v.is_ascii_digit()) {
        return Err("备份编号无效".into());
    }
    let path = dir.join("backups").join(id);
    inspect::plain(&path)?;
    inspect::plain(&path.join("info.json"))?;
    let info = read_optional(&path.join("info.json"))?;
    if info["id"] != id {
        return Err("备份编号与清单不一致".into());
    }
    Ok(path)
}
pub(crate) fn target(dir: &Path, root: &Path, target: &Value) -> Result<Value, String> {
    let kind = field(target, "kind")?;
    let id = field(target, "id")?;
    let version = match kind {
        "backup" => snapshot(dir, id).ok().map(|_| id.to_owned()),
        "maintenance" => {
            let record = duty::read_record(dir, Some(id))?;
            record["steps"].as_array().map(|s| {
                format!(
                    "{}/{}",
                    record["state"].as_str().unwrap_or("unconfirmed"),
                    s.len()
                )
            })
        }
        "draft" => {
            let plan = maintenance::pending_plan(&dir.join("maintenance"))?;
            plan["changes"]
                .as_array()
                .is_some_and(|r| !r.is_empty())
                .then(|| plan["revision"].as_str().unwrap().to_owned())
        }
        "plugin" if inspect::filename(id) => {
            let p = Path::new("plugins").join(id);
            if crate::rollback::item(root, &p)?.is_some() {
                maintenance::optional_hash(&root.join(p))?
            } else {
                None
            }
        }
        "server" if id == dir.file_name().unwrap_or_default().to_string_lossy() => Some(id.into()),
        _ => return Err("交班对象无效".into()),
    };
    let state = match &version {
        None => "missing",
        Some(v)
            if target["version"].as_str().is_some_and(|s| s != v)
                || (kind == "draft" && v != id) =>
        {
            "changed"
        }
        _ => "current",
    };
    Ok(json!({"kind":kind,"id":id,"version":version,"state":state}))
}
fn section(name: &str) -> Result<&str, String> {
    match name {
        "bookmarks" | "todos" => Ok(name),
        _ => Err("未知记录类型".into()),
    }
}
pub(crate) fn list(dir: &Path, req: &Value) -> Result<Value, String> {
    let path = dir.join(section(field(req, "section")?)?);
    let offset = req["offset"].as_u64().unwrap_or(0) as usize;
    let mut ids = Vec::new();
    if path.exists() {
        for entry in fs::read_dir(&path).map_err(|e| e.to_string())? {
            let p = entry.map_err(|e| e.to_string())?.path();
            if p.extension().is_some_and(|x| x == "json") {
                ids.push(p);
            }
        }
    }
    ids.sort_unstable_by(|a, b| b.cmp(a));
    let rows = ids
        .iter()
        .skip(offset)
        .take(40)
        .map(|p| read_optional(p))
        .collect::<Result<Vec<_>, _>>()?;
    let next = offset.saturating_add(rows.len());
    Ok(json!({"items":rows,"total":ids.len(),"next":(next<ids.len()).then_some(next)}))
}
pub(crate) fn save(dir: &Path, root: &Path, req: &Value) -> Result<Value, String> {
    let bookmark = req["op"] == "saveBookmark";
    let folder = dir.join(if bookmark { "bookmarks" } else { "todos" });
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let create = req["recordId"].is_null();
    let id = if create {
        format!(
            "{:016x}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            &hex::encode(Sha256::digest(duty::key(field(req, "requestId")?)?))[..48]
        )
    } else {
        duty::key(field(req, "recordId")?)?.to_owned()
    };
    let file = folder.join(format!("{id}.json"));
    let mut row = read_optional(&file)?;
    if create {
        row = json!({"id":id,"serverId":req["id"],"createdAt":now(),"revision":0});
        if !bookmark {
            let link = target(dir, root, &req["target"])?;
            if link["state"] != "current" {
                return Err("交班对象已改变，请重新打开".into());
            }
            row["target"] = link;
        }
    } else if row.is_null() || row["revision"] != req["revision"] {
        return Err("记录已改变，请刷新后再保存".into());
    }
    if create || req.get("title").is_some() {
        row["title"] = json!(text(req, "title", 180)?);
    }
    if bookmark {
        if let Some(backup) = req.get("backupId") {
            if !backup.is_null() {
                snapshot(dir, backup.as_str().ok_or("备份编号无效")?)?;
            }
            row["backupId"] = backup.clone();
        }
        if let Some(photo) = req.get("photo") {
            if photo.is_null() {
                row["photo"] = Value::Null;
            } else {
                let data = photo.as_str().ok_or("书签图片无效")?;
                if data.len() > 44_000
                    || !data.starts_with("data:image/jpeg;base64,/9j/")
                    || !data[23..]
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
                {
                    return Err("请选择可读的书签缩略图".into());
                }
                let hash = hex::encode(Sha256::digest(data));
                let photos = dir.join("bookmark-photos");
                fs::create_dir_all(&photos).map_err(|e| e.to_string())?;
                store(&photos.join(format!("{hash}.json")), photo)?;
                row["photo"] = json!(hash);
            }
        }
    } else if req.get("result").is_some() {
        row["result"] = json!(text(req, "result", 800)?);
        row["completedAt"] = json!(now());
    }
    row["revision"] = json!(row["revision"].as_u64().unwrap_or(0) + 1);
    store(&file, &row)?;
    Ok(row)
}
pub(crate) fn photo(dir: &Path, req: &Value) -> Result<Value, String> {
    let id = duty::key(field(req, "recordId")?)?;
    let row = read_optional(&dir.join("bookmarks").join(format!("{id}.json")))?;
    let Some(digest) = row["photo"].as_str() else {
        return Ok(Value::Null);
    };
    read_optional(
        &dir.join("bookmark-photos")
            .join(format!("{}.json", duty::key(digest)?)),
    )
}
