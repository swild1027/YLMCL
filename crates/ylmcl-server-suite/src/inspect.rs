use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Component, Path},
};

pub fn plain(p: &Path) -> Result<fs::Metadata, String> {
    let m = fs::symlink_metadata(p).map_err(|e| format!("{}：{e}", p.display()))?;
    ordinary(p, m)
}
pub(crate) fn ordinary(p: &Path, m: fs::Metadata) -> Result<fs::Metadata, String> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(format!("需要独立处理链接目录或文件：{}", p.display()));
        }
    }
    if m.file_type().is_symlink() {
        return Err(format!("路径为链接：{}", p.display()));
    }
    Ok(m)
}
pub fn filename(s: &str) -> bool {
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    !reserved
        && !s.is_empty()
        && s.len() < 256
        && !s.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !s.ends_with([' ', '.'])
        && !s.chars().any(char::is_control)
        && matches!(
            Path::new(s).components().collect::<Vec<_>>().as_slice(),
            [Component::Normal(_)]
        )
}
pub fn properties(root: &Path) -> Result<String, String> {
    let p = root.join("server.properties");
    match fs::symlink_metadata(&p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        _ => {
            if plain(&p)?.len() > 1024 * 1024 {
                return Err("server.properties 文件过大".into());
            }
            Ok(String::from_utf8_lossy(&fs::read(p).map_err(|e| e.to_string())?).into_owned())
        }
    }
}
fn port_value(value: Option<&str>) -> u16 {
    value.and_then(|p| p.parse().ok()).unwrap_or(25565)
}

pub(crate) fn configured_port(root: &Path) -> Result<u16, String> {
    let settings = crate::properties::select(&properties(root)?, &["server-port"])?;
    match settings.get("server-port") {
        None => Ok(25565),
        Some(v) => v
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .ok_or_else(|| "无法确认连接端口".into()),
    }
}

pub fn inspect(root: &Path) -> Result<Value, String> {
    inspect_with_launch(root).map(|(details, _)| details)
}

pub(crate) fn inspect_with_launch(
    root: &Path,
) -> Result<(Value, Option<crate::modpacks::Launch>), String> {
    if !plain(root)?.is_dir() {
        return Err("请选择服务端目录".into());
    }
    let props = properties(root)?;
    let settings = crate::properties::select(&props, &["level-name", "server-port"])?;
    let prop = |k: &str| settings.get(k).map(String::as_str);
    let level = prop("level-name").unwrap_or("world");
    if !filename(level) {
        return Err("世界路径需要人工确认".into());
    }
    let (mut jars, mut scripts, mut worlds) = (Vec::new(), Vec::new(), Vec::new());
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let e = entry.map_err(|e| e.to_string())?;
        let path = e.path();
        let n = e.file_name().to_string_lossy().into_owned();
        let ty = e.file_type().map_err(|e| e.to_string())?;
        if ty.is_dir()
            && (n == level || path.join("level.dat").exists() || path.join("session.lock").exists())
        {
            worlds.push(n)
        } else if ty.is_file() {
            match path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str()
            {
                "jar" => jars.push(n),
                "bat" | "cmd" | "sh" | "ps1" => scripts.push(n),
                _ => (),
            }
        }
    }
    jars.sort();
    scripts.sort();
    worlds.sort();
    let mut identified: Vec<_> = jars
        .iter()
        .filter_map(|j| identify_jar(&root.join(j)).map(|role| (j, role)))
        .collect();
    // The vanilla bundler referenced by a Fabric bootstrap is a dependency, not
    // a second launch choice. Never suppress other cores or guess between loaders.
    let backing = identified
        .iter()
        .filter_map(|(_, p)| p.backing.as_ref())
        .collect::<Vec<_>>();
    if let [name] = backing.as_slice() {
        let name = (*name).clone();
        identified.retain(|(file, p)| !(p.kind == "Vanilla" && file.eq_ignore_ascii_case(&name)));
    }
    let (kind, version) = if identified.len() == 1 {
        (identified[0].1.kind, identified[0].1.version.clone())
    } else if root.join("config/paper-global.yml").is_file() {
        ("Paper", None)
    } else {
        ("Unknown", None)
    };
    let launch_jar = match identified.as_slice() {
        [(file, p)] if p.kind != "Fabric" || p.loader.is_some() => Some(*file),
        _ => None,
    };
    let mut facts = json!({"name":root.file_name().unwrap_or_default().to_string_lossy(),"root":root,"kind":kind,"version":version,"jars":jars,"launchJar":launch_jar,"hasProperties":root.join("server.properties").is_file(),"scripts":scripts,"worlds":worlds,"levelName":level,"port":port_value(prop("server-port"))});
    if let [(_, core)] = identified.as_slice() {
        if let Some(loader) = &core.loader {
            facts["fabricLoader"] = json!(loader);
        }
    }
    let managed = crate::modpacks::launch(root)?;
    if let Some(launch) = &managed {
        facts["name"] = json!(launch.name);
        facts["kind"] = json!(launch.kind);
        facts["version"] = json!(launch.version);
        facts["managed"] = json!(true);
        facts["clientSource"] = json!(launch.client_source);
    } else if identified.is_empty() {
        if let Some(loader) = crate::modpacks::stock_loader(root) {
            facts["kind"] = json!(loader.family);
            facts["version"] = json!(loader.game);
            facts["launchJar"] = json!(loader.entry);
        }
    }
    Ok((facts, managed))
}

