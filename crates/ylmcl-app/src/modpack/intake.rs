//! Read-only routing for local files. A hint never grants trust or write
//! permission. The receiving importer owns validation, review and commit.
use super::{client, hmcl, PackArchive, Value, MAX_INDEX_BYTES, MODRINTH_INDEX_ENTRY};
use crate::version_pools::discovery::{local_absolute, ordinary, ordinary_path};
use std::{
    fs,
    io::Read,
    path::{Component, Path},
};

mod compatibility;
mod resources;
pub use compatibility::{Advice, Compatibility};
pub use resources::{DropDestination, GameResource, LocalInput};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    Modrinth,
    CurseForge,
    Prism,
    Hmcl,
    Mcbbs,
    Client,
    Packwiz,
    Ftb,
    Solder,
    AtLauncher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pack(Pack),
    Suite,
    GameData,
    Selection,
    Preferences,
    Layout,
    Media,
    Checklist,
    World,
    Server,
    Instance,
    Game,
    Folder,
    ResourcePack,
    DataPack,
    CombinedPack,
    Shaders,
    Addons,
    Archive,
    Mod,
    Plugin,
    Skin,
    Image,
    Music,
    History,
    Repository,
    Git,
    Material,
}

pub(super) fn distribution(json: &Value) -> Option<Pack> {
    if json.get("targets").is_some() {
        Some(Pack::Ftb)
    } else if json.get("configs").is_some() || json.get("noConfigs").is_some() {
        Some(Pack::AtLauncher)
    } else if json.get("minecraft").is_some() && json.get("mods").is_some() {
        Some(Pack::Solder)
    } else {
        None
    }
}

// This deliberately follows import_local's precedence. A pack can also
// contain saves or bundled assets. No extraction, URL resolution or JVM.
fn archive(z: &mut PackArchive, jar: bool) -> Result<Kind, String> {
    if z.has_duplicate_names() {
        return Err("压缩包内有重名文件，请核对来源。".into());
    }
    let mut prism = false;
    let mut packwiz = false;
    let mut client = false;
    let mut worlds = 0;
    let mut pack_root = None;
    let mut multiple_roots = false;
    let mut shaders = false;
    let mut addons = false;
    let mut plugin = false;
    let mut mod_file = false;
    let mut suite = false;
    let mut migration = false;
    let mut modrinth = false;
    let mut mcbbs = false;
    let mut curse = false;
    let mut hmcl = false;
    for name in z.entry_names() {
        let leaf = name.rsplit('/').next().unwrap_or_default();
        match name {
            "release.sig" | "release.json" | "ylmcl-server-suite.exe" => suite = true,
            "YLMCL-MIGRATION.json" | ylmcl_contract::EXPORT_MANIFEST_ENTRY => migration = true,
            MODRINTH_INDEX_ENTRY => modrinth = true,
            "mcbbs.packmeta" => mcbbs = true,
            "manifest.json" => curse = true,
            "modpack.json" => hmcl = true,
            "plugin.yml" | "paper-plugin.yml" | "bungee.yml" | "velocity-plugin.json" => {
                plugin = true
            }
            "fabric.mod.json"
            | "quilt.mod.json"
            | "mcmod.info"
            | "META-INF/mods.toml"
            | "META-INF/neoforge.mods.toml" => mod_file = true,
            _ => {}
        }
        match leaf {
            "mmc-pack.json" => prism = true,
            "pack.toml" => packwiz = true,
            "level.dat" if name.matches('/').count() <= 1 => worlds += 1,
            "pack.mcmeta" if !jar && name.matches('/').count() <= 1 => {
                let prefix = &name[..name.len() - leaf.len()];
                multiple_roots |= pack_root.replace(prefix.to_owned()).is_some();
            }
            _ => {}
        }
        if name.starts_with("shaders/")
            || name
                .split_once('/')
                .is_some_and(|(_, p)| p.starts_with("shaders/"))
        {
            shaders = true;
        }
        if name.starts_with("mods/")
            || name.starts_with("resourcepacks/")
            || name.starts_with("shaderpacks/")
            || name.starts_with("config/")
        {
            addons = true;
        }
        if name.ends_with(".json") && client::version_entry(name).is_some() {
            client = true;
        }
    }
    if suite {
        if jar || migration || modrinth || mcbbs || curse || hmcl || prism || packwiz || client {
            return Err("文件同时包含套件和其他内容。请重新选择单独的签名套件 ZIP。".into());
        }
        return Ok(Kind::Suite);
    }
    if jar {
        return Ok(if plugin && !mod_file {
            Kind::Plugin
        } else {
            Kind::Mod
        });
    }
    if migration {
        return Ok(Kind::GameData);
    }
    if modrinth {
        return Ok(Kind::Pack(Pack::Modrinth));
    }
    if mcbbs {
        return Ok(Kind::Pack(Pack::Mcbbs));
    }
    if curse {
        let content = z.read("manifest.json", MAX_INDEX_BYTES)?;
        let manifest: Value =
            serde_json::from_slice(&content).map_err(|_| "无法读取整合包的 manifest.json。")?;
        if hmcl::is_mcbbs_manifest(&content) {
            return Ok(Kind::Pack(Pack::Mcbbs));
        }
        if manifest.get("minecraft").is_some() || manifest["manifestType"] == "minecraftModpack" {
            return Ok(Kind::Pack(Pack::CurseForge));
        }
    }
    if hmcl {
        return Ok(Kind::Pack(Pack::Hmcl));
    }
    if prism {
        return Ok(Kind::Pack(Pack::Prism));
    }
    if packwiz {
        return Ok(Kind::Pack(Pack::Packwiz));
    }
    if client {
        return Ok(Kind::Pack(Pack::Client));
    }
    Ok(if worlds == 1 {
        Kind::World
    } else if worlds > 1 {
        Kind::History
    } else if let Some(root) = pack_root {
        if multiple_roots {
            return Err("压缩包里有多份资源，请把各个包分开拖入。".into());
        }
        let contains = |directory: &str| {
            z.entry_names().any(|entry| {
                entry
                    .strip_prefix(&root)
                    .is_some_and(|p| p.starts_with(directory))
            })
        };
        pack_kind(contains("data/"), contains("assets/"), contains("shaders/"))
    } else if shaders {
        Kind::Shaders
    } else if addons {
        Kind::Addons
    } else {
        Kind::Archive
    })
}

