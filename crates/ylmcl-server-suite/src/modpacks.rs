use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Stdio,
};

use crate::build_task::Build;
use serde::{Deserialize, Serialize};
use ylmcl_contract::{ResourceSource, ServerPackCompanion, ServerPackDownload};
use ylmcl_core::{modrinth, PackLoader};
use ylmcl_download::DownloadSpec;
use ylmcl_orchestrator::zip::PackArchive;
use ylmcl_storage::FileHash;
use ylmcl_suite_ipc::creation::Phase;

use crate::{creation, inspect};

pub const MANAGED_TARGET: &str = "managed-server";
const RECEIPT: &str = ".ylmcl-server.json";
const MAX_ARTIFACT: u64 = 8 * 1024 * 1024 * 1024;
const CURSEFORGE_HOSTS: &[&str] = &[
    "mediafilez.forgecdn.net",
    "media.forgecdn.net",
    "edge.forgecdn.net",
    "mediafiles.forgecdn.net",
];

#[derive(Serialize, Deserialize)]
pub struct Launch {
    pub name: String,
    pub version: String,
    pub kind: String,
    pub java: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creation_job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_source: Option<String>,
    target: Target,
}

#[derive(Serialize, Deserialize)]
enum Target {
    Jar(String),
    Arguments { loader: String, coordinate: String },
}

pub fn launch(root: &Path) -> Result<Option<Launch>, String> {
    let file = root.join(RECEIPT);
    match fs::symlink_metadata(&file) {
        Ok(_) => {
            if inspect::plain(&file)?.len() > 16384 {
                return Err("服务端安装记录过大".into());
            }
            serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
                .map(Some)
                .map_err(|e| format!("服务端安装记录无效：{e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn args_path(loader: &str, coordinate: &str) -> Result<String, String> {
    creation::segment(coordinate)?;
    let group = match loader {
        "forge" => "net/minecraftforge/forge",
        "neoforge" => "net/neoforged/neoforge",
        _ => return Err("未知服务端启动类型".into()),
    };
    Ok(format!("libraries/{group}/{coordinate}/win_args.txt"))
}

pub struct Entry {
    pub target: Vec<String>,
    pub stock: Option<Vec<String>>,
    pub identity: serde_json::Value,
}
pub fn arguments(root: &Path, jar: &str) -> Result<Entry, String> {
    if jar != MANAGED_TARGET && !jar.to_ascii_lowercase().ends_with(".jar") {
        let loader = stock_loader(root)
            .filter(|l| l.entry == jar)
            .ok_or("加载器的标准启动入口已改变，请重新核对。")?;
        return Ok(Entry {
            target: vec![format!("@{}", loader.args), "nogui".into()],
            stock: Some(loader.options),
            identity: serde_json::json!({"version":loader.game,"kind":loader.family}),
        });
    }
    if jar == MANAGED_TARGET {
        let launch = launch(root)?.ok_or("找不到服务端启动记录")?;
        let target = match launch.target {
            Target::Jar(jar) => jar_arguments(root, &jar),
            Target::Arguments { loader, coordinate } => {
                let path = args_path(&loader, &coordinate)?;
                if !inspect::plain(&root.join(&path))?.is_file() {
                    return Err("找不到加载器的启动参数文件".into());
                }
                Ok(vec![format!("@{path}"), "nogui".into()])
            }
        }?;
        return Ok(Entry {
            target,
            stock: None,
            identity: serde_json::json!({"version":launch.version,"kind":launch.kind,"clientSource":launch.client_source}),
        });
    }
    Ok(Entry {
        target: jar_arguments(root, jar)?,
        stock: None,
        identity: inspect::selected_core(&root.join(jar)),
    })
}

pub struct StockLoader {
    pub family: &'static str,
    pub entry: String,
    pub game: Option<String>,
    args: String,
    pub options: Vec<String>,
}

// Interpret only a stock installer invocation; never execute batch commands.
pub fn stock_loader(root: &Path) -> Option<StockLoader> {
    let script = root.join("run.bat");
    let options = root.join("user_jvm_args.txt");
    if !inspect::plain(&script).ok()?.is_file()
        || fs::metadata(&script).ok()?.len() > 16384
        || !inspect::plain(&options).ok()?.is_file()
        || fs::metadata(&options).ok()?.len() > 8192
    {
        return None;
    }
    let opts = fs::read_to_string(options).ok()?;
    let options = crate::jvm::options(
        &opts
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n"),
    )
    .ok()?;
    let text = fs::read_to_string(script).ok()?;
    let lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.to_ascii_lowercase().starts_with("rem "))
        .collect();
    let [off, cmd, pause] = lines.as_slice() else {
        return None;
    };
    if !off.eq_ignore_ascii_case("@echo off") || !pause.eq_ignore_ascii_case("pause") {
        return None;
    }
    let parts: Vec<_> = cmd.split_whitespace().collect();
    let [java, jvm, args, "%*"] = parts.as_slice() else {
        return None;
    };
    if !java.eq_ignore_ascii_case("java") || !jvm.eq_ignore_ascii_case("@user_jvm_args.txt") {
        return None;
    }
    let args = args.strip_prefix('@')?.replace('\\', "/");
    let (family, coord) = if let Some(c) = args.strip_prefix("libraries/net/minecraftforge/forge/")
    {
        ("Forge", c)
    } else {
        (
            "NeoForge",
            args.strip_prefix("libraries/net/neoforged/neoforge/")?,
        )
    };
    let coord = coord.strip_suffix("/win_args.txt")?;
    creation::segment(coord).ok()?;
    let file = root.join(&args);
    let meta = inspect::plain(&file).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    let text = fs::read_to_string(file).ok()?;
    let game = text
        .split_whitespace()
        .skip_while(|w| *w != "--fml.mcVersion")
        .nth(1)
        .map(str::to_owned)
        .or_else(|| {
            (family == "Forge")
                .then(|| coord.split_once('-').map(|(game, _)| game.to_owned()))
                .flatten()
        });
    Some(StockLoader {
        family,
        entry: format!("{}-{coord}", family.to_ascii_lowercase()),
        game,
        options,
        args,
    })
}

// This is permission to try the local capability handshake, not proof of hot-backup support.
pub fn capture_target(
    root: &Path,
    selected: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    if let Some(jar) = selected.filter(|s| s.to_ascii_lowercase().ends_with(".jar")) {
        return Ok(
            inspect::modded_jar_kind(root, jar).map(|kind| (jar.to_owned(), kind.to_owned()))
        );
    }
    let facts = inspect::inspect(root)?;
    let kind = facts["kind"].as_str().unwrap_or("");
    if !matches!(kind, "Forge" | "NeoForge" | "Fabric" | "Paper" | "Bukkit") {
        return Ok(None);
    }
    let entry = if facts["managed"] == true {
        MANAGED_TARGET
    } else if let Some(jar) = facts["launchJar"].as_str() {
        jar
    } else {
        return Ok(None);
    };
    Ok(selected
        .filter(|s| !s.is_empty())
        .is_none_or(|s| s == entry)
        .then(|| (entry.into(), kind.into())))
}
fn jar_arguments(root: &Path, jar: &str) -> Result<Vec<String>, String> {
    if !inspect::filename(jar)
        || !jar.to_ascii_lowercase().ends_with(".jar")
        || !inspect::plain(&root.join(jar))?.is_file()
    {
        return Err("请选择服务端目录内的 JAR".into());
    }
    Ok(vec!["-jar".into(), jar.into(), "nogui".into()])
}

fn segments(path: &str) -> Result<(), String> {
    if path
        .trim_end_matches('/')
        .split('/')
        .any(|part| !inspect::filename(part))
    {
        return Err(format!("安装包路径无效：{path}"));
    }
    Ok(())
}

fn upstream(raw: &str, hosts: &[&str]) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| hosts.contains(&host))
    })
}

