//! Only loopback metadata and fresh local test records; never use a user profile.
mod loader;
use gpui_kit::Result;
use serde_json::json;
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    runtime::Runtime,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, DownloadRecipe, DownloadTaskState, ImportModpackRequest,
};

pub(super) struct Fixture {
    pub service: Arc<AppService>,
    pub task: String,
    _metadata: tokio::task::JoinHandle<()>,
    _storage: Option<tempfile::TempDir>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self._metadata.abort();
    }
}

impl Fixture {
    pub fn start(runtime: &Runtime, data: &Path, agent: bool) -> Result<Self> {
        let variant = if agent {
            std::env::var("YLMCL_REPLAY_LIBRARY").unwrap_or_default()
        } else {
            String::new()
        };
        let (endpoint, metadata,installer_java_candidates) = runtime.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let endpoint = format!("http://{}", listener.local_addr()?);
            let loader=if variant=="forge-flow"{
                Some(Arc::new(loader::Server::new(data,&endpoint)?))
            }else{None};
            let java=loader.as_ref().map(|server|server.java()).into_iter().collect();
            let task = tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let loader=loader.clone();
                    tokio::spawn(async move {
                        // Each test request is local and bounded; no forwarding.
                        let _ = tokio::time::timeout(Duration::from_secs(4), respond(stream,loader.as_deref())).await;
                    });
                }
            });
            Ok::<_, io::Error>((endpoint, task,java))
        })?;
        let pack_fixture = matches!(variant.as_str(), "pack-files" | "pack-pair");
        let service = Arc::new(
            AppService::new(AppConfig {
                pack_fixture,
                installer_java_candidates,
                pack_inbox: Some(data.join("Downloads")),
                manifest_url: format!("{endpoint}/manifest"),
                java_api_url: endpoint.clone(),
                fabric_meta_url: endpoint.clone(),
                modrinth_api_url: endpoint.clone(),
                forge_maven_url: endpoint.clone(),
                neoforge_maven_url: endpoint.clone(),
                assets_base_url: Some(endpoint),
                http_timeout: Duration::from_secs(2),
                ..crate::entry::profile_app_config(data)
            })
            .map_err(|e| io::Error::other(e.message))?,
        );
        // Consume the first-launch marker in our fresh profile. Calling the
        // bootstrap query does not actually start a scan of host game folders.
        service
            .version_scan_bootstrap()
            .map_err(|e| io::Error::other(e.message))?;
        if pack_fixture {
            std::fs::create_dir_all(data.join("Downloads"))?;
            let task = runtime
                .block_on(async {
                    let first = service.start_pack_file_fixture(data)?;
                    if variant == "pack-pair" {
                        service.start_download(DownloadRecipe::PreparePack(
                            ImportModpackRequest {
                                path: data.join("fixture.zip"),
                                keep_repair_materials: None,
                                update_from: None,
                                name: Some("远方灯塔 · 补件回放".into()),
                                java: None,
                            },
                        ))?;
                    }
                    Ok::<_, ylmcl_contract::CommandError>(first)
                })
                .map_err(|e| io::Error::other(e.message))?;
            return Ok(Self {
                service,
                task,
                _metadata: metadata,
                _storage: None,
            });
        }
        let storage = if variant == "worlds" {
            // A real encrypted store is created only by the test player's
            // explicit confirm. Never delegate this replay to a system picker.
            let root=tempfile::Builder::new().prefix("ylmcl-backup-").tempdir()?;
            std::fs::write(root.path().join(".ylmcl-test-root"),"offline world backup fixture")?;
            service.set_future_storage(ylmcl_app::storage_center::Area::History, Some(root.path()))
                .map_err(|e|io::Error::other(e.message))?;
            Some(root)
        } else if variant == "storage" {
            use ylmcl_app::storage_center::Area;
            let root = tempfile::tempdir()?;
            let relocate = |area| {
                service
                    .set_future_storage(area, Some(root.path()))
                    .map_err(|e| io::Error::other(e.message))
            };
            relocate(Area::Instances)?;
            let changed = relocate(Area::Trials)?;
            std::fs::rename(&changed, root.path().join("original-trials"))?;
            std::fs::create_dir(&changed)?;
            std::fs::write(
                changed.join("other-file"),
                b"must not measure as the original",
            )?;
            let missing = relocate(Area::Transport)?;
            std::fs::rename(&missing, root.path().join("offline"))?;
            Some(root)
        } else {
            None
        };
        if matches!(
            variant.as_str(),
            "launch-exit" | "launch-invalid" | "launch-ok"
        ) {
            let instance_id = launch_fixture(runtime, &service, data, &variant)?;
            service
                .select_instance(ylmcl_contract::SelectInstanceRequest { instance_id })
                .map_err(|e| io::Error::other(e.message))?;
            return Ok(Self {
                service,
                task: String::new(),
                _metadata: metadata,
                _storage: storage,
            });
        }
        let games: &[(&str, &str)] = match variant.as_str() {
            "empty" | "recovery" | "forge-flow" => &[],
            "installed" | "worlds" | "resource-drop" => &[
                ("云杉溪谷", "1.21.1"),
                ("日落群岛", "1.20.1"),
                ("极地列车", "1.21.1"),
            ],
            "twins" => &[
                ("云杉溪谷", "1.21.1"),
                ("云杉溪谷", "1.21.1"),
                (
                    "山巅驿站 · 多人协作生存与创造共同存档 · 冬季扩展整合包 2026.12 · Long name and customizations",
                    "1.20.1",
                ),
            ],
            "one" | "storage" => &[("云杉溪谷", "1.21.1")],
            "task-history" => &[
                ("白桦林远征", "1.21.1"), ("星空铁路", "1.20.1"), ("白桦林建造", "1.21.1"),
                ("旅行背包", "1.21.1"), ("北方农场", "1.21.1"), ("村庄漫游", "1.21.1"),
                ("海风小镇", "1.21.1"), ("雪峰步道", "1.21.1"), ("地下铁道", "1.21.1"),
                ("空岛挑战", "1.21.1"), ("南方森林", "1.21.1"), ("雨后山谷", "1.21.1"),
                ("月光营地", "1.21.1"), ("节日小屋", "1.21.1"),
            ],
            _ => &[
                ("林间生存 · 回放样本", "1.21.1"),
                ("岛屿建筑 · 回放样本", "1.20.1"),
            ],
        };
        let mut selected = None;
        for &(name, version) in games {
            let mut request = CreateInstanceRequest::new(name, version);
            if variant == "resource-drop" && name == "日落群岛" {
                request.components.push(ylmcl_contract::InstanceComponent {
                    id: "fabric".into(),
                    version: "0.16.10".into(),
                    source: None,
                });
            }
            let item = service
                .create_instance(request)
                .map_err(|e| io::Error::other(e.message))?;
            if variant == "task-history" || (selected.is_none()
                && matches!(variant.as_str(), "installed" | "twins" | "one" | "storage" | "worlds" | "resource-drop"))
            {
                // Full installer and task registry, loopback files, no game classes.
                let _runtime = runtime.enter();
                let job = service
                    .start_instance_install(&item.id)
                    .map_err(|e| io::Error::other(e.message))?;
                let result = runtime
                    .block_on(service.wait_download(&job.job_id))
                    .map_err(|e| io::Error::other(e.message))?;
                if result.state != DownloadTaskState::Succeeded {
                    return Err(io::Error::other(format!(
                        "Loopback install failed: {:?}",
                        result.state
                    ))
                    .into());
                }
                if matches!(variant.as_str(), "installed" | "resource-drop") {
                    for folder in ["Snowcap", "Snowcap Copy"] {
                        let dir = item.game_dir.join("saves").join(folder);
                        std::fs::create_dir_all(&dir)?;
                        std::fs::write(
                            dir.join("level.dat"),
                            crate::player::library::HISTORY_LEVEL,
                        )?;
                        if folder == "Snowcap" {
                            // The second namesake deliberately has no art.
                            let icon = image::RgbImage::from_fn(64, 64, |x, y| {
                                let a = (x as i32 - 19).unsigned_abs();
                                let b = (x as i32 - 48).unsigned_abs();
                                let ridge = (11 + a * 5 / 7).min(20 + b * 3 / 4);
                                image::Rgb(if y > 47 {
                                    [41, 89, 105]
                                } else if y > 40 {
                                    [38, 69, 68]
                                } else if y >= ridge + 6 {
                                    [68, 100, 125]
                                } else if y >= ridge {
                                    [243, 249, 254]
                                } else if (x as i32 - 48).abs() < 6 && (y as i32 - 12).abs() < 6 {
                                    [255, 238, 183]
                                } else {
                                    [122, 186, 222]
                                })
                            });
                            icon.save(dir.join("icon.png"))?;
                        }
                    }
                }
                selected = Some(item.id);
            }
        }
        if let Some(instance_id) = selected {
            service
                .select_instance(ylmcl_contract::SelectInstanceRequest { instance_id })
                .map_err(|e| io::Error::other(e.message))?;
        }
        if matches!(
            variant.as_str(),
            "empty" | "recovery" | "installed" | "twins" | "one" | "storage" | "worlds" | "forge-flow" | "resource-drop"
        ) {
            return Ok(Self {
                service,
                task: String::new(),
                _metadata: metadata,
                _storage: storage,
            });
        }
        let path = data.join("回放样本-损坏的整合包.mrpack");
        std::fs::write(&path, b"QA: intentionally invalid local archive")?;
        let task = runtime.block_on(async {
            let task = service
                .start_download(DownloadRecipe::PreparePack(ImportModpackRequest {
                    path,
                    keep_repair_materials: None,
                    update_from: None,
                    name: None,
                    java: None,
                }))
                .map_err(|e| io::Error::other(e.message))?;
            let id = task.task_id;
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let task = service
                        .download_status(&id)
                        .map_err(|e| io::Error::other(e.message))?;
                    if task.state == DownloadTaskState::Failed {
                        return Ok::<_, io::Error>(id);
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await?
        })?;
        Ok(Self {
            service,
            task,
            _metadata: metadata,
            _storage: storage,
        })
    }
}