fn pack_kind(data: bool, assets: bool, shaders: bool) -> Kind {
    match (data, assets, shaders) {
        (true, true, _) => Kind::CombinedPack,
        (true, false, _) => Kind::DataPack,
        (false, false, true) => Kind::Shaders,
        _ => Kind::ResourcePack,
    }
}

fn json_input(path: &Path) -> Result<Kind, String> {
    // Export plan files may be larger than the 16 MiB distribution limit.
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(32 * 1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err("清单超过 32 MiB。".into());
    }
    let j: Value =
        serde_json::from_slice(&bytes).map_err(|_| "无法读取这个 JSON 文件，请确认格式。")?;
    let kind = match j.get("format").and_then(Value::as_str) {
        Some("ylmcl-preferences/1") => Kind::Preferences,
        Some("ylmcl-home/1") => Kind::Layout,
        Some("ylmcl-selection/1") => Kind::Selection,
        _ if j["format"].is_number()
            && j["mods"].is_array()
            && j.get("loaders").is_some()
            && j.get("declared_vanilla").is_some() =>
        {
            Kind::Checklist
        }
        _ if bytes.len() > MAX_INDEX_BYTES => return Err("整合包清单超过 16 MiB。".into()),
        _ => Kind::Pack(
            distribution(&j).ok_or("这份 JSON 不含可识别的分发、对单、导出或设置清单。")?,
        ),
    };
    Ok(kind)
}

fn directory(root: &Path) -> Kind {
    let has = |name: &str, dir: bool| {
        fs::symlink_metadata(root.join(name))
            .is_ok_and(|m| ordinary(&m) && if dir { m.is_dir() } else { m.is_file() })
    };
    if has("mmc-pack.json", false) && has("instance.cfg", false) {
        Kind::Instance
    } else if has("server.properties", false)
        || has("eula.txt", false) && has("logs", true)
        // Route a probable wrapper to read-only inspection. The suite itself
        // must identify the actual working directory before registration.
        || has("permission.yml", false) && has("config.yml", false) && (has("mcdr", true) || has("plugins", true))
    {
        Kind::Server
    } else if has("level.dat", false) {
        Kind::World
    } else if has("versions", true)
        || has(".minecraft", true)
        || has("minecraftinstance.json", false)
        || has("instance.json", false)
        || has("mmc-pack.json", false)
        || has("profiles", true)
    {
        Kind::Game
    } else if has("pack.mcmeta", false) {
        pack_kind(has("data", true), has("assets", true), has("shaders", true))
    } else if has("shaders", true) {
        Kind::Shaders
    } else if has("config", false) && has("snapshots", true) && has("data", true) {
        Kind::Repository
    } else if has(".git", true) {
        Kind::Git
    } else {
        Kind::Folder
    }
}

/// Complete classification only after the OS drop. A drag-over never reads
/// user files. In particular a dropped executable is never probed by running it.
pub fn identify(path: &Path) -> Result<Kind, String> {
    classify(path, |jar| archive(&mut open_zip(path)?, jar))
}