fn validate_names<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = HashSet::new();
    for name in names {
        segments(name)?;
        if !seen.insert(name.trim_end_matches('/').to_lowercase()) {
            return Err(format!("安装包内路径重名：{name}"));
        }
    }
    Ok(())
}

async fn download(
    build: &Build,
    path: &Path,
    urls: Vec<String>,
    sha1: &str,
    size: Option<u64>,
    report: bool,
) -> Result<(), String> {
    if size.is_some_and(|n| n == 0 || n > MAX_ARTIFACT) {
        return Err("下载文件大小超出限制".into());
    }
    let hash = FileHash::new("sha1", sha1).map_err(|e| e.to_string())?;
    let spec = DownloadSpec::with_checksum(urls, hash, size);
    build
        .file(&spec, path, size.unwrap_or(MAX_ARTIFACT), report)
        .await
}

pub fn client_roots(data: &Path, ids: &serde_json::Value) -> Vec<PathBuf> {
    if !ids.is_array() {
        return Vec::new();
    }
    let Some(suite) = data
        .parent()
        .filter(|p| p.ends_with("server-suite") && data.ends_with("data"))
    else {
        return Vec::new();
    };
    let Some(profile) = suite.parent() else {
        return Vec::new();
    };
    // Manager accepts IDs only. Additional roots must come from the local
    // placement registry and still identify the originally selected directory.
    let mut roots = vec![profile.join("instances")];
    let path = profile.join("storage-locations.json");
    if inspect::plain(&path).is_ok_and(|m| m.is_file() && m.len() < 1024 * 1024) {
        if let Some(layout) = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        {
            for loc in std::iter::once(&layout["current"]["Instances"]).chain(
                layout["prior"]["Instances"]
                    .as_array()
                    .into_iter()
                    .flatten(),
            ) {
                let Some(path) = loc["path"].as_str().map(PathBuf::from) else {
                    continue;
                };
                let Ok(identity) = serde_json::from_value::<ylmcl_storage::deployment::Identity>(
                    loc["id"].clone(),
                ) else {
                    continue;
                };
                if path.is_absolute()
                    && path
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("YLMCL-Instances-"))
                    && path.canonicalize().is_ok_and(|p| p == path)
                    && ylmcl_storage::directory_identity(&path).ok().flatten() == Some(identity)
                {
                    roots.push(path)
                }
            }
        }
    }
    roots.retain(|root| inspect::plain(root).is_ok_and(|m| m.is_dir()));
    ids.as_array()
        .into_iter()
        .flatten()
        .take(8)
        .filter_map(|value| {
            let id = value.as_str()?;
            let suffix = id.strip_prefix("pack-")?;
            if suffix.len() != 40 || !suffix.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            let mut candidates = roots.iter().map(|r| r.join(id)).filter(|p| p.exists());
            let dir = candidates.next()?;
            if candidates.next().is_some()
                || !inspect::plain(&dir).ok()?.is_dir()
                || !inspect::plain(&dir.join("game")).ok()?.is_dir()
            {
                return None;
            }
            Some(dir)
        })
        .collect()
}

