//! The signed manager owns the server target; the player library owns the client.
use super::*;

#[derive(Clone)]
pub(crate) struct JoinTarget {
    pub(crate) data: PathBuf,
    pub(crate) server: String,
    pub(crate) caption: String,
    pub(crate) generation: String,
    pub(crate) port: u16,
    pub(crate) check_only: bool,
    pub(crate) reviewed: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) trial: bool,
}

#[derive(Deserialize)]
struct Endpoint {
    port: u16,
    version: Option<String>,
}

pub(crate) struct JoinClient {
    pub(crate) instance: String,
    pub(crate) target: JoinTarget,
}

pub(crate) struct ClientReview {
    pub summary: String,
    pub notes: Arc<Vec<String>>,
    pub share: Option<Arc<str>>,
    pub attention: bool,
    pub token: String,
    facts: Value,
}

// The only portable data is the validated operator declaration. Never
// serialize an RPC reply, client inventory, pending file or endpoint for friends.
fn declaration(review: &Value) -> Result<Option<String>, String> {
    use ylmcl_contract::player::ServerRequirementDeclaration;
    if review["invalid"] != false || review.get("declaration").is_none() {
        return Err("无法确认已保存的声明，请服主检查后重新核对。".into());
    }
    if review["declaration"].is_null() {
        return Ok(None);
    }
    let parsed: ServerRequirementDeclaration = decode(review["declaration"].clone(), "服主声明")?;
    parsed.validate().map_err(|e| e.message)?;
    if parsed.requirements.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&parsed)
        .map(Some)
        .map_err(|e| e.to_string())
}

impl JoinTarget {
    fn facts(&self, client: &str) -> Result<Value, String> {
        let value = request(
            &self.data,
            json!({"op":"clientReview","id":self.server,"client":client}),
        );
        match value {
            Err(e) if e == "未知管理操作" => self.legacy_review(client),
            other => other,
        }
    }

    fn legacy_review(&self, client: &str) -> Result<Value, String> {
        let prefs: Prefs = rpc(&self.data, &self.server, "preferences")?;
        if !prefs.clients.iter().any(|c| c == client) {
            return Err("客户端关联已改变，请刷新。".into());
        }
        let record = request(
            &self.data,
            json!({"op":"serverRequirements","id":self.server}),
        );
        match record {
            Ok(v) if v.is_null() || v["serverId"] == self.server => {
                Ok(json!({"legacy":true,"invalid":false,"declaration":v}))
            }
            _ => Ok(json!({"legacy":true,"invalid":true})),
        }
    }

    pub(crate) fn review(
        &self,
        app: &AppService,
        instance: &ylmcl_contract::InstanceSummary,
    ) -> Result<ClientReview, String> {
        if !instance.installed {
            return Err("此客户端尚未安装完成或已移除。".into());
        }
        let review = self.facts(&instance.id)?;
        let mut notes = Vec::new();
        let mut share = None;
        let mut attention = false;
        let mut decisions = Value::Null;
        let summary = match declaration(&review) {
            Err(e) => {
                attention = true;
                e
            }
            Ok(None) => "服主未列出必需 Mod，无法据此判断兼容性。".into(),
            Ok(Some(text)) => {
                let result = app.check_server_declaration(&instance.id, &text);
                share = Some(Arc::from(text));
                match result {
                    Ok(report) => {
                        attention =
                            !report.required_changes.is_empty() || !report.unknown.is_empty();
                        decisions = json!(report.evidence);
                        let title = format!(
                            "满足 {} 项 · 需要变更 {} 项 · 依据不足 {} 项",
                            report.declarations_satisfied.len(),
                            report.required_changes.len(),
                            report.unknown.len()
                        );
                        notes.extend(report.required_changes);
                        notes.extend(report.unknown);
                        for item in report.evidence.iter().filter(|e| e.status != "satisfied") {
                            if let Some(version) = &item.expected_version {
                                notes.push(format!("{} · 声明版本 {version}", item.mod_id));
                            }
                            if let Some(hash) = &item.expected_sha1 {
                                notes.push(format!("{} · SHA-1 {hash}", item.mod_id));
                            }
                        }
                        title
                    }
                    Err(e) => {
                        attention = true;
                        format!("本机环境未能核对：{}", e.message)
                    }
                }
            }
        };
        let client = instance.game_version().unwrap_or("待确认");
        notes.insert(
            0,
            format!(
                "客户端 {client} · {} {}",
                if self.generation.is_empty() {
                    "服务端配置"
                } else {
                    "服务端"
                },
                self.version.as_deref().unwrap_or("版本待确认")
            ),
        );
        if self
            .version
            .as_deref()
            .is_some_and(|v| Some(v) != instance.game_version())
        {
            notes.insert(1, "游戏版本不一致，请先确认客户端和服务端的版本。".into());
            attention = true;
        }
        if review["trial"] == true {
            notes.insert(
                1,
                "测试副本独立维护声明和关联。请确认它们仍适用于此备份。".into(),
            );
        }
        if review["legacy"] == true {
            attention = true;
            notes.push("旧套件只能核对部分启动信息，无法证明端口归属。".into());
        }
        if review["legacy"] != true && !review["changes"].is_number() {
            notes.insert(1, "未能读取维护草稿，变更范围待确认。".into());
        }
        if review["changes"].as_u64().is_some_and(|n| n > 0) {
            notes.insert(
                1,
                format!(
                    "另有 {} 项维护草稿，未计入本次核对。维护后请重新核对声明。",
                    review["changes"]
                ),
            );
            if review["connectionEdit"] == true {
                notes.insert(2, "服务器配置待改，重启后请重新确认地址。".into());
            }
        }
        let token = ylmcl_storage::sha1_hex(
            json!([
                review,
                decisions,
                summary,
                instance.id,
                instance.game_dir,
                instance.install_revision,
                client
            ])
            .to_string()
            .as_bytes(),
        );
        Ok(ClientReview {
            summary,
            notes: Arc::new(notes),
            share,
            attention,
            token,
            facts: review,
        })
    }