struct Core {
    kind: &'static str,
    version: Option<String>,
    loader: Option<String>,
    backing: Option<String>,
}

fn jar_text(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Option<String> {
    use std::io::Read;
    let f = archive.by_name(name).ok()?;
    if f.size() > 65536 {
        return None;
    }
    let mut out = String::new();
    f.take(65537).read_to_string(&mut out).ok()?;
    (out.len() <= 65536).then_some(out)
}

fn archive(path: &Path) -> Option<zip::ZipArchive<fs::File>> {
    if !plain(path).ok()?.is_file() {
        return None;
    }
    zip::ZipArchive::new(fs::File::open(path).ok()?).ok()
}

fn game_version(archive: &mut zip::ZipArchive<fs::File>) -> Option<String> {
    let v: Value = serde_json::from_str(&jar_text(archive, "version.json")?).ok()?;
    Some(v["id"].as_str()?.to_owned())
}

pub(crate) fn selected_core(path: &Path) -> Value {
    identify_jar(path).map_or_else(
        || json!({"version":null,"kind":"Unknown"}),
        |c| json!({"version":c.version,"kind":c.kind}),
    )
}

fn identify_jar(path: &Path) -> Option<Core> {
    let mut jar = archive(path)?;
    let root = path.parent()?;
    let manifest = jar_text(&mut jar, "META-INF/MANIFEST.MF")?
        .replace("\r\n", "\n")
        .replace("\n ", "");
    let main = manifest
        .lines()
        .find_map(|l| l.strip_prefix("Main-Class: "))?
        .trim();
    if main == "net.fabricmc.installer.ServerLauncher" {
        let props = crate::properties::select(
            &jar_text(&mut jar, "install.properties")?,
            &["game-version", "fabric-loader-version"],
        )
        .ok()?;
        return Some(Core {
            kind: "Fabric",
            version: props.get("game-version").cloned(),
            loader: props.get("fabric-loader-version").cloned(),
            backing: None,
        });
    }
    if matches!(
        main,
        "net.fabricmc.loader.impl.launch.server.FabricServerLauncher"
            | "net.fabricmc.loader.launch.server.FabricServerLauncher"
    ) {
        return Some(installed_fabric(root, &manifest, &mut jar).unwrap_or(Core {
            kind: "Fabric",
            version: None,
            loader: None,
            backing: None,
        }));
    }
    let kind = match main {
        "io.papermc.paperclip.Main"
        | "io.papermc.paperclip.Paperclip"
        | "com.destroystokyo.paperclip.Paperclip" => "Paper",
        "org.bukkit.craftbukkit.Main" => "Bukkit",
        "net.minecraftforge.server.ServerMain"
        | "net.minecraftforge.fml.relauncher.ServerLaunchWrapper" => "Forge",
        "net.minecraft.bundler.Main"
        | "net.minecraft.server.Main"
        | "net.minecraft.server.MinecraftServer" => "Vanilla",
        _ => return None,
    };
    Some(Core {
        kind,
        version: game_version(&mut jar),
        loader: None,
        backing: None,
    })
}

pub(crate) fn modded_jar_kind(root: &Path, jar: &str) -> Option<&'static str> {
    if !filename(jar) {
        return None;
    }
    identify_jar(&root.join(jar))
        .map(|c| c.kind)
        .filter(|k| *k != "Vanilla")
}

