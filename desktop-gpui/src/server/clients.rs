//! The signed manager owns the server target; the player library owns the client.
use super::*;

#[derive(Clone)]
pub(crate) struct JoinTarget {
    pub(crate) data: PathBuf,
    pub(crate) server: String,
    pub(crate) caption: String,
    pub(crate) generation: String,
    pub(crate) port: u16,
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

impl JoinTarget {
    pub(crate) async fn resolve(
        &self,
        app: Arc<AppService>,
        client: String,
    ) -> Result<u16, String> {
        let target = self.clone();
        tokio::task::spawn_blocking(move || {
            let instance = app
                .list_instances()
                .map_err(|e| e.message)?
                .instances
                .into_iter()
                .find(|i| i.id == client && i.installed)
                .ok_or("此客户端已移除、隐藏或尚未安装完成。请回到实例库核对。")?;
            let endpoint = match request(
                &target.data,
                json!({
                    "op":"clientJoinTarget","id":target.server,"client":client,
                    "generation":target.generation,"port":target.port
                }),
            ) {
                Ok(value) => decode(value, "clientJoinTarget")?,
                Err(e) if e == "未知管理操作" => {
                    target.legacy_endpoint(&target.data, &client)?
                }
                Err(e) => return Err(e),
            };
            verify_endpoint(&endpoint, target.port, instance.game_version())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    fn legacy_endpoint(&self, data: &Path, client: &str) -> Result<Endpoint, String> {
        let prefs: Prefs = rpc(data, &self.server, "preferences")?;
        if !prefs.clients.iter().any(|i| i == client) {
            return Err("此客户端已不再关联这台服务器。".into());
        }
        let endpoint = rpc(data, &self.server, "details")?;
        let status: Status = rpc(data, &self.server, "status")?;
        if status.state != "running" || status.generation.as_ref() != Some(&self.generation) {
            return Err("这次服务端运行已结束或已变化，请重新选择连接。".into());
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