    fn endpoint(
        &self,
        client: &str,
        version: Option<&str>,
        expected: Option<&Value>,
    ) -> Result<u16, String> {
        if self.check_only {
            return Err("只读核对不能启动游戏。".into());
        }
        let endpoint = match request(
            &self.data,
            json!({
                "op":"clientJoinTarget","id":self.server,"client":client,
                "generation":self.generation,"port":self.port,"review":expected.is_some()
            }),
        ) {
            Ok(value) => {
                if let Some(facts) = expected
                    && facts["legacy"] != true
                    && (value["review"] != *facts || value["generation"] != self.generation)
                {
                    return Err("核对期间服主声明或维护计划已变化，请重新核对。".into());
                }
                decode(value, "clientJoinTarget")?
            }
            Err(e)
                if e == "未知管理操作" && expected.is_none_or(|facts| facts["legacy"] == true) =>
            {
                self.legacy_endpoint(&self.data, client)?
            }
            Err(e) => return Err(e),
        };
        verify_endpoint(&endpoint, self.port, version)
    }

    pub(crate) async fn resolve(
        &self,
        app: Arc<AppService>,
        client: String,
    ) -> Result<u16, String> {
        let target = self.clone();
        tokio::task::spawn_blocking(move || {
            let instance = app.visible_instance(&client).map_err(|e| e.message)?;
            if !instance.installed {
                return Err("客户端安装已变化。".into());
            }
            target.endpoint(&client, instance.game_version(), None)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub(crate) fn recheck(&self, app: &AppService, client: &str) -> Result<(), String> {
        let instance = app.visible_instance(client).map_err(|e| e.message)?;
        let check = self.review(app, &instance)?;
        if self.reviewed.as_ref() != Some(&check.token) {
            return Err("客户端、服主声明或维护计划已变化。请回到运行概况重新核对。".into());
        }
        self.endpoint(client, instance.game_version(), Some(&check.facts))
            .map(drop)
    }

    fn legacy_endpoint(&self, data: &Path, client: &str) -> Result<Endpoint, String> {
        let prefs: Prefs = rpc(data, &self.server, "preferences")?;
        if !prefs.clients.iter().any(|i| i == client) {
            return Err("此客户端已不再关联这台服务器。".into());
        }
        let mut endpoint: Endpoint = rpc(data, &self.server, "details")?;
        let status: Status = rpc(data, &self.server, "status")?;
        if status.state != "running" || status.generation.as_ref() != Some(&self.generation) {
            return Err("这次服务端运行已结束或已变化，请重新选择连接。".into());
        }
        if let Some(port) = status.local_port {
            endpoint.port = port;
        }
        Ok(endpoint)
    }
}

fn verify_endpoint(
    endpoint: &Endpoint,
    expected_port: u16,
    client_version: Option<&str>,
) -> Result<u16, String> {
    if endpoint.port == 0 || endpoint.port != expected_port {
        return Err("服务器端口已变化，请重新核对连接地址。".into());
    }
    if let Some(version) = endpoint.version.as_deref()
        && client_version != Some(version)
    {
        return Err(format!("服务端为 {version}，请选择同版本的客户端。"));
    }
    Ok(endpoint.port)
}

#[cfg(test)]
mod tests {
    use super::{Endpoint, verify_endpoint};

    #[test]
    fn portable_rules_exclude_local_details_and_do_not_accept_disk_evidence() {
        use serde_json::json;
        let mut facts = json!({"invalid":false,"revision":"local-only","declaration":{
            "format":1,"source":"operator_declaration","serverId":"private","requirements":[{"mod_id":"example"}]
        }});
        let text = super::declaration(&facts).unwrap().unwrap();
        assert!(!text.contains("private") && !text.contains("local-only"));
        facts["declaration"]["source"] = json!("disk");
        assert!(super::declaration(&facts).is_err());
        facts["declaration"] = serde_json::Value::Null;
        assert!(super::declaration(&facts).unwrap().is_none());
        facts["invalid"] = json!(true);
        assert!(super::declaration(&facts).is_err());
    }

    #[test]
    fn local_client_checks_version_and_port_without_retargeting() {
        let known = Endpoint {
            port: 25566,
            version: Some("1.20.1".into()),
        };
        assert_eq!(
            verify_endpoint(&known, 25566, Some("1.20.1")).unwrap(),
            25566
        );
        assert!(verify_endpoint(&known, 25565, Some("1.20.1")).is_err());
        assert!(verify_endpoint(&known, 25566, Some("1.21.1")).is_err());
        assert!(verify_endpoint(&known, 25566, None).is_err());
        let unknown = Endpoint {
            port: 25566,
            version: None,
        };
        assert_eq!(
            verify_endpoint(&unknown, 25566, Some("1.20.1")).unwrap(),
            25566
        );
    }
}

#[cfg(all(test, windows))]
#[path = "client_join_fixture.rs"]
mod signed_fixture;
