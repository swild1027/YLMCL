//! Optional local artwork. Prefer pack/launcher icons; otherwise use an image
//! actually selected by a recognised title menu, not the first PNG in a tree.
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use ylmcl_core::SafeRelativePath;

fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let path = SafeRelativePath::parse(relative).ok()?.join_to(root);
    let suffix = path.strip_prefix(root).ok()?;
    if path.canonicalize().ok()? != root.canonicalize().ok()?.join(suffix) {
        return None;
    }
    Some(path)
}

fn config(root: &Path, name: &str) -> Option<String> {
    const LIMIT: u64 = 512 * 1024;
    let mut text = String::new();
    File::open(inside(root, name)?)
        .ok()?
        .take(LIMIT + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= LIMIT as usize).then_some(text)
}

pub(super) fn picture(root: &Path, name: &str) -> Option<PathBuf> {
    let lower = name.to_ascii_lowercase();
    if ![".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
    {
        return None;
    }
    let path = inside(root, name)?;
    let mut f = File::open(&path).ok()?;
    let size = f.metadata().ok()?.len();
    let mut buf = [0; 12];
    let header = &mut buf[..size.min(12) as usize];
    if size > 8 * 1024 * 1024 || f.read_exact(header).is_err() || !super::is_cover_image(header) {
        return None;
    }
    Some(path)
}

pub(super) fn platform_origin(
    instances: &Path,
    id: &str,
) -> Option<ylmcl_contract::PlatformPackOrigin> {
    serde_json::from_str(&config(instances, &format!("{id}/platform-pack.json"))?).ok()
}

fn entry<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|s| s.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}
fn prism(root: &Path) -> Option<PathBuf> {
    let doc = config(root, "instance.cfg")?;
    let key = entry(&doc, "iconKey")?;
    if key.contains(['/', '\\']) {
        return None;
    }
    picture(root, &format!("{key}.png"))
}

fn custom_main_menu(root: &Path) -> Option<PathBuf> {
    let doc = config(root, "config/CustomMainMenu/mainmenu.json")?;
    let json: serde_json::Value = serde_json::from_str(doc.trim_start_matches('\u{feff}')).ok()?;
    let (namespace, texture) = json
        .pointer("/images/logo/image")?
        .as_str()?
        .split_once(':')?;
    if namespace.is_empty()
        || !namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return None;
    }
    ["config/txloader/load", "resources"]
        .iter()
        .find_map(|dir| picture(root, &format!("{dir}/{namespace}/{texture}")))
}

fn blocks<'a>(doc: &'a str, key: &'static str) -> impl Iterator<Item = &'a str> {
    doc.split("\n}").filter_map(move |part| {
        let (head, body) = part.trim().split_once('{')?;
        (head.trim() == key).then_some(body)
    })
}