async fn client_materials(
    roots: Vec<PathBuf>,
    files: &[(String, DownloadSpec, u64)],
    cache: Option<PathBuf>,
) -> ylmcl_download::materials::InstalledArtifacts {
    use ylmcl_download::materials::InstalledArtifacts;
    if roots.is_empty() {
        return Default::default();
    }
    let wanted: std::collections::BTreeSet<_> = files
        .iter()
        .filter(|(name, _, _)| name.starts_with("mods/") && ylmcl_core::pack_repair::eligible(name))
        .filter_map(|(_, spec, _)| spec.checksum.normalized().ok())
        .collect();
    // The cache reader decides whether a blob is usable. An existing
    // filename alone must not suppress a verified client fallback.
    let lookup = move || {
        if wanted.is_empty() {
            return InstalledArtifacts::default();
        }
        InstalledArtifacts::from_receipts(roots.into_iter().filter_map(|dir| {
            let index = dir.join("pack-materials");
            if !inspect::plain(&index).ok()?.is_dir() {
                return None;
            }
            let file = index.join("index.json");
            if !inspect::plain(&file).ok()?.is_file() {
                return None;
            }
            let mut hints = ylmcl_orchestrator::pack_materials::donor_hints(
                &file,
                dir.file_name()?.to_str()?,
                &wanted,
            );
            hints.retain(|(_, path)| {
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            });
            (!hints.is_empty()).then(|| (dir.join("game"), hints))
        }))
    };
    if cache.is_some() {
        return InstalledArtifacts::deferred(lookup);
    }
    tokio::task::spawn_blocking(lookup)
        .await
        .unwrap_or_else(|e| {
            ylmcl_storage::diagnostic!("client receipts unavailable: {e}");
            Default::default()
        })
}

pub async fn install(
    build: &Build,
    destination: &Path,
    pack: ServerPackDownload,
    java: PathBuf,
    eula: bool,
    clients: Vec<PathBuf>,
) -> Result<(), String> {
    creation::segment(&pack.version)?;
    // A companion's release identity is a suggestion only, never a client association.
    let client_source = match pack.source {
        ResourceSource::Modrinth => Some(format!("mrpack-{}", pack.sha1.to_ascii_lowercase())),
        ResourceSource::CurseForge => pack
            .companion
            .as_ref()
            .map(|c| format!("curseforge-{}", c.sha1.to_ascii_lowercase())),
    };
    let Some(parent) = destination.parent() else {
        return Err("缺少安装位置".into());
    };
    let work = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    let staging = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
    build.phase(Phase::Archive).await?;
    let archive = work.path().join("pack.zip");
    let hosts: &[&str] = match pack.source {
        ResourceSource::Modrinth => &["cdn.modrinth.com"],
        ResourceSource::CurseForge => CURSEFORGE_HOSTS,
    };
    if !upstream(&pack.url, hosts) {
        return Err("服务端包下载地址不属于所选来源".into());
    }
    download(
        build,
        &archive,
        vec![pack.url],
        &pack.sha1,
        Some(pack.size),
        true,
    )
    .await?;
    build.phase(Phase::Extract).await?;
    let mut bundled = None;
    let loader = match pack.source {
        ResourceSource::Modrinth => {
            modrinth(build, &archive, staging.path(), &pack.version, clients).await?
        }
        ResourceSource::CurseForge => {
            let mut zip = PackArchive::open(&archive)?;
            validate_names(zip.names())?;
            let recipe = curseforge_recipe(&mut zip, &pack.version)?;
            let base = match &recipe {
                Some((base, _)) => base.clone(),
                None => server_pack_root(zip.names())?,
            };
            bundled = prebuilt(&mut zip, &base);
            extract_curseforge(
                &mut zip,
                staging.path(),
                &base,
                &pack.version,
                bundled.is_some(),
            )?;
            if bundled.is_some() {
                None
            } else if let Some((_, loader)) = recipe {
                Some(loader)
            } else {
                Some(
                    companion_loader(
                        build,
                        work.path(),
                        pack.companion
                            .ok_or("作者未提供可读取的配套发行版清单，无法自动识别加载器")?,
                        &pack.version,
                    )
                    .await?,
                )
            }
        }
    };
    let (kind, target) = match (bundled, loader) {
        (Some(kind), _) => (kind, Target::Jar("server.jar".into())),
        (_, Some(PackLoader { id, version })) => {
            let kind = match id.as_str() {
                "fabric" => "Fabric",
                "forge" => "Forge",
                "neoforge" => "NeoForge",
                _ => return Err(format!("暂不支持 {id} 服务端加载器")),
            };
            let target = install_loader(
                build,
                work.path(),
                staging.path(),
                &java,
                &pack.version,
                &id,
                &version,
            )
            .await?;
            (kind, target)
        }
        (_, None) => (
            "Vanilla",
            Target::Jar(
                creation::core(build, staging.path(), "Vanilla", &pack.version)
                    .await?
                    .into(),
            ),
        ),
    };
    build.phase(Phase::Publish).await?;
    finish(
        staging.path(),
        destination,
        Launch {
            creation_job: build.id().map(str::to_owned),
            client_source,
            name: pack.name,
            version: pack.version,
            kind: kind.into(),
            java,
            target,
        },
        eula,
    )
}

pub fn finish(root: &Path, destination: &Path, launch: Launch, eula: bool) -> Result<(), String> {
    let eula = if eula { "eula=true\n" } else { "eula=false\n" };
    fs::write(root.join("eula.txt"), eula).map_err(|e| e.to_string())?;
    crate::service::store(
        &root.join(RECEIPT),
        &serde_json::to_value(launch).map_err(|e| e.to_string())?,
    )?;
    fs::rename(root, destination).map_err(|e| e.to_string())
}

