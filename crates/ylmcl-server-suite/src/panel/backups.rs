//! Panel-owned backups, not the local deduplicated repository. Never resend a write after a lost reply.
use super::{
    base_url, binding_guard, client, field, load, mcsm_auth, mcsm_response, pterodactyl as pt,
    status, Binding, Provider,
};
use reqwest::Method;
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};

fn ptero_row(row: &Value) -> Result<Value, String> {
    let a = &row["attributes"];
    let uuid = field(a, "uuid")?;
    let state = if a["completed_at"].is_null() {
        "pending"
    } else if a["is_successful"] == true {
        "complete"
    } else {
        "failed"
    };
    Ok(
        json!({"id":uuid,"name":a["name"],"time":a["created_at"],"state":state,"bytes":a["bytes"],"locked":a["is_locked"]}),
    )
}
async fn mc_files(b: &Binding, page: u64, filter: &str) -> Result<Value, String> {
    let url = base_url(&b.base)?
        .join("api/files/list")
        .map_err(|_| "面板路径无效")?;
    mcsm_response(mcsm_auth(b, client()?.get(url), true).query(&[
        ("target", "/"),
        ("page", &page.to_string()),
        ("page_size", "100"),
        ("file_name", filter),
    ]))
    .await
}
fn archive_name(name: &str) -> bool {
    name.strip_prefix("ylmcl-archive-")
        .and_then(|s| s.strip_suffix(".zip"))
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}
pub(super) async fn list(b: &Binding, req: &Value) -> Result<Value, String> {
    let page = req["page"].as_u64().unwrap_or(1);
    if !(1..=100000).contains(&page) {
        return Err("备份页码无效".into());
    }
    if b.provider == Provider::Pterodactyl {
        let detail = pt::detail(b).await?;
        if !pt::permission(&detail, "backup.read") {
            return Err("面板账号没有读取备份的权限".into());
        }
        let v = pt::json_body(
            pt::request(b, Method::GET, &pt::instance_path(b, "/backups"))?
                .query(&[("page", page), ("per_page", 50)]),
        )
        .await?;
        let items = v["data"]
            .as_array()
            .ok_or("没有收到翼龙备份清单")?
            .iter()
            .map(ptero_row)
            .collect::<Result<Vec<_>, _>>()?;
        let limit = detail["attributes"]["feature_limits"]["backups"].as_u64();
        let total = v["meta"]["pagination"]["total"].as_u64();
        let can_create = b.backup_write
            && pt::permission(&detail, "backup.create")
            && limit.is_some_and(|n| total.is_some_and(|t| t < n));
        return Ok(
            json!({"kind":"native","rows":items,"canCreate":can_create,"limit":limit,"total":total,"hasNext":v["meta"]["pagination"]["total_pages"].as_u64().is_some_and(|n|n>page)}),
        );
    }
    let observed = status(b).await?;
    let folders = req["folders"] == true;
    let page0 = page - 1;
    let v = mc_files(b, page0, if folders { "" } else { "ylmcl-archive-" }).await?;
    let items = v["items"].as_array().ok_or("没有收到面板目录清单")?;
    let mut rows = Vec::new();
    for entry in items {
        let Some(name) = entry["name"]
            .as_str()
            .filter(|s| crate::inspect::filename(s))
        else {
            continue;
        };
        if folders && entry["type"] == 0 {
            rows.push(json!({"name":name}));
        }
        if !folders && entry["type"] == 1 && archive_name(name) {
            rows.push(
                json!({"name":name,"time":entry["time"],"bytes":entry["size"],"state":"visible"}),
            )
        }
    }
    Ok(
        json!({"kind":"archive","rows":rows,"canCreate":b.backup_write && observed["state"]=="stopped","state":observed["state"],"hasNext":v["total"].as_u64().is_some_and(|n|n>page*100)}),
    )
}
pub(super) async fn receipt(b: &Binding, req: &Value) -> Result<Value, String> {
    if b.provider != Provider::Pterodactyl {
        return Err("ZIP 归档没有原生备份任务回执".into());
    }
    let uuid = field(req, "backupId")?;
    if !super::identifier(uuid) {
        return Err("无效的面板备份编号".into());
    }
    let detail = pt::detail(b).await?;
    if !pt::permission(&detail, "backup.read") {
        return Err("面板账号没有读取备份的权限".into());
    }
    let v = pt::json_body(pt::request(
        b,
        Method::GET,
        &pt::instance_path(b, &format!("/backups/{uuid}")),
    )?)
    .await?;
    let row = ptero_row(&v)?;
    if row["id"] != uuid {
        return Err("返回的备份编号与请求不一致".into());
    }
    Ok(row)
}
pub(super) async fn create(dir: &Path, id: &str, req: &Value) -> Result<Value, String> {
    let token = field(req, "requestId")?;
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("备份请求编号无效".into());
    }
    let _guard = binding_guard(dir, id)?;
    let b = load(dir, id)?;
    if !b.backup_write {
        return Err("此连接没有开启创建面板备份权限，可在管理连接中单独授权。".into());
    }
    let receipts = dir.join("requests");
    fs::create_dir_all(&receipts).map_err(|e| e.to_string())?;
    let receipt = receipts.join(format!("{id}-backup-{token}.json"));
    if receipt.exists() {
        let old = crate::service::read_optional(&receipt)?;
        if old["request"] != *req {
            return Err("同一备份请求编号不能更换内容".into());
        }
        return old
            .get("result")
            .cloned()
            .ok_or_else(|| "这次请求已提交过，结果未确认。请刷新面板清单，不会自动重发。".into());
    }
    let archive = format!("ylmcl-archive-{token}.zip");
    let mut selected = Vec::new();
    if b.provider == Provider::Pterodactyl {
        let cap = list(&b, &json!({"page":1})).await?;
        if cap["canCreate"] != true {
            return Err("当前面板权限或备份配额不允许创建。".into());
        }
    } else {
        if status(&b).await?["state"] != "stopped" {
            return Err("请先停服再提交目录归档；不会代你停服。".into());
        }
        let existing = mc_files(&b, 0, &archive).await?;
        // Do not replace an existing remote file even if the local request history was lost.
        if !existing["items"]
            .as_array()
            .is_some_and(|rows| rows.is_empty())
        {
            return Err("面板目录内已有相同归档名称，未覆盖。".into());
        }
        let names = req["folders"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 64)
            .ok_or("请选择要归档的存档目录")?;
        for s in names {
            let name = s
                .as_str()
                .filter(|s| crate::inspect::filename(s))
                .ok_or("请选择实例根目录内的普通目录")?;
            if selected.iter().any(|p| p == name) {
                return Err("目录重复".into());
            }
            let found = mc_files(&b, 0, name).await?;
            if !found["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(|i| i["name"] == name && i["type"] == 0))
            {
                return Err(format!("目录 {name} 不在当前实例中"));
            }
            selected.push(name.to_owned());
        }
    }
    let marker = json!({"request":req});
    let mut f = fs::File::create_new(&receipt).map_err(|e| e.to_string())?;
    f.write_all(&serde_json::to_vec(&marker).map_err(|e| e.to_string())?)
        .and_then(|()| f.sync_all())
        .map_err(|e| e.to_string())?;
    drop(f);
    let result = if b.provider == Provider::Pterodactyl {
        let name = req["name"].as_str().unwrap_or("").trim();
        let name = if name.is_empty() {
            format!("YLMCL · {}", &token[..8])
        } else {
            name.chars().take(100).collect()
        };
        let reply = pt::json_body(
            pt::request(&b, Method::POST, &pt::instance_path(&b, "/backups"))?
                .json(&json!({"name":name})),
        )
        .await?;
        ptero_row(&reply)?
    } else {
        if status(&b).await?["state"] != "stopped" {
            return Err("实例状态已改变，未发起压缩。".into());
        }
        let url = base_url(&b.base)?
            .join("api/files/compress")
            .map_err(|_| "面板路径无效")?;
        let args = json!({"type":1,"code":"utf-8","source":format!("/{archive}"),"targets":selected.iter().map(|s|format!("/{s}")).collect::<Vec<_>>()});
        let reply = mcsm_response(mcsm_auth(&b, client()?.post(url), true).json(&args)).await?;
        if reply != true {
            return Err("没有收到归档请求回执；请刷新目录核对。".into());
        }
        json!({"id":archive,"name":archive,"state":"accepted"})
    };
    crate::service::store(&receipt, &json!({"request":req,"result":result}))?;
    Ok(result)
}