fn fancy_menu(root: &Path) -> Option<PathBuf> {
    let folder = "config/fancymenu/customization";
    let dir = inside(root, folder)?;
    let mut candidates = BTreeSet::new();
    let mut remaining = 2 * 1024 * 1024usize;
    for (i, file) in fs::read_dir(dir).ok()?.enumerate() {
        if i >= 64 {
            return None;
        }
        let file = file.ok()?;
        if file.path().extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let Some(text) = config(root, &format!("{folder}/{}", file.file_name().to_str()?)) else {
            continue;
        };
        remaining = remaining.checked_sub(text.len())?;
        let text = text.replace("\r\n", "\n");
        // Layouts start with a type declaration before their first block.
        if entry(&text, "type") != Some("fancymenu_layout") {
            continue;
        }
        let Some((_, rest)) = text.split_once("\nlayout-meta {") else {
            continue;
        };
        let Some((meta, elements)) = rest.split_once("\n}") else {
            continue;
        };
        if entry(meta, "identifier") != Some("title_screen")
            || entry(meta, "is_enabled") == Some("false")
        {
            continue;
        }
        for block in blocks(elements, "element") {
            if entry(block, "element_type") != Some("image") {
                continue;
            }
            let Some(name) = entry(block, "source")
                .and_then(|s| s.strip_prefix("[source:local]/config/fancymenu/assets/"))
            else {
                continue;
            };
            if !Path::new(name)
                .file_stem()
                .and_then(|x| x.to_str())
                .is_some_and(|stem| {
                    matches!(
                        stem.to_ascii_lowercase().as_str(),
                        "logo" | "title" | "packlogo" | "pack_logo"
                    )
                })
            {
                continue;
            }
            if let Some(path) = picture(root, &format!("config/fancymenu/assets/{name}")) {
                candidates.insert(path);
            }
        }
    }
    (candidates.len() == 1).then(|| candidates.pop_first().unwrap())
}
fn pack_menu(root: &Path) -> Option<PathBuf> {
    let cfg = config(root, "config/packmenu.cfg")?;
    let cfg = cfg.replace("\r\n", "\n");
    // Forge cfg comments precede these blocks. Read the named sections only.
    let section = |name: &str| {
        cfg.lines()
            .position(|line| line.trim() == format!("{name} {{"))
            .map(|i| {
                cfg.lines()
                    .skip(i + 1)
                    .take_while(|l| l.trim() != "}")
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    };
    let general = section("general")?;
    if entry(&general, "B:\"Folder Pack\"") == Some("false") {
        return None;
    }
    if let Some(logo) = section("logo") {
        if entry(&logo, "B:\"Enable Logo\"") == Some("true") {
            if let Some((ns, file)) =
                entry(&logo, "S:\"Texture Path\"").and_then(|s| s.split_once(':'))
            {
                if !ns.contains(['/', '\\']) {
                    if let Some(p) =
                        picture(root, &format!("packmenu/resources/assets/{ns}/{file}"))
                    {
                        return Some(p);
                    }
                }
            }
        }
    }
    // A menu background and a resource-pack thumbnail are not the pack identity.
    None
}
pub(super) fn discover(dir: &Path) -> Option<PathBuf> {
    prism(dir).or_else(|| {
        std::iter::once(dir.to_path_buf())
            .chain(
                ["game", ".minecraft", "minecraft"]
                    .into_iter()
                    .filter_map(|d| inside(dir, d)),
            )
            .find_map(|root| {
                custom_main_menu(&root)
                    .or_else(|| fancy_menu(&root))
                    .or_else(|| pack_menu(&root))
            })
    })
}

#[cfg(test)]
mod artwork_tests {
    use super::*;
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0123";
    fn put(dir: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bytes).unwrap();
        p
    }
    #[test]
    fn referenced_pack_assets_not_arbitrary_logos() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        put(root, "game/config/other/logo.png", PNG);
        let logo = put(
            root,
            "game/config/txloader/load/example/textures/mark.png",
            PNG,
        );
        let menu = put(
            root,
            "game/config/CustomMainMenu/mainmenu.json",
            br#"{"images":{"logo":{"image":"example:textures/mark.png"}}}"#,
        );
        assert_eq!(discover(root), Some(logo));
        fs::write(
            menu,
            br#"{"images":{"logo":{"image":"example:../../../other/logo.png"}}}"#,
        )
        .unwrap();
        assert_eq!(discover(root), None);
        put(root, "instance.cfg", b"name=Whatever\niconKey=my-pack");
        let icon = put(root, "my-pack.png", PNG);
        assert_eq!(discover(root), Some(icon));
    }
    #[test]
    fn original_pack_and_explicit_local_icon_take_precedence_over_menu_art() {
        use super::super::{cover_for, customize_cover, pack_cover, VersionCategory};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("arbitrary-name");
        put(&root, "icon.png", b"not image bytes");
        put(
            &root,
            "config/CustomMainMenu/mainmenu.json",
            br#"{"images":{"logo":{"image":"sample:brand.png"}}}"#,
        );
        let menu = put(&root, "resources/sample/brand.png", PNG);
        let data = tmp.path().join("state");
        let original = pack_cover(&data, "fixture");
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(&original, PNG).unwrap();
        let mut cover = cover_for(&root, VersionCategory::ModCapable);
        assert_eq!(cover.image_path.as_ref(), Some(&menu));
        customize_cover(&data, "fixture", &root, &mut cover);
        assert_eq!(cover.image_path.as_ref(), Some(&original));
        let explicit = put(&root, "PCL/Logo.png", PNG);
        let mut cover = cover_for(&root, VersionCategory::ModCapable);
        customize_cover(&data, "fixture", &root, &mut cover);
        assert_eq!(cover.image_path.as_ref(), Some(&explicit));
    }
    #[test]
    fn fancy_menu_requires_an_active_title_image() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        let img = put(root, "config/fancymenu/assets/LOGO.png", PNG);
        let docs="type = fancymenu_layout\n\nlayout-meta {\n identifier = title_screen\n is_enabled = true\n}\n\nelement {\n element_type = image\n source = [source:local]/config/fancymenu/assets/LOGO.png\n}\n";
        let cfg = put(
            root,
            "config/fancymenu/customization/menu.txt",
            docs.as_bytes(),
        );
        assert_eq!(discover(root), Some(img));
        fs::write(cfg, docs.replace("is_enabled = true", "is_enabled = false")).unwrap();
        assert_eq!(discover(root), None);
    }
    #[test]
    fn packmenu_only_uses_a_declared_logo_not_backgrounds_or_resource_pack_icons() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        put(root, "packmenu/resources/pack.png", PNG);
        put(
            root,
            "packmenu/resources/assets/packmenu/textures/gui/background.png",
            PNG,
        );
        assert_eq!(discover(root), None);
        put(root,"config/packmenu.cfg",b"general {\nB:\"Folder Pack\"=true\n B:\"Draw Panorama\"=false\n}\nlogo {\nB:\"Enable Logo\"=false\n}\n");
        assert_eq!(discover(root), None);
        let logo = put(
            root,
            "packmenu/resources/assets/example/textures/brand.png",
            PNG,
        );
        put(
            root,
            "config/packmenu.cfg",
            br#"general {
B:"Folder Pack"=true
}
logo {
B:"Enable Logo"=true
S:"Texture Path"=example:textures/brand.png
}
"#,
        );
        assert_eq!(discover(root), Some(logo));
    }
}