fn open_zip(path: &Path) -> Result<PackArchive, String> {
    PackArchive::open(path).map_err(|_| "无法读取压缩文件。请检查它是否已下载完整。".into())
}

fn classify(
    path: &Path,
    inspect_zip: impl FnOnce(bool) -> Result<Kind, String>,
) -> Result<Kind, String> {
    if !local_absolute(path)
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || path.to_str().is_none()
    {
        return Err("请选择本机文件或目录，网络路径请先复制到本机。".into());
    }
    #[cfg(windows)]
    if path
        .components()
        .any(|c| matches!(c,Component::Normal(p) if p.as_encoded_bytes().contains(&b':')))
    {
        return Err("请使用普通文件路径。".into());
    }
    if !path.parent().is_some_and(ordinary_path) {
        return Err("请拖入实际目录中的本地文件，不能使用链接或整个磁盘。".into());
    }
    let m = fs::symlink_metadata(path).map_err(|_| "文件已移动或无法访问。请重新拖入。")?;
    if !ordinary(&m) || !(m.is_file() || m.is_dir()) {
        return Err("请使用实际文件。云端内容需先下载到本机，快捷方式需改用原件。".into());
    }
    if m.is_dir() {
        return Ok(directory(path));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "exe" | "bat" | "cmd" | "ps1" | "lnk" | "url" | "msi" | "dll" | "com" | "scr"
    ) {
        return Err("不能拖入程序或快捷方式。请使用整合包、签名套件或实际游戏目录。".into());
    }
    let mut header = [0; 24];
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let n = m.len().min(header.len() as u64) as usize;
    f.read_exact(&mut header[..n])
        .map_err(|_| "文件内容发生了变化。请重新拖入。")?;
    drop(f);
    if header.starts_with(b"YLMCLMEDIA1\n") {
        return Ok(Kind::Media);
    }
    match ext.as_str() {
        "zip" | "mrpack" | "jar" => inspect_zip(ext == "jar"),
        "json" if m.len() > 32 * 1024 * 1024 => Err("清单超过 32 MiB。".into()),
        "json" => json_input(path),
        "png" if header.starts_with(b"\x89PNG\r\n\x1a\n") && &header[12..16] == b"IHDR" => {
            let dim = |b: &[u8]| u32::from_be_bytes(b.try_into().unwrap());
            Ok(
                if n == 24 && dim(&header[16..20]) == 64 && matches!(dim(&header[20..24]), 32 | 64)
                {
                    Kind::Skin
                } else {
                    Kind::Image
                },
            )
        }
        "jpg" | "jpeg" if header.starts_with(&[255, 216, 255]) => Ok(Kind::Image),
        "webp" if header.starts_with(b"RIFF") && &header[8..12] == b"WEBP" => Ok(Kind::Image),
        "mp3" | "m4a" | "wav" | "ogg" => Ok(Kind::Music),
        "tar" | "tgz" | "gz" | "zst" => Ok(Kind::History),
        "toml" | "ini" | "cfg" | "conf" | "properties" | "yml" | "yaml" | "lang" | "txt"
        | "snbt" | "nbt" | "litematic" | "schem" | "schematic" => Ok(Kind::Addons),
        "sql" | "dump" | "db" | "sqlite" | "sqlite3" | "bak" => Ok(Kind::Material),
        "ylmcl-media" => Err("媒体迁移包缺少有效的 YLMCL 文件头。".into()),
        _ => Err(
            "没有识别出可导入的内容。可拖入游戏目录、整合包、Mod、存档、媒体或 YLMCL 备份。".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::zip;
    use super::*;

    #[test]
    fn all_ten_client_layouts_are_distinct_and_only_read() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("同名.ZIP");
        for (expected, name, bytes) in [
            (Pack::Modrinth, "modrinth.index.json", "{}"),
            (
                Pack::CurseForge,
                "manifest.json",
                r#"{"manifestType":"minecraftModpack","minecraft":{"version":"1.20.1"}}"#,
            ),
            (
                Pack::Mcbbs,
                "manifest.json",
                r#"{"manifestType":"minecraftModpack","addons":[]}"#,
            ),
            (Pack::Mcbbs, "mcbbs.packmeta", "{}"),
            (Pack::Hmcl, "modpack.json", "{}"),
            (Pack::Prism, "Instances/Cloud/mmc-pack.json", "{}"),
            (Pack::Packwiz, "Server/pack.toml", "index='index.toml'"),
            (Pack::Client, "Client/.minecraft/versions/A/A.json", "{}"),
        ] {
            let bytes = zip(&[
                (name, bytes.as_bytes()),
                ("overrides/saves/test/level.dat", b"world"),
            ]);
            fs::write(&file, &bytes).unwrap();
            assert_eq!(identify(&file).unwrap(), Kind::Pack(expected));
            assert_eq!(fs::read(&file).unwrap(), bytes);
        }
        let json = tmp.path().join("同名.json");
        for (expected, body) in [
            (Pack::Ftb, r#"{"targets":[]}"#),
            (Pack::AtLauncher, r#"{"noConfigs":true}"#),
            (Pack::Solder, r#"{"minecraft":"1.12","mods":[]}"#),
        ] {
            fs::write(&json, body).unwrap();
            assert_eq!(identify(&json).unwrap(), Kind::Pack(expected));
        }
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    }

    #[test]
    fn suite_markers_never_authorize_install_or_fall_through_to_game_import() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("mods.zip");
        fs::write(
            &file,
            zip(&[("release.json", b"{}"), ("release.sig", b"fake")]),
        )
        .unwrap();
        assert_eq!(identify(&file).unwrap(), Kind::Suite);
        fs::write(
            &file,
            zip(&[("release.json", b"{}"), ("modrinth.index.json", b"{}")]),
        )
        .unwrap();
        assert!(identify(&file).is_err());
        fs::write(&file, b"damaged").unwrap();
        assert!(identify(&file).is_err());
        fs::write(
            &file,
            zip(&[("pack.mcmeta", b"{}"), ("pack.mcmeta", b"duplicate")]),
        )
        .unwrap();
        assert!(identify(&file).is_err());
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[test]
    fn routing_checks_file_and_folder_content() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("世界.zip");
        fs::create_dir(&dir).unwrap();
        assert_eq!(identify(&dir).unwrap(), Kind::Folder);
        fs::write(dir.join("level.dat"), b"").unwrap();
        assert_eq!(identify(&dir).unwrap(), Kind::World);
        let file = dir.join("example.zip");
        for (entry, kind) in [
            ("One/level.dat", Kind::World),
            ("One/pack.mcmeta", Kind::ResourcePack),
            ("shaders/composite.fsh", Kind::Shaders),
            ("YLMCL-MIGRATION.json", Kind::GameData),
            ("ylmcl-export.json", Kind::GameData),
            ("mods/a.jar", Kind::Addons),
            ("unrelated/myversions/A/A.json", Kind::Archive),
            ("saves/a/level.dat", Kind::Archive),
        ] {
            fs::write(&file, zip(&[(entry, b"{}")])).unwrap();
            assert_eq!(identify(&file).unwrap(), kind);
        }
        for (json, kind) in [
            (r#"{"format":"ylmcl-home/1"}"#, Kind::Layout),
            (r#"{"format":"ylmcl-preferences/1"}"#, Kind::Preferences),
            (r#"{"format":"ylmcl-selection/1"}"#, Kind::Selection),
            (
                r#"{"format":2,"loaders":{},"mods":[],"declared_vanilla":true}"#,
                Kind::Checklist,
            ),
        ] {
            let path = tmp.path().join("文档.json");
            fs::write(&path, json).unwrap();
            assert_eq!(identify(&path).unwrap(), kind);
        }
        let f = dir.join("pack.jar");
        fs::write(&f, zip(&[("plugin.yml", b"name: example")])).unwrap();
        assert_eq!(identify(&f).unwrap(), Kind::Plugin);
        fs::write(&f, zip(&[("fabric.mod.json", b"{}")])).unwrap();
        assert_eq!(identify(&f).unwrap(), Kind::Mod);
        fs::write(dir.join("server.properties"), "").unwrap();
        assert_eq!(identify(&dir).unwrap(), Kind::Server);
        for f in ["instance.cfg", "mmc-pack.json"] {
            fs::write(dir.join(f), []).unwrap()
        }
        assert_eq!(identify(&dir).unwrap(), Kind::Instance);
        fs::write(&file, b"YLMCLMEDIA1\n").unwrap();
        assert_eq!(identify(&file).unwrap(), Kind::Media);
    }

    #[test]
    fn unknown_json_executables_and_relative_or_oversized_sources_stay_out() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(identify(Path::new("relative.zip")).is_err());
        for name in ["unknown.json", "fake.exe", "unknown.png", "linked.lnk"] {
            let f = tmp.path().join(name);
            fs::write(&f, b"{}").unwrap();
            assert!(identify(&f).is_err());
        }
        let f = tmp.path().join("enormous.json");
        let file = fs::File::create(&f).unwrap();
        file.set_len(32 * 1024 * 1024 + 1).unwrap();
        drop(file);
        assert!(identify(&f).is_err());
        assert!(identify(&tmp.path().join("folder/../unknown.json")).is_err());
    }
}