// Intentionally inert client payload. This tests the real installation receipt
// and subsequent UI choice, never successful JVM startup or world entry.
const CLIENT: &str = "YLMCL UI replay fixture, no executable content";
const INDEX: &str = r#"{"objects":{}}"#;
async fn respond(mut stream: TcpStream,loader:Option<&loader::Server>) -> io::Result<()> {
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    while !request.windows(4).any(|pair| pair == b"\r\n\r\n") {
        let len = stream.read(&mut chunk).await?;
        if len == 0 || request.len() + len > 8_192 {
            return Ok(());
        }
        request.extend_from_slice(&chunk[..len]);
    }
    let first = request.split(|b| *b == b'\n').next().unwrap_or_default();
    let route = std::str::from_utf8(first)
        .ok()
        .and_then(|line| {
            line.strip_prefix("GET ")
                .or_else(|| line.strip_prefix("POST "))
        })
        .and_then(|line| line.split_ascii_whitespace().next())
        .unwrap_or_default();
    if let Some(server)=loader{
        return server.respond(route,&mut stream).await;
    }
    let endpoint = format!("http://{}", stream.local_addr()?);
    let fixture_page;
    // A minimal, non-executable ZIP with only a pack.mcmeta. Both metadata
    // requests and the checksum-verified file go through the loopback fixture.
    const PACK: &str = "UEsDBBQAAAAAAAAAIVqxGh0GQwAAAEMAAAALAAAAcGFjay5tY21ldGF7InBhY2siOnsicGFja19mb3JtYXQiOjM0LCJkZXNjcmlwdGlvbiI6Ik1vc3MgcGF0aCB8IHNhbXBsZSBvbmx5In19UEsBAhQAFAAAAAAAAAAhWrEaHQZDAAAAQwAAAAsAAAAAAAAAAAAAAAAAAAAAAHBhY2subWNtZXRhUEsFBgAAAAABAAEAOQAAAGwAAAAAAA==";
    let (status, body) = match route.split('?').next().unwrap_or_default() {
        "/version_files" => {
            let mut versions = serde_json::Map::new();
            for (name, symbol) in [("fern", "f"), ("hill", "h")] {
                let content = symbol.repeat(65536);
                let hash = ylmcl_storage::sha1_hex(content.as_bytes());
                let strong=ylmcl_storage::hash_bytes(content.as_bytes(),ylmcl_storage::HashAlgorithm::Sha512);
                versions.insert(hash.clone(),json!({"files":[{"hashes":{"sha1":hash,"sha512":strong},"size":content.len(),"url":format!("{endpoint}/{name}.jar")}]}));
            }
            fixture_page = serde_json::Value::Object(versions).to_string();
            ("200 OK", fixture_page.as_str())
        }
        "/fern.jar" | "/hill.jar" => {
            if String::from_utf8_lossy(&request).to_ascii_lowercase().contains("range: bytes=0-0") {
                static FIRST:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(true);
                if std::env::var_os("YLMCL_REPLAY_STOP_LINKS").is_some() && FIRST.swap(false,std::sync::atomic::Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_secs(6)).await;
                }
                let first=if route=="/fern.jar" {"f"}else{"h"};
                return stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\nContent-Range: bytes 0-0/65536\r\nConnection: close\r\n\r\n{first}").as_bytes()).await;
            }
            fixture_page = if route == "/fern.jar" { "f" } else { "h" }.repeat(65536);
            ("200 OK", fixture_page.as_str())
        }
        "/search" => {
            let url = reqwest::Url::parse(&format!("http://127.0.0.1{route}"))
                .map_err(io::Error::other)?;
            let number = |key, default| {
                url.query_pairs()
                    .find(|(k, _)| *k == key)
                    .and_then(|(_, value)| value.parse::<usize>().ok())
                    .unwrap_or(default)
            };
            let offset = number("offset", 0);
            let limit = number("limit", 20).min(50);
            let total = 97usize;
            let prefix = url
                .query_pairs()
                .find(|(k, _)| k == "query")
                .map_or_else(|| "feed".to_owned(), |(_, v)| v.into_owned());
            if prefix == "catalog-cancel-fixture" {
                tokio::time::sleep(Duration::from_millis(900)).await;
            } else if offset != 0 {
                tokio::time::sleep(Duration::from_millis(265)).await;
            }
            let hits = if prefix == "worldprobe" {
                vec![json!({"project_id":"worldprobe","slug":"worldprobe","title":"苔原地貌",
                    "description":"回放专用数据包","versions":["1.21.1"],"categories":["worldgen","datapack"]})]
            } else if prefix == "mossprobe" {
                vec![
                    json!({"project_id":"mossprobe","slug":"mossprobe","title":"青苔小径",
                            "description":"回放专用材质包","versions":["1.21.1"],"categories":["16x"]}),
                ]
            } else if prefix == "memoryprobe" {
                vec![json!({
                    "project_id":"memoryprobe","slug":"memoryprobe","title":"Replay Memory Probe",
                    "description":"Local metadata only","versions":["1.21.1"],"categories":["fabric"],
                })]
            } else {
                (offset..offset.saturating_add(limit).min(total))
                    .map(|i| {
                        let id = format!("{prefix}-{i:03}");
                        json!({
                            "project_id": id, "slug": id, "title": format!("回放项目 {id}"),
                            "description": "用于验证跨页、详情返回和键盘定位的本地样本",
                            "versions": ["1.21.1"], "display_categories": ["fabric"],
                            "client_side": "optional", "server_side": "optional",
                            "downloads": i,
                        })
                    })
                    .collect::<Vec<_>>()
            };
            let total_hits = if matches!(prefix.as_str(), "worldprobe" | "mossprobe" | "memoryprobe") {
                1
            } else {
                total
            };
            fixture_page = json!({
                "hits": hits, "offset": offset, "limit": limit, "total_hits": total_hits
            })
            .to_string();
            ("200 OK", fixture_page.as_str())
        }
        "/manifest" => {
            let versions = [
                ("1.21.1", "release", "2024-08-08"),
                ("1.20.1", "release", "2023-06-12"),
                ("25w01a", "snapshot", "2025-01-01"),
            ].map(|(id,kind,date)| json!({"id":id,"type":kind,"releaseTime":format!("{date}T12:00:00Z"),"time":format!("{date}T12:00:00Z"),"url":format!("{endpoint}/{id}.json")}));
            fixture_page =
                json!({"latest":{"release":"1.21.1","snapshot":"25w01a"},"versions":versions})
                    .to_string();
            ("200 OK", fixture_page.as_str())
        }
        path @ ("/1.21.1.json" | "/1.20.1.json" | "/25w01a.json") => {
            let version = path.trim_start_matches('/').trim_end_matches(".json");
            fixture_page=json!({"id":version,"type":"release","mainClass":"fixture.NoGame",
                "assetIndex":{"id":"fixture","url":format!("{endpoint}/index"),"sha1":ylmcl_storage::sha1_hex(INDEX.as_bytes()),"size":INDEX.len()},
                "downloads":{"client":{"url":format!("{endpoint}/client"),"sha1":ylmcl_storage::sha1_hex(CLIENT.as_bytes()),"size":CLIENT.len()}},
                "libraries":[]}).to_string();
            ("200 OK", fixture_page.as_str())
        }
        "/client" => ("200 OK", CLIENT),
        "/index" => ("200 OK", INDEX),
        "/v3/info/available_releases" | "/info/available_releases" => (
            "200 OK",
            r#"{"available_lts_releases":[8,17,21],"available_releases":[8,17,21],"most_recent_feature_release":21,"most_recent_feature_version":21,"most_recent_lts":21,"tip_version":22}"#,
        ),
        "/project/worldprobe" => (
            "200 OK",
            r#"{"id":"worldprobe","slug":"worldprobe","project_type":"mod","categories":["worldgen"],"title":"苔原地貌"}"#,
        ),
        "/project/mossprobe" => (
            "200 OK",
            r#"{"id":"mossprobe","slug":"mossprobe","project_type":"resourcepack","title":"青苔小径"}"#,
        ),
        path @ ("/project/mossprobe/version" | "/version/mossfile" | "/moss.zip" | "/project/worldprobe/version" | "/version/worldfile") => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(PACK)
                .map_err(io::Error::other)?;
            if path == "/moss.zip" {
                stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).as_bytes()).await?;
                return stream.write_all(&bytes).await;
            }
            let (file, project, title, loader) = if path.contains("world") {
                ("worldfile", "worldprobe", "苔原地貌", "datapack")
            } else {
                ("mossfile", "mossprobe", "林间小径", "minecraft")
            };
            let version = json!({"id":file,"project_id":project,"name":title,"version_number":"1.0",
                "version_type":"release","game_versions":["1.21.1"],"loaders":[loader],"dependencies":[],
                "files":[{"filename":"moss.zip","primary":true,"size":bytes.len(),"url":format!("{endpoint}/moss.zip"),
                        "hashes":{"sha1":ylmcl_storage::sha1_hex(&bytes)}}]});
            fixture_page = if path.starts_with("/version/") {
                version.to_string()
            } else {
                json!([version]).to_string()
            };
            ("200 OK", fixture_page.as_str())
        }
        "/project/memoryprobe/version" => (
            "200 OK",
            r#"[{"id":"memoryfile","name":"Replay Release","version_number":"1.0","version_type":"release","game_versions":["1.21.1"],"loaders":["fabric"],"files":[{"filename":"replay-memory.jar","primary":true,"size":1,"hashes":{"sha1":"0000000000000000000000000000000000000000"}}]}]"#,
        ),
        _ => ("404 Not Found", "{}"),
    };
    let headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.shutdown().await
}