pub fn plain_launch(
    name: String,
    version: String,
    kind: String,
    java: PathBuf,
    jar: String,
) -> Launch {
    Launch {
        name,
        version,
        kind,
        java,
        creation_job: None,
        client_source: None,
        target: Target::Jar(jar),
    }
}

async fn modrinth(
    build: &Build,
    archive: &Path,
    root: &Path,
    game: &str,
    clients: Vec<PathBuf>,
) -> Result<Option<PackLoader>, String> {
    let mut pack = PackArchive::open(archive)?;
    let bytes = pack.read(modrinth::MODRINTH_INDEX_ENTRY, 8 * 1024 * 1024)?;
    let index = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if pack.has_duplicate_names() {
        return Err("Modrinth 整合包包含重复的 ZIP 项目。".into());
    }
    let mut plan = modrinth::parse_server_index(&index).map_err(|e| e.to_string())?;
    if plan.minecraft != game {
        return Err("整合包的 Minecraft 版本与所选版本不一致".into());
    }
    let overlays = modrinth::select_overrides(
        &mut plan,
        &modrinth::overrides_prefix(&index),
        modrinth::PackSide::Server,
        pack.names(),
    )
    .map_err(|e| e.to_string())?;
    let files = plan
        .files
        .into_iter()
        .map(|file| {
            let urls: Vec<_> = file
                .downloads
                .into_iter()
                .filter(|url| {
                    upstream(
                        url,
                        &[
                            "cdn.modrinth.com",
                            "github.com",
                            "raw.githubusercontent.com",
                            "gitlab.com",
                        ],
                    )
                })
                .collect();
            if urls.is_empty() {
                return Err(format!("模组缺少可用的下载来源：{}", file.path));
            }
            if file.size.is_some_and(|n| n == 0 || n > MAX_ARTIFACT) {
                return Err(format!("下载文件大小超出限制：{}", file.path));
            }
            let hash = FileHash::new("sha1", &file.hash).map_err(|e| e.to_string())?;
            Ok((
                file.path,
                DownloadSpec::with_checksum(urls, hash, file.size),
                file.size.unwrap_or(MAX_ARTIFACT),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    build.phase(Phase::Mods).await?;
    let donors = client_materials(clients, &files, build.cache()).await;
    use ylmcl_download::file_batch::{self, Attempt, BatchError};
    file_batch::run(
        files.len(),
        6,
        build.control(),
        |index, budget, token| {
            let (name, spec, limit) = files[index].clone();
            let target = root.join(&name);
            let build = build.clone();
            let donors = donors.clone();
            async move {
                let options = ylmcl_download::DownloadOptions {
                    installed_artifacts: donors,
                    cancel: Some(token),
                    defer_initial_cooldown: true,
                    cooldown_wait_limit: budget,
                    ..Default::default()
                };
                Attempt::from_download(build.fetch(&spec, &target, limit, options).await)
                    .map_err(|error| format!("{name}：{error}"))
            }
        },
        |()| {},
    )
    .await
    .map_err(|error| match error {
        BatchError::File(message) => message,
        BatchError::Cancelled => "已取消整合包下载".to_string(),
        BatchError::Worker(error) => error.to_string(),
    })?;
    build.phase(Phase::Extract).await?;
    let mut remaining = ylmcl_orchestrator::zip::MAX_UNPACKED_BYTES;
    pack.extract_selected(
        &overlays,
        root,
        &mut remaining,
        &Default::default(),
        &|| Ok(()),
    )?;
    Ok(plan.loader)
}

fn curseforge_recipe(
    pack: &mut PackArchive,
    game: &str,
) -> Result<Option<(String, PackLoader)>, String> {
    let markers: Vec<_> = pack
        .names()
        .filter(|n| n.rsplit('/').next() == Some("variables.txt"))
        .map(str::to_owned)
        .collect();
    if let [marker] = markers.as_slice() {
        let contents = pack.read(marker, 128 * 1024)?;
        let contents = std::str::from_utf8(&contents)
            .map_err(|_| "加载器配置不是 UTF-8")?
            .trim_start_matches('\u{feff}');
        let base = marker.strip_suffix("variables.txt").unwrap().to_owned();
        return Ok(Some((base, curseforge_loader(contents, game)?)));
    }
    let mut names = pack.names().filter_map(|name| {
        let pos = name.rfind('/').map_or(0, |index| index + 1);
        let (base, file) = name.split_at(pos);
        if base
            .split('/')
            .any(|part| matches!(part, "libraries" | "mods"))
        {
            return None;
        }
        let (id, version) = bundled_loader(file, game)?;
        Some((
            base.to_owned(),
            PackLoader {
                id: id.into(),
                version: version.into(),
            },
        ))
    });
    let first = names.next();
    Ok(first.filter(|_| names.next().is_none()))
}

fn prebuilt(pack: &mut PackArchive, base: &str) -> Option<&'static str> {
    if !pack.names().any(|name| {
        name.strip_prefix(base)
            .is_some_and(|tail| tail.starts_with("libraries/") && tail.ends_with(".jar"))
    }) {
        return None;
    }
    let data = pack
        .read(&format!("{base}server.jar"), 16 * 1024 * 1024)
        .ok()?;
    let mut jar = zip::ZipArchive::new(std::io::Cursor::new(data)).ok()?;
    let mut manifest = String::new();
    jar.by_name("META-INF/MANIFEST.MF")
        .ok()?
        .take(16384)
        .read_to_string(&mut manifest)
        .ok()?;
    match manifest
        .lines()
        .find_map(|line| line.strip_prefix("Main-Class: "))?
        .trim()
    {
        "net.minecraftforge.server.ServerMain"
        | "net.minecraftforge.fml.relauncher.ServerLaunchWrapper" => Some("Forge"),
        "net.fabricmc.loader.impl.launch.server.FabricServerLauncher"
        | "net.fabricmc.loader.launch.server.FabricServerLauncher" => Some("Fabric"),
        _ => None,
    }
}

fn extract_curseforge(
    pack: &mut PackArchive,
    root: &Path,
    base: &str,
    game: &str,
    prebuilt: bool,
) -> Result<(), String> {
    let vanilla = format!("minecraft_server.{game}.jar");
    let mapped: Vec<_> = pack
        .names()
        .filter_map(|name| {
            let tail = name.strip_prefix(base)?;
            let top = tail.split('/').next()?.to_ascii_lowercase();
            if tail.ends_with('/') || top == RECEIPT {
                return None;
            }
            if !prebuilt && matches!(top.as_str(), "libraries" | "versions" | ".fabric") {
                return None;
            }
            if !tail.contains('/')
                && !prebuilt
                && (top.ends_with("-installer.jar")
                    || bundled_loader(&top, game).is_some()
                    || top == vanilla
                    || matches!(top.as_str(), "server.jar" | "fabric-server-launch.jar"))
            {
                return None;
            }
            Some((name.to_owned(), tail.to_owned()))
        })
        .collect();
    pack.extract(Path::new("."), root, &[], &mapped)
}

fn bundled_loader<'a>(file: &'a str, game: &str) -> Option<(&'static str, &'a str)> {
    let name = file.strip_suffix(".jar")?;
    let name = name.strip_suffix("-installer").unwrap_or(name);
    let (id, version) = if let Some(forge) = name.strip_prefix("forge-") {
        ("forge", forge.strip_prefix(game)?.strip_prefix('-')?)
    } else {
        ("neoforge", name.strip_prefix("neoforge-")?)
    };
    (creation::segment(version).is_ok() && version.as_bytes()[0].is_ascii_digit())
        .then_some((id, version))
}

fn server_pack_root<'a>(names: impl Iterator<Item = &'a str>) -> Result<String, String> {
    let mut candidates: Vec<_> = names
        .filter(|name| name.ends_with(".jar"))
        .filter_map(|name| {
            if name.starts_with("mods/") {
                Some("")
            } else {
                name.split_once("/mods/").map(|(parent, _)| parent)
            }
        })
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let depth = |root: &str| {
        if root.is_empty() {
            0
        } else {
            root.split('/').count()
        }
    };
    candidates.sort_unstable_by_key(|root| depth(root));
    let Some(first) = candidates.first() else {
        return Err("归档中没有发现服务端模组目录".into());
    };
    if candidates
        .get(1)
        .is_some_and(|second| depth(first) == depth(second))
    {
        return Err("归档中存在多个候选服务端目录".into());
    }
    Ok(if first.is_empty() {
        String::new()
    } else {
        format!("{first}/")
    })
}

async fn companion_loader(
    build: &Build,
    work: &Path,
    artifact: ServerPackCompanion,
    game: &str,
) -> Result<PackLoader, String> {
    if !upstream(&artifact.url, CURSEFORGE_HOSTS) {
        return Err("CurseForge 配套清单来源不受支持".into());
    }
    build.phase(Phase::Archive).await?;
    let manifest_archive = work.join("companion.zip");
    download(
        build,
        &manifest_archive,
        vec![artifact.url],
        &artifact.sha1,
        Some(artifact.size),
        true,
    )
    .await?;
    let mut archive = PackArchive::open(&manifest_archive)?;
    let raw = archive.read("manifest.json", 2 * 1024 * 1024)?;
    let manifest: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|error| error.to_string())?;
    if manifest["manifestType"] != "minecraftModpack"
        || manifest["manifestVersion"] != 1
        || manifest["minecraft"]["version"] != game
    {
        return Err("配套整合包清单或 Minecraft 版本与服务端发行版不匹配".into());
    }
    let loaders = manifest["minecraft"]["modLoaders"]
        .as_array()
        .ok_or("配套清单没有加载器")?;
    let loader = loaders
        .iter()
        .find(|v| v["primary"] == true)
        .or_else(|| loaders.first())
        .and_then(|v| v["id"].as_str())
        .ok_or("配套清单没有具体加载器")?;
    let (id, version) = loader.split_once('-').ok_or("配套清单的加载器版本无效")?;
    creation::segment(version)?;
    Ok(PackLoader {
        id: id.into(),
        version: version.into(),
    })
}

