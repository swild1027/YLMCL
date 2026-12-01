use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Component, Path},
};

pub fn plain(p: &Path) -> Result<fs::Metadata, String> {
    let m = fs::symlink_metadata(p).map_err(|e| format!("{}：{e}", p.display()))?;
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
pub fn inspect(root: &Path) -> Result<Value, String> {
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
    let identified: Vec<_> = jars
        .iter()
        .filter_map(|j| identify_jar(&root.join(j)).map(|role| (j, role)))
        .collect();
    let (kind, version) = if identified.len() == 1 {
        identified[0].1.clone()
    } else if root.join("config/paper-global.yml").is_file() {
        ("Paper", None)
    } else {
        ("Unknown", None)
    };
    let launch_jar = (identified.len() == 1).then(|| identified[0].0);
    let mut facts = json!({"name":root.file_name().unwrap_or_default().to_string_lossy(),"root":root,"kind":kind,"version":version,"jars":jars,"launchJar":launch_jar,"hasProperties":root.join("server.properties").is_file(),"scripts":scripts,"worlds":worlds,"levelName":level,"port":prop("server-port").and_then(|p|p.parse::<u16>().ok()).unwrap_or(25565)});
    if let Some(launch) = crate::modpacks::launch(root)? {
        facts["name"] = json!(launch.name);
        facts["kind"] = json!(launch.kind);
        facts["version"] = json!(launch.version);
        facts["managed"] = json!(true);
    } else if identified.is_empty() && crate::modpacks::stock_forge(root) {
        facts["kind"] = json!("Forge");
        facts["version"] = json!("1.20.1");
        facts["launchJar"] = json!(crate::modpacks::STOCK_FORGE);
    }
    Ok(facts)
}

fn identify_jar(path: &Path) -> Option<(&'static str, Option<String>)> {
    use std::io::Read;
    plain(path).ok()?;
    let mut archive = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let mut manifest = String::new();
    archive
        .by_name("META-INF/MANIFEST.MF")
        .ok()?
        .take(65536)
        .read_to_string(&mut manifest)
        .ok()?;
    let main = manifest
        .lines()
        .find_map(|l| l.strip_prefix("Main-Class: "))?
        .trim();
    let kind = match main {
        "io.papermc.paperclip.Main"
        | "io.papermc.paperclip.Paperclip"
        | "com.destroystokyo.paperclip.Paperclip" => "Paper",
        "net.minecraft.bundler.Main"
        | "net.minecraft.server.Main"
        | "net.minecraft.server.MinecraftServer" => "Vanilla",
        _ => return None,
    };
    let version = archive
        .by_name("version.json")
        .ok()
        .and_then(|v| serde_json::from_reader::<_, Value>(v.take(65536)).ok())
        .and_then(|v| v["id"].as_str().map(str::to_owned));
    Some((kind, version))
}
