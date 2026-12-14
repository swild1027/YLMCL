//! Opt-in, local QA supplement for the otherwise empty agent-operator.
//! The normal signed installer, manager requests and GPUI workspace do all the
//! work. Never accepts a profile, a server root or an IPC address from the driver.
use gpui_kit::Result;
use serde_json::{Value, json};
use std::{
    fs, io,
    net::TcpListener,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use ylmcl_app::AppService;
use ylmcl_contract::{AddVersionRootRequest, GetVersionSettingsRequest, JavaSelection};
use ylmcl_desktop_host::{
    suite::{request, request_existing},
    suite_install,
};

pub(super) struct Sample {
    data: PathBuf,
    _sandbox: tempfile::TempDir,
    server: Option<String>,
    closed: bool,
}

fn input(key: &str) -> Result<PathBuf> {
    let value =
        std::env::var_os(key).ok_or_else(|| io::Error::other(format!("Signed QA needs {key}")))?;
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(io::Error::other(format!("Expected an absolute path for {key}")).into());
    }
    Ok(path)
}

impl Sample {
    pub(super) fn open(data: &Path, service: &AppService) -> Result<Option<Self>> {
        let Some(mode) = std::env::var_os("YLMCL_REPLAY_OPERATOR") else {
            return Ok(None);
        };
        let local = mode == "local";
        if !local && mode != "ready" {
            return Err(io::Error::other("Expected ready or local").into());
        }
        let sandbox = tempfile::Builder::new()
            .prefix("ylmcl-qa-worlds-")
            .tempdir()?;
        suite_install::install(data, &input("YLMCL_OPERATOR_QA_SUITE")?)
            .map_err(io::Error::other)?;
        let mut sample = Self {
            data: data.to_owned(),
            _sandbox: sandbox,
            server: None,
            closed: false,
        };
        if local {
            sample.register(service)?
        }
        Ok(Some(sample))
    }

    fn register(&mut self, service: &AppService) -> Result<()> {
        let witnesses = input("YLMCL_OPERATOR_QA_ROOT")?;
        let java = input("YLMCL_COMPAT_JDK")?.join("bin/java.exe");
        if !java.is_file() {
            return Err(io::Error::other("Missing QA Java").into());
        }
        let root = self._sandbox.path();
        let server = root.join("云杉港 · 联跑样本");
        let game = root.join("本机客户端库");
        let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        fs::create_dir_all(server.join("world"))?;
        fs::write(
            server.join("world/level.dat"),
            crate::player::library::HISTORY_LEVEL,
        )?;
        fs::copy(
            witnesses.join("join-witness-server.jar"),
            server.join("fixture-server.jar"),
        )?;
        fs::write(
            server.join("server.properties"),
            format!("server-ip=127.0.0.1\nserver-port={port}\nlevel-name=world\nmax-players=8\n"),
        )?;
        let rpc = |v: Value| request(&self.data, v).map_err(io::Error::other);
        let row = rpc(json!({"op":"register","root":server}))?;
        let id = row["id"]
            .as_str()
            .ok_or_else(|| io::Error::other("No fixture server id"))?
            .to_owned();
        self.server = Some(id.clone());

        fs::create_dir_all(game.join("assets/indexes"))?;
        fs::write(
            game.join("assets/indexes/witness.json"),
            r#"{"objects":{}}"#,
        )?;
        for version in ["1.20.1", "1.21.1"] {
            let dir = game.join("versions").join(version);
            fs::create_dir_all(&dir)?;
            fs::copy(
                witnesses.join("join-witness-client.jar"),
                dir.join(format!("{version}.jar")),
            )?;
            let meta = json!({"id":version,"type":"release","mainClass":"JoinWitness",
                "javaVersion":{"majorVersion":17},"libraries":[],
                "assetIndex":{"id":"witness","url":"https://fixture.invalid/index.json"},
                "arguments":{"game":["--gameDir","${game_directory}"],"jvm":["-cp","${classpath}"]}});
            fs::write(dir.join(format!("{version}.json")), meta.to_string())?;
        }
        let pool = service
            .add_version_root(AddVersionRootRequest { path: game })
            .map_err(|e| io::Error::other(e.message))?;
        let mut clients = Vec::new();
        for registered in pool.versions {
            let Some(instance_id) = registered.instance_id else {
                continue;
            };
            let mut settings = service
                .version_settings(&GetVersionSettingsRequest {
                    instance_id: instance_id.clone(),
                })
                .map_err(|e| io::Error::other(e.message))?
                .settings;
            settings.java = JavaSelection::Path { path: java.clone() };
            service
                .set_version_settings(ylmcl_contract::SetVersionSettingsRequest {
                    instance_id: instance_id.clone(),
                    settings,
                })
                .map_err(|e| io::Error::other(e.message))?;
            clients.push(instance_id);
        }
        if clients.len() != 2 {
            return Err(io::Error::other("Both client versions are required").into());
        }
        let mut prefs = rpc(json!({"op":"preferences","id":id}))?;
        prefs["java"] = json!(java);
        prefs["jar"] = json!("fixture-server.jar");
        prefs["jvmArgs"] = json!("-Xmx128M");
        prefs["clients"] = json!(clients);
        rpc(json!({"op":"savePreferences","id":id,"preferences":prefs}))?;
        ylmcl_storage::write_atomic_blocking(
            self.data.join("native-desktop/operator-selection.json"),
            &serde_json::to_vec(&id)?,
        )?;
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        // A script can abort with its own JVM still running. Only address the
        // registration created above in this temporary profile.
        if let Some(id) = &self.server {
            let deadline = Instant::now() + Duration::from_secs(6);
            let mut stopping = false;
            loop {
                let status = request_existing(&self.data, json!({"op":"status","id":id}), deadline)
                    .map_err(io::Error::other)?;
                if status.is_none_or(|r| matches!(r["state"].as_str(), Some("stopped" | "failed")))
                {
                    break;
                }
                if !stopping {
                    request_existing(&self.data,json!({"op":"stop","id":id,"requestId":uuid::Uuid::new_v4().simple().to_string()}),deadline)
                        .map_err(io::Error::other)?;
                    stopping = true;
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::other("QA server did not stop").into());
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
        suite_install::deactivate(&self.data).map_err(io::Error::other)?;
        self.closed = true;
        Ok(())
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