fn curseforge_loader(contents: &str, game: &str) -> Result<PackLoader, String> {
    let values: BTreeMap<_, _> = contents
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            Some((key.trim(), value.trim().trim_matches(['"', '\''])))
        })
        .collect();
    if values.get("MINECRAFT_VERSION") != Some(&game) {
        return Err("服务端包所声明的 Minecraft 版本与所选版本不一致".into());
    }
    let id = values
        .get("MODLOADER")
        .ok_or("服务端包缺少 MODLOADER")?
        .to_ascii_lowercase();
    let version = values
        .get("MODLOADER_VERSION")
        .ok_or("服务端包缺少具体加载器版本")?;
    creation::segment(version)?;
    Ok(PackLoader {
        id,
        version: (*version).into(),
    })
}

async fn install_loader(
    build: &Build,
    work: &Path,
    root: &Path,
    java: &Path,
    game: &str,
    loader: &str,
    version: &str,
) -> Result<Target, String> {
    creation::segment(version)?;
    let client = creation::client()?;
    build.phase(Phase::LoaderDownload).await?;
    let coordinate = version.strip_prefix(&format!("{game}-")).unwrap_or(version);
    let (url, coordinate) = match loader {
        "fabric" => {
            let list = build.reading(creation::metadata(&client, "https://meta.fabricmc.net/v2/versions/installer")).await?;
            let row = list.as_array().into_iter().flatten().find(|row| row["stable"] == true)
                .ok_or("Fabric 没有发布稳定安装器")?;
            let url = creation::str_at(row, "url")?;
            if !upstream(url, &["maven.fabricmc.net"]) { return Err("Fabric 安装器地址无效".into()); }
            (url.into(), coordinate.to_owned())
        }
        "forge" => {
            let coordinate = format!("{game}-{coordinate}");
            (format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{coordinate}/forge-{coordinate}-installer.jar"), coordinate)
        }
        "neoforge" => (format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{coordinate}/neoforge-{coordinate}-installer.jar"), coordinate.into()),
        _ => return Err("未知服务端加载器".into()),
    };
    let hash = build
        .reading(async {
            client
                .get(format!("{url}.sha1"))
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|e| e.to_string())?
                .text()
                .await
                .map_err(|e| e.to_string())
        })
        .await?;
    let stage = tempfile::tempdir_in(work).map_err(|e| e.to_string())?;
    let installer = stage.path().join("loader-installer.jar");
    download(build, &installer, vec![url], hash.trim(), None, true).await?;
    let logfile = work.join("installer.log");
    let output = fs::File::create(&logfile).map_err(|e| e.to_string())?;
    let stderr = output.try_clone().map_err(|e| e.to_string())?;
    let mut command = tokio::process::Command::new(java);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    command
        .current_dir(stage.path())
        .kill_on_drop(true)
        // Java's jar class loader rejects verbatim Windows paths (\\?\).
        .args(["-Dfile.encoding=UTF-8", "-jar", "loader-installer.jar"])
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(stderr);
    if loader == "fabric" {
        command.args([
            "server",
            "-mcversion",
            game,
            "-loader",
            version,
            "-noprofile",
        ]);
    } else {
        command.arg("--installServer");
    }
    let result = build.installer(&mut command).await?;
    if !result.success() {
        let tail = installer_tail(&logfile).unwrap_or_default();
        return Err(format!("{loader} 安装器退出，状态 {result}。\n{tail}"));
    }
    fs::remove_file(installer).map_err(|e| e.to_string())?;
    let target = if loader == "fabric" {
        creation::core(build, stage.path(), "Vanilla", game).await?;
        Target::Jar("fabric-server-launch.jar".into())
    } else if stage.path().join(args_path(loader, &coordinate)?).is_file() {
        Target::Arguments {
            loader: loader.into(),
            coordinate: coordinate.clone(),
        }
    } else {
        Target::Jar(format!("forge-{coordinate}.jar"))
    };
    match &target {
        Target::Jar(jar) => {
            jar_arguments(stage.path(), jar)?;
        }
        Target::Arguments { .. } => {}
    }
    build.phase(Phase::Extract).await?;
    for entry in fs::read_dir(stage.path()).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.ends_with(".jar")
            || matches!(
                name.as_ref(),
                "libraries" | "versions" | "fabric-server-launcher.properties"
            ))
        {
            continue;
        }
        let destination = root.join(name.as_ref());
        if fs::symlink_metadata(&destination).is_ok() {
            return Err(format!("加载器与整合包文件冲突：{name}"));
        }
        fs::rename(entry.path(), &destination)
            .map_err(|e| format!("无法放置加载器文件 {name}：{e}"))?;
    }
    Ok(target)
}

