//! Pterodactyl 1.x Client API, never the host-wide Application API.
use super::{base_url, client, identifier, send, Binding};
use serde_json::{json, Value};

pub(super) fn request(
    b: &Binding,
    method: reqwest::Method,
    path: &str,
) -> Result<reqwest::RequestBuilder, String> {
    let url = base_url(&b.base)?.join(path).map_err(|_| "面板路径无效")?;
    Ok(client()?
        .request(method, url)
        .bearer_auth(&b.key)
        .header("Accept", "application/json"))
}
pub(super) fn instance_path(b: &Binding, suffix: &str) -> String {
    format!("api/client/servers/{}{}", b.instance, suffix)
}
pub(super) async fn json_body(req: reqwest::RequestBuilder) -> Result<Value, String> {
    serde_json::from_slice(&send(req).await?).map_err(|_| "回应不是翼龙 Client API 数据".into())
}
pub(super) async fn discover(b: &Binding, page: u64) -> Result<Value, String> {
    if !(1..=100000).contains(&page) {
        return Err("实例页码无效".into());
    }
    let v =
        json_body(request(b, reqwest::Method::GET, "api/client")?.query(&[("page", page)])).await?;
    let rows = v["data"].as_array().ok_or("未收到翼龙账号的实例列表")?;
    let instances = rows
        .iter()
        .filter_map(|row| {
            let entry = &row["attributes"];
            let id = entry["identifier"].as_str()?;
            identifier(id)
                .then(|| json!({"instance":id,"name":entry["name"].as_str().unwrap_or(id)}))
        })
        .collect::<Vec<_>>();
    let paging = &v["meta"]["pagination"];
    let next = (paging["current_page"].as_u64() == Some(page)
        && paging["total_pages"].as_u64().is_some_and(|p| p > page))
    .then_some(page + 1);
    Ok(json!({"instances":instances,"next":next}))
}
pub(super) async fn detail(b: &Binding) -> Result<Value, String> {
    let v = json_body(request(b, reqwest::Method::GET, &instance_path(b, ""))?).await?;
    let attrs = &v["attributes"];
    let identity = attrs["uuid"]
        .as_str()
        .filter(|id| identifier(id))
        .ok_or("没有收到翼龙实例身份")?;
    if attrs["identifier"] != b.instance || !b.identity.is_empty() && identity != b.identity {
        return Err("翼龙实例身份已改变，请重新选择服务器".into());
    }
    Ok(v)
}
pub(super) fn permission(detail: &Value, action: &str) -> bool {
    detail["meta"]["is_server_owner"] == true
        || detail["meta"]["user_permissions"]
            .as_array()
            .is_some_and(|p| p.iter().any(|v| v == action || v == "*"))
}
pub(super) async fn status(b: &Binding) -> Result<Value, String> {
    let v = detail(b).await?;
    let resources = json_body(request(
        b,
        reqwest::Method::GET,
        &instance_path(b, "/resources"),
    )?)
    .await?;
    let state = match resources["attributes"]["current_state"].as_str() {
        Some("offline") => "stopped",
        Some("running") => "running",
        Some("starting") => "starting",
        Some("stopping") => "stopping",
        _ => "unknown",
    };
    let actions = ["start", "stop", "restart"]
        .into_iter()
        .filter(|a| permission(&v, &format!("control.{a}")))
        .collect::<Vec<_>>();
    Ok(
        json!({"state":state,"name":v["attributes"]["name"],"identity":v["attributes"]["uuid"],
        "actions":actions,"canLog":permission(&v,"file.read-content"),"observedAt":crate::service::now()}),
    )
}
pub(super) async fn text_file(b: &Binding, file: &str) -> Result<String, String> {
    let v = detail(b).await?;
    if !permission(&v, "file.read-content") {
        return Err("此账号不能读取实例文件内容".into());
    }
    let req = request(
        b,
        reqwest::Method::GET,
        &instance_path(b, "/files/contents"),
    )?
    .query(&[("file", file)]);
    let bytes = send(req).await?;
    String::from_utf8(bytes).map_err(|_| "不是 UTF-8 文本".into())
}
pub(super) async fn log(b: &Binding) -> Result<Value, String> {
    let text = text_file(b, "/logs/latest.log").await?;
    let mut start = text.len().saturating_sub(16384);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    Ok(json!(&text[start..]))
}
pub(super) async fn power(b: &Binding, action: &str) -> Result<Value, String> {
    let req = request(b, reqwest::Method::POST, &instance_path(b, "/power"))?
        .json(&json!({"signal":action}));
    if !send(req).await?.is_empty() {
        return Err("没有收到翼龙标准回执，请刷新确认结果".into());
    }
    Ok(json!({"accepted":true}))
}