// Exercise a real Java process in a disposable profile using only this fixed
// witness and an explicit developer JDK, with no arbitrary command input.
fn launch_fixture(
    runtime: &Runtime,
    app: &AppService,
    data: &Path,
    variant: &str,
) -> Result<String> {
    use std::{os::windows::process::CommandExt, process::Command};
    let bin = std::path::PathBuf::from(
        std::env::var_os("YLMCL_COMPAT_JDK")
            .ok_or_else(|| io::Error::other("requires YLMCL_COMPAT_JDK"))?,
    )
    .join("bin");
    let root = data.join("launch-witness");
    let name = "云杉溪谷";
    let version = root.join("versions").join(name);
    std::fs::create_dir_all(&version)?;
    let source = root.join("LaunchFeedback.java");
    std::fs::write(
        &source,
        r#"public class LaunchFeedback {
        public static void main(String[] args) throws Exception {
            System.out.println("YLMCL-WITNESS-MAIN");
            System.out.println("Authorization: Bearer FAKE-DO-NOT-COPY");
            System.out.println("--accessToken TEST-REDACTION-ONLY");
            Thread.sleep(2000);
            if (java.util.Arrays.asList(args).contains("fail")) throw new IllegalStateException("YLMCL-WITNESS-EXIT");
        }
    }"#,
    )?;
    let run = |tool: &str, args: &[&std::ffi::OsStr]| -> io::Result<()> {
        let status = Command::new(bin.join(tool))
            .creation_flags(0x08000000)
            .args(args)
            .status()?;
        if !status.success() {
            return Err(io::Error::other("witness build failed"));
        }
        Ok(())
    };
    run(
        "javac.exe",
        &["--release".as_ref(), "17".as_ref(), source.as_os_str()],
    )?;
    let jar = version.join(format!("{name}.jar"));
    run(
        "jar.exe",
        &[
            "cf".as_ref(),
            jar.as_os_str(),
            "-C".as_ref(),
            root.as_os_str(),
            "LaunchFeedback.class".as_ref(),
        ],
    )?;
    let libs = if variant == "launch-invalid" {
        vec![json!({"name":"fixture:missing:1"})]
    } else {
        vec![]
    };
    let args = if variant == "launch-ok" {
        vec![]
    } else {
        vec!["fail"]
    };
    let doc = json!({"id":name,"clientVersion":"1.20.1","type":"release","mainClass":"LaunchFeedback",
        "javaVersion":{"majorVersion":17},"arguments":{"jvm":["-cp","${classpath}"],"game":args},"libraries":libs,
        "downloads":{"client":{"url":"http://127.0.0.1:1/cache-only.jar","sha1":ylmcl_storage::sha1_hex(&std::fs::read(&jar)?),"size":jar.metadata()?.len()}}});
    std::fs::write(version.join(format!("{name}.json")), doc.to_string())?;
    runtime
        .block_on(app.add_java(bin.join("java.exe")))
        .map_err(|e| io::Error::other(e.message))?;
    Ok(app
        .add_version_root(ylmcl_contract::AddVersionRootRequest { path: root })
        .map_err(|e| io::Error::other(e.message))?
        .versions[0]
        .instance_id
        .clone()
        .ok_or_else(|| io::Error::other("missing witness"))?)
}