fn installer_tail(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let start = file.metadata()?.len().saturating_sub(4096);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(4096).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn curseforge_zip_unwraps_serverpackcreator_and_preserves_server_files() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("pack.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        for (path, contents) in [
            ("Server/variables.txt", "MINECRAFT_VERSION=1.21.1\r\nMODLOADER=NeoForge\r\nMODLOADER_VERSION=\"21.1.220\"\r\n"),
            ("Server/mods/hello.jar", "server mod"),
            ("Server/libraries/generated.txt", "replaced by official installer"),
        ] {
            zip.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(contents.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let result = work.path().join("server");
        let mut archive = PackArchive::open(&archive).unwrap();
        let (base, loader) = curseforge_recipe(&mut archive, "1.21.1").unwrap().unwrap();
        extract_curseforge(&mut archive, &result, &base, "1.21.1", false).unwrap();
        assert_eq!(
            (loader.id.as_str(), loader.version.as_str()),
            ("neoforge", "21.1.220")
        );
        assert_eq!(
            fs::read_to_string(result.join("mods/hello.jar")).unwrap(),
            "server mod"
        );
        assert!(!result.join("libraries").exists());
        assert!(curseforge_recipe(&mut archive, "1.20.1").is_err());
    }

    #[test]
    fn only_exact_loader_installer_names_supply_fallback_metadata() {
        assert_eq!(
            bundled_loader("forge-1.20.1-47.4.10-installer.jar", "1.20.1"),
            Some(("forge", "47.4.10"))
        );
        assert_eq!(
            bundled_loader("forge-1.20.1-47.4.10-installer.jar", "1.20.4"),
            None
        );
        assert_eq!(
            bundled_loader("neoforge-21.1.220-installer.jar", "1.21.1"),
            Some(("neoforge", "21.1.220"))
        );
        assert_eq!(bundled_loader("neoforge---installer.jar", "1.21.1"), None);
    }

    async fn donor_case(payload: &[u8], actual_pack: bool) {
        use serde_json::json;
        use ylmcl_suite_ipc::creation::Journal;
        let t = tempfile::tempdir().unwrap();
        let suite = t.path().join("server-suite");
        let data = suite.join("data");
        fs::create_dir_all(&data).unwrap();
        let owner = format!("pack-{}", "c".repeat(40));
        let area = t.path().join(if actual_pack {
            "YLMCL-Instances-previous"
        } else {
            "instances"
        });
        fs::create_dir(&area).unwrap();
        let area = area.canonicalize().unwrap();
        let identity = ylmcl_storage::directory_identity(&area).unwrap().unwrap();
        if actual_pack {
            fs::write(
                t.path().join("storage-locations.json"),
                json!({"prior":{"Instances":[{"path":area,"id":identity}]}}).to_string(),
            )
            .unwrap();
        }
        let instance = area.join(&owner);
        let client = instance.join("game/mods/client-name.jar");
        fs::create_dir_all(client.parent().unwrap()).unwrap();
        fs::write(&client, payload).unwrap();
        let index = instance.join("pack-materials/index.json");
        fs::create_dir_all(index.parent().unwrap()).unwrap();
        let sha = ylmcl_storage::sha1_hex(payload);
        fs::write(&index,json!({"owner":owner,"members":{"mods/client-name.jar":{"sha1":sha,"size":payload.len()}}}).to_string()).unwrap();
        let ids = json!(["../escape", owner]);
        let roots = client_roots(&data, &ids);
        assert_eq!(roots.len(), 1);
        let j = Journal::new(&suite);
        let (run, _lease, _) = j
            .start(&"1".repeat(32), Some(json!({"version":"1.21.1"})), None)
            .unwrap();
        let build = Build::new(Some(run), Default::default()).unwrap();
        let dir = t.path().join("server");
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("mods/server-name.jar");
        let spec = DownloadSpec::new(
            ["http://127.0.0.1:1/unreachable"],
            &sha,
            Some(payload.len() as u64),
        );
        let files = vec![(
            "mods/server-name.jar".into(),
            spec.clone(),
            payload.len() as u64,
        )];
        if !actual_pack {
            fs::create_dir_all(j.cache()).unwrap();
            fs::write(
                j.cache().join(format!("{sha}.blob")),
                vec![0u8; payload.len()],
            )
            .unwrap();
        }
        let donors = client_materials(roots.clone(), &files, build.cache()).await;
        assert!(donors.has_candidate(&spec.checksum));
        let at = std::time::Instant::now();
        if actual_pack {
            let index = json!({"game":"minecraft","formatVersion":1,"versionId":"1","name":"QA","dependencies":{"minecraft":"1.21.1"},
                "files":[{"path":"mods/server-name.jar","fileSize":payload.len(),"env":{"server":"required"},"hashes":{"sha1":sha},"downloads":["https://cdn.modrinth.com/data/fixture/no-source.jar"]}]});
            let archive = t.path().join("fixture.mrpack");
            let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
            zip.start_file(
                "modrinth.index.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(index.to_string().as_bytes()).unwrap();
            zip.finish().unwrap();
            modrinth(&build, &archive, &dir, "1.21.1", roots)
                .await
                .unwrap();
        } else {
            build
                .fetch(
                    &spec,
                    &target,
                    payload.len() as u64,
                    ylmcl_download::DownloadOptions {
                        installed_artifacts: donors.clone(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
        }
        println!("verified {} bytes in {:?}", payload.len(), at.elapsed());
        assert_eq!(ylmcl_storage::sha1_file_blocking(&target).unwrap(), sha);
        let blob = j.cache().join(format!("{sha}.blob"));
        if actual_pack {
            assert!(!blob.exists());
        } else if blob.exists() {
            assert_eq!(
                fs::read(blob).unwrap(),
                vec![0u8; payload.len()],
                "the donor must not publish a second cache copy"
            );
        }
        fs::write(&target, "edited on server").unwrap();
        assert_eq!(ylmcl_storage::sha1_file_blocking(&client).unwrap(), sha);
        // A stale index or an external change is not an authorization to publish.
        fs::write(&client, vec![0u8; payload.len()]).unwrap();
        let next = dir.join("second.jar");
        assert!(!ylmcl_download::DownloadManager::new(Default::default())
            .unwrap()
            .copy_installed_material(&donors, &spec.checksum, payload.len() as u64, &next)
            .await
            .unwrap());
        assert!(!next.exists());
        if actual_pack {
            fs::rename(&area, t.path().join("offline")).unwrap();
            fs::create_dir_all(area.join(&owner).join("game")).unwrap();
            assert!(client_roots(&data, &ids).is_empty());
        }
    }
    #[tokio::test]
    async fn installed_client_jar_is_only_a_verified_independent_hint() {
        donor_case(b"an installed release", false).await
    }
    #[tokio::test]
    #[ignore = "YLMCL_QA_PAYLOAD points to an isolated release jar"]
    async fn local_release_jar_enters_modrinth_server_install() {
        let bytes = fs::read(std::env::var_os("YLMCL_QA_PAYLOAD").unwrap()).unwrap();
        donor_case(&bytes, true).await
    }

    fn write_prebuilt(archive: &Path) -> Vec<u8> {
        let options = zip::write::SimpleFileOptions::default();
        let mut nested = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        nested.start_file("META-INF/MANIFEST.MF", options).unwrap();
        nested
            .write_all(b"Manifest-Version: 1.0\nMain-Class: net.minecraftforge.server.ServerMain\n")
            .unwrap();
        let jar = nested.finish().unwrap().into_inner();
        let mut pack = zip::ZipWriter::new(fs::File::create(archive).unwrap());
        for (name, bytes) in [
            ("server.jar", jar.as_slice()),
            ("libraries/example.jar", b"library".as_slice()),
            ("mods/example.jar", b"mod".as_slice()),
        ] {
            pack.start_file(name, options).unwrap();
            pack.write_all(bytes).unwrap();
        }
        pack.finish().unwrap();
        jar
    }

    #[test]
    fn prebuilt_legacy_forge_keeps_the_author_supplied_launcher_and_libraries() {
        let work = tempfile::tempdir().unwrap();
        let archive = work.path().join("prepared.zip");
        let jar = write_prebuilt(&archive);
        let mut archive = PackArchive::open(&archive).unwrap();
        let base = server_pack_root(archive.names()).unwrap();
        assert_eq!(prebuilt(&mut archive, &base), Some("Forge"));
        let root = work.path().join("result");
        extract_curseforge(&mut archive, &root, &base, "1.16.5", true).unwrap();
        assert_eq!(fs::read(root.join("server.jar")).unwrap(), jar);
        assert_eq!(
            fs::read(root.join("libraries/example.jar")).unwrap(),
            b"library"
        );
    }
    #[tokio::test]
    async fn managed_pack_reuses_verified_cache_and_recovers_published_directory() {
        use serde_json::json;
        use ylmcl_suite_ipc::creation::{Journal, Status};
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        fs::create_dir(&data).unwrap();
        let j = Journal::new(tmp.path());
        let id = "cafecafecafecafecafecafecafecafe";
        let (host, lease, _) = j
            .start(id, Some(json!({"version":"1.16.5"})), None)
            .unwrap();
        let archive = tmp.path().join("source.zip");
        let jar = write_prebuilt(&archive);
        let bytes = fs::read(archive).unwrap();
        let sha = ylmcl_storage::sha1_hex(&bytes);
        fs::create_dir_all(j.cache()).unwrap();
        fs::write(j.cache().join(format!("{sha}.blob")), &bytes).unwrap();
        host.enter(Phase::Handoff).await.unwrap();
        let service = std::sync::Arc::new(crate::service::Service::new(data.clone()));
        let pack = json!({"source":"curseforge-v1","companion":{"url":"https://mediafilez.forgecdn.net/files/0/client.zip","sha1":"a".repeat(40),"size":4},"name":"Prepared pack","version":"1.16.5","url":"https://mediafilez.forgecdn.net/files/0/offline-fixture.zip","sha1":sha,"size":bytes.len()});
        let row=service.call(json!({"protocol":1,"op":"createPack","pack":pack,"requestId":id,"creationAttempt":1,"acceptEula":true,"java":tmp.path().join("java.exe")})).await.unwrap();
        assert_eq!(j.list().unwrap()[0].status, Status::Done);
        let installed = Path::new(row["root"].as_str().unwrap());
        let expected = format!("curseforge-{}", "a".repeat(40));
        assert_eq!(
            inspect::inspect(installed).unwrap()["clientSource"],
            expected
        );
        assert_eq!(
            arguments(installed, MANAGED_TARGET).unwrap().identity["clientSource"],
            expected
        );
        assert_eq!(
            fs::read(Path::new(row["root"].as_str().unwrap()).join("server.jar")).unwrap(),
            jar
        );
        drop(lease);
        // Model an exit between the final rename and registry/receipt publication.
        let id2 = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        let (owner, guard, _) = j
            .start(id2, Some(json!({"version":"1.16.5"})), None)
            .unwrap();
        owner.enter(Phase::Publish).await.unwrap();
        let stage = tempfile::tempdir_in(tmp.path()).unwrap();
        let mut launch = plain_launch(
            "Recovered".into(),
            "1.16.5".into(),
            "Vanilla".into(),
            tmp.path().join("java.exe"),
            "server.jar".into(),
        );
        launch.creation_job = Some(id2.into());
        fs::write(stage.path().join("server.jar"), &jar).unwrap();
        let dst = tmp.path().join("instances").join(format!("server-{id2}"));
        finish(stage.path(), &dst, launch, true).unwrap();
        drop(guard);
        assert_eq!(j.list().unwrap()[0].status, Status::Interrupted);
        assert_eq!(
            service
                .call(json!({"protocol":1,"op":"publishedCreation","requestId":id2}))
                .await
                .unwrap(),
            true
        );
        let (owner, _guard, _) = j.start(id2, None, Some(1)).unwrap();
        owner.enter(Phase::Handoff).await.unwrap();
        service.call(json!({"protocol":1,"op":"createManaged","recoverOnly":true,"requestId":id2,"creationAttempt":2})).await.unwrap();
        assert_eq!(j.list().unwrap()[0].status, Status::Done);
        assert_eq!(
            crate::registry::instances(&data)
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
}

#[cfg(test)]
#[path = "modpacks_wait_tests.rs"]
mod wait_tests;