fn installed_fabric(
    root: &Path,
    manifest: &str,
    jar: &mut zip::ZipArchive<fs::File>,
) -> Option<Core> {
    let props = crate::properties::select(
        &jar_text(jar, "fabric-server-launch.properties")?,
        &["launch.mainClass"],
    )
    .ok()?;
    if props.get("launch.mainClass")?.as_str() != "net.fabricmc.loader.impl.launch.knot.KnotServer"
    {
        return None;
    }
    let mut entries = manifest
        .lines()
        .find_map(|s| s.strip_prefix("Class-Path: "))?
        .split_whitespace()
        .filter_map(|s| Some((s, s.strip_prefix("libraries/net/fabricmc/fabric-loader/")?)));
    let (relative, tail) = entries.next()?;
    let (loader, file) = tail.split_once('/')?;
    if entries.next().is_some()
        || !filename(loader)
        || file != format!("fabric-loader-{loader}.jar")
        || !plain(&root.join(relative)).ok()?.is_file()
    {
        return None;
    }
    let config = root.join("fabric-server-launcher.properties");
    let backing = match fs::symlink_metadata(&config) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => "server.jar".into(),
        Ok(_) if plain(&config).ok()?.len() <= 16384 => {
            crate::properties::select(&fs::read_to_string(config).ok()?, &["serverJar"])
                .ok()?
                .remove("serverJar")
                .unwrap_or_else(|| "server.jar".into())
        }
        _ => return None,
    };
    if !filename(&backing) {
        return None;
    }
    let mut game = archive(&root.join(&backing))?;
    let official = jar_text(&mut game, "META-INF/MANIFEST.MF")?
        .lines()
        .any(|s| {
            matches!(
                s.trim_end(),
                "Main-Class: net.minecraft.bundler.Main"
                    | "Main-Class: net.minecraft.server.Main"
                    | "Main-Class: net.minecraft.server.MinecraftServer"
            )
        });
    official.then(|| Core {
        kind: "Fabric",
        version: game_version(&mut game),
        loader: Some(loader.into()),
        backing: Some(backing),
    })
}
#[cfg(test)]
mod fabric_tests {
    use super::*;
    fn jar(path: &Path, main: &str, extra: &str, files: &[(&str, &str)]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("META-INF/MANIFEST.MF", opts).unwrap();
        write!(
            z,
            "Manifest-Version: 1.0\r\nMain-Class: {main}\r\n{extra}\r\n"
        )
        .unwrap();
        for (name, data) in files {
            z.start_file(*name, opts).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }
    #[test]
    fn fabric_bootstrap_selects_its_real_backing_game_and_loader() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let lib = "libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar";
        fs::create_dir_all(root.join(lib).parent().unwrap()).unwrap();
        fs::write(root.join(lib), b"fixture").unwrap();
        jar(
            &root.join("engine.jar"),
            "net.minecraft.bundler.Main",
            "",
            &[("version.json", r#"{"id":"26.3"}"#)],
        );
        jar(&root.join("auth-helper.jar"), "unrelated.Main", "", &[]);
        jar(
            &root.join("boot.jar"),
            "net.fabricmc.loader.impl.launch.server.FabricServerLauncher",
            &format!("Class-Path: {}", lib.replace("loader/0.", "loader/\r\n 0.")),
            &[(
                "fabric-server-launch.properties",
                "launch.mainClass=net.fabricmc.loader.impl.launch.knot.KnotServer",
            )],
        );
        fs::write(
            root.join("fabric-server-launcher.properties"),
            "serverJar=engine.jar",
        )
        .unwrap();
        let f = inspect(root).unwrap();
        assert_eq!(f["launchJar"], "boot.jar");
        assert_eq!(f["fabricLoader"], "0.20.1");
        assert!(crate::modpacks::capture_target(root, None)
            .unwrap()
            .is_some());
        jar(
            &root.join("engine.jar"),
            "net.minecraft.bundler.Main",
            "",
            &[("version.json", r#"{"id":"26.2"}"#)],
        );
        assert!(crate::modpacks::capture_target(root, None)
            .unwrap()
            .is_some());
        fs::write(
            root.join("fabric-server-launcher.properties"),
            "serverJar=../engine.jar",
        )
        .unwrap();
        assert!(inspect(root).unwrap()["launchJar"].is_null());
    }
    #[test]
    fn connection_identity_is_the_selected_entry_not_a_directory_guess() {
        let dir = tempfile::tempdir().unwrap();
        for (name, version) in [("a.jar", "1.20.1"), ("b.jar", "1.21.1")] {
            jar(
                &dir.path().join(name),
                "net.minecraft.server.Main",
                "",
                &[("version.json", &format!(r#"{{"id":"{version}"}}"#))],
            );
        }
        assert!(inspect(dir.path()).unwrap()["version"].is_null());
        let run = crate::modpacks::arguments(dir.path(), "b.jar").unwrap();
        assert_eq!(run.identity["version"], "1.21.1");
        fs::write(dir.path().join("server.properties"), "server-port=foo").unwrap();
        assert!(configured_port(dir.path()).is_err());
        fs::write(dir.path().join("server.properties"), "server-port=0").unwrap();
        assert!(configured_port(dir.path()).is_err());
    }
    #[test]
    fn embedded_version_properties_not_jar_filename_determine_capability() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let file = root.join("renamed.jar");
        for version in ["0.20.1", "0.19.0"] {
            jar(
                &file,
                "net.fabricmc.installer.ServerLauncher",
                "",
                &[(
                    "install.properties",
                    &format!("game-version=26.3\nfabric-loader-version={version}"),
                )],
            );
            assert!(crate::modpacks::capture_target(root, None)
                .unwrap()
                .is_some());
        }
        fs::copy(&file, root.join("second.jar")).unwrap();
        assert!(inspect(root).unwrap()["launchJar"].is_null());
    }
}
