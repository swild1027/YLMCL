//! Authenticated game panel bindings. No OS shell or provider-wide power controls.
use crate::service::field;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

mod backups;
mod pterodactyl;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Provider {
    Mcsm,
    Pterodactyl,
}
impl Provider {
    fn label(self) -> &'static str {
        match self {
            Self::Mcsm => "MCSManager",
            Self::Pterodactyl => "翼龙",
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::Mcsm => "mcsm",
            Self::Pterodactyl => "ptero",
        }
    }
}
#[derive(Deserialize, Serialize)]
struct Binding {
    provider: Provider,
    identity: String,
    base: String,
    key: String,
    daemon: String,
    instance: String,
    name: String,
    power: bool,
    can_read_file: bool,
    #[serde(default)]
    backup_write: bool,
}
fn base_url(input: &str) -> Result<Url, String> {
    let mut url = Url::parse(input.trim()).map_err(|_| "请输入完整的面板 HTTPS 地址")?;
    let local = url
        .host_str()
        .unwrap_or("")
        .trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .is_ok_and(|ip| ip.is_loopback());
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "请使用不带账号、查询参数或页面片段的 HTTPS 面板地址；本机回环地址也可使用 HTTP。"
                .into(),
        );
    }
    if !url.path().ends_with('/') {
        url.path_segments_mut()
            .map_err(|_| "面板路径无效")?
            .push("");
    }
    Ok(url)
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn binding_id(b: &Binding) -> String {
    format!(
        "{}-{}",
        b.provider.prefix(),
        hex::encode(Sha256::digest(format!(
            "{}\n{}\n{}",
            b.base, b.daemon, b.instance
        )))
    )
}
fn public(b: &Binding) -> Value {
    json!({"id":binding_id(b),"provider":b.provider,"kind":b.provider.label(),"name":b.name,"root":b.base,"daemon":b.daemon,"instance":b.instance,"power":b.power,"canReadFile":b.can_read_file,"backupWrite":b.backup_write})
}
fn file(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if !id
        .strip_prefix("mcsm-")
        .or_else(|| id.strip_prefix("ptero-"))
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("面板实例标识无效".into());
    }
    Ok(dir.join(format!("{id}.panel")))
}
#[cfg(windows)]
use ylmcl_storage::user_secret::{protect, unprotect};
#[cfg(not(windows))]
fn protect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("此平台没有面板凭据保护实现".into())
}
#[cfg(not(windows))]
fn unprotect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("此平台没有面板凭据保护实现".into())
}
fn load(dir: &Path, id: &str) -> Result<Binding, String> {
    let bytes = fs::read(file(dir, id)?).map_err(|_| "无法读取这条面板连接")?;
    let b: Binding = serde_json::from_slice(&unprotect(&bytes)?).map_err(|_| "面板连接记录无效")?;
    if binding_id(&b) != id {
        return Err("面板连接身份不一致".into());
    }
    Ok(b)
}
pub fn list(data: &Path) -> Result<Vec<Value>, String> {
    let dir = data.join("panels");
    let paths = match fs::read_dir(&dir) {
        Ok(paths) => paths,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    let mut rows = Vec::new();
    for path in paths {
        let path = path.map_err(|e| e.to_string())?.path();
        if path.extension().is_some_and(|e| e == "panel") {
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .ok_or("无效面板记录名称")?;
            // A lost DPAPI key must not make all healthy local servers disappear.
            rows.push(load(&dir,id).map(|b| public(&b)).unwrap_or_else(|_|json!({"id":id,"provider":"mcsm","kind":"MCSManager","name":"面板连接需要重新授权","root":"","power":false})));
        }
    }
    rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(rows)
}
fn binding_guard(dir: &Path, id: &str) -> Result<ylmcl_storage::FileLease, String> {
    file(dir, id)?;
    ylmcl_storage::FileLease::try_acquire(&dir.join(format!("{id}.lease")), false)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "这个实例已有操作在处理".into())
}
fn client() -> Result<Client, String> {
    // Authentication is attached to each request, never to the shared pool.
    static POOL: std::sync::OnceLock<Client> = std::sync::OnceLock::new();
    if let Some(client) = POOL.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "无法建立面板客户端".to_string())?;
    Ok(POOL.get_or_init(|| client).clone())
}
async fn send(req: reqwest::RequestBuilder) -> Result<Vec<u8>, String> {
    let mut res = req
        .send()
        .await
        .map_err(|_| "没有收到面板回执，请检查连接后刷新状态；不会自动重发操作。")?;
    let http = res.status();
    if !http.is_success() {
        return Err(format!(
            "面板返回 HTTP {}，请检查地址和实例权限。",
            http.as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "面板回应中断")? {
        if chunk.len() + bytes.len() > 2 * 1024 * 1024 {
            return Err("面板回应超过读取上限".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
fn mcsm_auth(b: &Binding, req: reqwest::RequestBuilder, instance: bool) -> reqwest::RequestBuilder {
    let req = req
        .header("X-Requested-With", "XMLHttpRequest")
        .query(&[("apikey", &b.key)]);
    if instance {
        req.query(&[("daemonId", &b.daemon), ("uuid", &b.instance)])
    } else {
        req
    }
}
async fn request(b: &Binding, route: &str, instance: bool, write: bool) -> Result<Value, String> {
    let url = base_url(&b.base)?.join(route).map_err(|_| "面板路径无效")?;
    let client = client()?;
    // Use POST on MCSM's router.all power endpoints: no transparent GET retry.
    let mut req = if route == "api/files/" {
        client
            .put(url)
            .json(&json!({"target":"/server.properties"}))
    } else if write {
        client.post(url)
    } else {
        client.get(url)
    };
    req = mcsm_auth(b, req, instance);
    if route == "api/auth" {
        req = req.query(&[("advanced", "true")]);
    }
    if route.ends_with("/outputlog") {
        req = req.query(&[("size", "8192")]);
    }
    mcsm_response(req).await
}
async fn mcsm_response(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let bytes = send(req).await?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| "回应不是 MCSManager API 数据")?;
    if v["status"] != 200 {
        return Err(format!(
            "面板没有接受请求（状态 {}）。请核对 API 密钥及这台实例的权限。",
            v["status"].as_i64().unwrap_or(0)
        ));
    }
    Ok(v["data"].clone())
}
async fn status(b: &Binding) -> Result<Value, String> {
    if b.provider == Provider::Pterodactyl {
        return pterodactyl::status(b).await;
    }
    let v = request(b, "api/instance", true, false).await?;
    if v["instanceUuid"] != b.instance {
        return Err("面板返回的实例与绑定对象不一致".into());
    }
    let state = match v["status"].as_i64() {
        Some(0) => "stopped",
        Some(1) => "stopping",
        Some(2) => "starting",
        Some(3) => "running",
        _ => "unknown",
    };
    let name = v["config"]["nickname"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&b.instance);
    let online = v["info"]["currentPlayers"]
        .as_i64()
        .filter(|n| *n >= 0 && state == "running" && v["info"]["mcPingOnline"] == true);
    Ok(json!({"name":name,"state":state,"online":online,"observedAt":crate::service::now()}))
}
pub async fn dispatch(data: &Path, req: &Value) -> Result<Value, String> {
    let dir = data.join("panels");
    let op = field(req, "op")?;
    if op == "panelDiscover" || op == "panelConnect" {
        let key = field(req, "key")?.trim();
        if key.is_empty() || key.len() > 4096 {
            return Err("面板密钥无效".into());
        }
        let provider = match req["provider"].as_str().unwrap_or("mcsm") {
            "mcsm" => Provider::Mcsm,
            "pterodactyl" => Provider::Pterodactyl,
            _ => return Err("不支持这种面板接口".into()),
        };
        let mut b = Binding {
            provider,
            identity: String::new(),
            can_read_file: true,
            backup_write: req["backupWrite"] == true,
            base: base_url(field(req, "base")?)?.to_string(),
            key: key.into(),
            daemon: String::new(),
            instance: String::new(),
            name: String::new(),
            power: req["power"] == true,
        };
        if op == "panelDiscover" {
            if provider == Provider::Pterodactyl {
                return pterodactyl::discover(&b, req["page"].as_u64().unwrap_or(1)).await;
            }
            let v = request(&b, "api/auth", false, false).await?;
            let rows = v["instances"]
                .as_array()
                .ok_or("面板没有返回本账号的实例清单")?;
            let options=rows.iter().filter_map(|row|{
                let daemon=row["daemonId"].as_str()?;let instance=row["instanceUuid"].as_str()?;
                if !identifier(daemon)||!identifier(instance){return None}
                Some(json!({"daemon":daemon,"instance":instance,"name":row["nickname"].as_str().or(row["config"]["nickname"].as_str()).unwrap_or(instance)}))
            }).collect::<Vec<_>>();
            return Ok(json!({"instances":options,"next":null}));
        }
        if provider == Provider::Mcsm {
            b.daemon = field(req, "daemon")?.to_owned();
        }
        b.instance = field(req, "instance")?.to_owned();
        if (provider == Provider::Mcsm && !identifier(&b.daemon)) || !identifier(&b.instance) {
            return Err("节点或实例 ID 无效".into());
        }
        let observed = status(&b).await?;
        b.name = field(&observed, "name")?.to_owned();
        if provider == Provider::Pterodactyl {
            b.identity = field(&observed, "identity")?.to_owned();
            b.can_read_file = observed["canLog"] == true;
        }
        let id = binding_id(&b);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let _guard = binding_guard(&dir, &id)?;
        if provider == Provider::Pterodactyl
            && file(&dir, &id)?.exists()
            && load(&dir, &id)?.identity != b.identity
        {
            return Err(
                "这个短 ID 已指向另一台翼龙实例。请先移除旧连接，再明确选择新实例。".into(),
            );
        }
        let bytes = protect(&serde_json::to_vec(&b).map_err(|_| "无法编码面板连接")?)?;
        ylmcl_storage::write_atomic_blocking(file(&dir, &id)?, &bytes)
            .map_err(|e| e.to_string())?;
        return Ok(public(&b));
    }
    let id = field(req, "id")?;
    if op == "panelForget" {
        let _guard = binding_guard(&dir, id)?;
        fs::remove_file(file(&dir, id)?).map_err(|e| e.to_string())?;
        return Ok(Value::Null);
    }
    if op == "panelCreateBackup" {
        return backups::create(&dir, id, req).await;
    }
    if op == "panelPower" {
        return change_power(&dir, id, req).await;
    }
    let b = load(&dir, id)?;
    match op {
        "panelStatus" => status(&b).await,
        "panelBackupReceipt" => backups::receipt(&b, req).await,
        "panelBackupList" => backups::list(&b, req).await,
        "panelConfig" | "panelSaveConfig" => {
            let text = if b.provider == Provider::Pterodactyl {
                pterodactyl::text_file(&b, "/server.properties").await?
            } else {
                let value = request(&b, "api/files/", true, false).await?;
                value.as_str().ok_or("面板未返回配置原文")?.to_owned()
            };
            let hash = hex::encode(Sha256::digest(text.as_bytes()));
            if op == "panelConfig" {
                return Ok(json!({"text":text,"sha256":hash}));
            }
            if req["sha256"] != hash {
                return Err("远程配置已改变，重新读取后再另存。".into());
            }
            let folder = Path::new(field(req, "folder")?);
            if !folder.is_absolute() {
                return Err("请选择本机文件夹".into());
            }
            let dest = crate::registry::new_destination(data, &folder.join("server.properties"))?;
            let mut temp = tempfile::NamedTempFile::new_in(dest.parent().ok_or("找不到文件夹")?)
                .map_err(|e| e.to_string())?;
            temp.write_all(text.as_bytes())
                .and_then(|()| temp.as_file().sync_all())
                .map_err(|e| e.to_string())?;
            ylmcl_storage::atomic::publish_new_file(temp, &dest).map_err(|e| e.to_string())?;
            Ok(json!({"destination":dest}))
        }
        "panelLog" => {
            if b.provider == Provider::Pterodactyl {
                return pterodactyl::log(&b).await;
            }
            let v = request(&b, "api/protected_instance/outputlog", true, false).await?;
            Ok(json!(v.as_str().ok_or("面板没有返回文本日志")?))
        }

        _ => Err("不支持的面板请求".into()),
    }
}

async fn change_power(dir: &Path, id: &str, req: &Value) -> Result<Value, String> {
    let action = field(req, "action")?;
    let route = match action {
        "start" => "open",
        "stop" => "stop",
        "restart" => "restart",
        _ => return Err("未知实例操作".into()),
    };
    let token = field(req, "requestId")?;
    if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("请求编号无效".into());
    }
    let _guard = binding_guard(dir, id)?;
    let b = load(dir, id)?;
    if !b.power {
        return Err("这条连接仅允许查看；请重新授权后再操作。".into());
    }
    let observed = status(&b).await?;
    if b.provider == Provider::Pterodactyl
        && !observed["actions"]
            .as_array()
            .is_some_and(|v| v.iter().any(|p| p == action))
    {
        return Err("面板账号未授予该实例操作权限".into());
    }
    if !matches!(
        (action, observed["state"].as_str()),
        ("start", Some("stopped")) | ("restart" | "stop", Some("running"))
    ) {
        return Err("实例状态已改变，请刷新后重试".into());
    }
    let receipts = dir.join("requests");
    fs::create_dir_all(&receipts).map_err(|e| e.to_string())?;
    let mut marker = fs::File::create_new(receipts.join(format!("{id}-{token}"))).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "已提交过此请求，请刷新面板确认结果".into()
        } else {
            e.to_string()
        }
    })?;
    marker
        .write_all(action.as_bytes())
        .and_then(|()| marker.sync_all())
        .map_err(|e| e.to_string())?;
    if b.provider == Provider::Pterodactyl {
        return pterodactyl::power(&b, action).await;
    }
    let reply = request(&b, &format!("api/protected_instance/{route}"), true, true).await?;
    if reply["instanceUuid"] != b.instance {
        return Err("未收到目标实例的确认，请刷新查看，不会重发。".into());
    }
    Ok(json!({"accepted":true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoints_preserve_proxy_prefix_and_reject_plaintext_or_embedded_credentials() {
        for endpoint in [
            "http://example.com",
            "https://user:pass@example.com",
            "https://host/p?apikey=secret",
            "https://host/#/terminal",
            "file:///secret",
        ] {
            assert!(base_url(endpoint).is_err());
        }
        assert_eq!(
            base_url("https://test.invalid/desk")
                .unwrap()
                .join("api/auth")
                .unwrap()
                .as_str(),
            "https://test.invalid/desk/api/auth"
        );
        assert!(base_url("http://127.0.0.1:8123/").is_ok());
        assert!(file(Path::new("panels"), "../other").is_err());
    }
}
