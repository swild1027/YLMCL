#[path = "build/biome_art.rs"]
mod biome_art;
#[cfg(windows)]
#[path = "src/brand.rs"]
mod brand;
#[cfg(windows)]
#[path = "build/command_core.rs"]
mod command_core;
#[cfg(windows)]
#[path = "build/icon.rs"]
mod icon;
#[cfg(windows)]
#[path = "../scripts/release/windows_resources.rs"]
mod windows_resources;
fn main() {
    println!("cargo:rerun-if-env-changed=YLMCL_CLOSED_BETA");
    println!("cargo:rustc-check-cfg=cfg(ylmcl_closed_beta)");
    if std::env::var_os("YLMCL_CLOSED_BETA").is_some() {
        for var in [
            "YLMCL_QA_RELEASE_PORT",
            "YLMCL_RELEASE_PUBLIC_KEY",
            "YLMCL_SUITE_PUBLIC_KEY",
            "YLMCL_BETA_SUPERVISOR_SHA256",
        ] {
            println!("cargo:rerun-if-env-changed={var}");
        }
        assert!(
            std::env::var("YLMCL_CLOSED_BETA").as_deref() == Ok("1")
                && std::env::var_os("YLMCL_QA_RELEASE_PORT").is_none()
                && std::env::var_os("YLMCL_RELEASE_PUBLIC_KEY").is_none()
                && std::env::var_os("CARGO_FEATURE_UI_REPLAY").is_none()
                && std::env::var_os("CARGO_FEATURE_HEADLESS_UI").is_none()
                && std::env::var("YLMCL_BETA_SUPERVISOR_SHA256")
                    .is_ok_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
                && std::env::var("YLMCL_SUITE_PUBLIC_KEY")
                    .is_ok_and(|key| key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())),
            "Closed beta requires a supervisor digest and local suite key, with online releases and replay disabled"
        );
        println!("cargo:rustc-cfg=ylmcl_closed_beta");
    }
    // Unoptimized GPUI startup needs more room than MSVC's default main-thread
    // stack reserve. Replay already runs on a 16 MiB thread, so its success does
    // not exercise this requirement of the normal Windows entry point.
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows")
    ) && matches!(std::env::var("CARGO_CFG_TARGET_ENV").as_deref(), Ok("msvc"))
        && matches!(std::env::var("OPT_LEVEL").as_deref(), Ok("0"))
    {
        println!("cargo:rustc-link-arg-bin=ylmcl-gpui=/STACK:16777216");
    }

    // Inventory illustrations use the multicolour artwork.
    const PATH: &str = "../frontend/src/assets/resource-items.svg";
    println!("cargo:rerun-if-changed={PATH}");
    let sprite = std::fs::read_to_string(PATH).expect("shared inventory artwork");
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=src/brand.rs");
        icon::write(&output);
        windows_resources::link(&output, "ylmcl-gpui", "YLMCL", true);
    }
    theme_tokens(&output);
    biome_art::generate(&output);
    // The built-in skies share a 3:1 aspect ratio. An uncompressed
    // first paint avoids blocking on a second decoder or reading user art.
    for (file, source) in [
        ("dawn", "assets/daybreak.webp"),
        ("night", "assets/observatory.webp"),
        ("valley", "../frontend/src/assets/taiga-valley.webp"),
    ] {
        println!("cargo:rerun-if-changed={source}");
        let full = image::open(source).expect("built-in landscape");
        let mut small = full.thumbnail_exact(384, 128).into_rgba8();
        for p in small.pixels_mut() {
            p.0.swap(0, 2);
        }
        std::fs::write(output.join(format!("{file}.bgra")), small.into_raw())
            .expect("landscape preview");
    }
    #[cfg(windows)]
    command_core::compile(&output);
    for key in ["modpack", "mod", "resourcepack", "shader", "datapack"] {
        let (_, symbol) = sprite
            .split_once(&format!("<symbol id=\"{key}\""))
            .expect("missing inventory symbol");
        let (attributes, paths) = symbol.split_once('>').unwrap();
        let (paths, _) = paths.split_once("</symbol>").unwrap();
        std::fs::write(output.join(format!("{key}.svg")),format!(r#"<svg xmlns="http://www.w3.org/2000/svg" fill="none" width="96" height="96" {attributes}>{paths}</svg>"#)).unwrap();
    }
}

/// Generate native colour tables from the product palette source. This is a bounded token reader, not
/// a CSS renderer; missing required product tokens are a build error.
fn theme_tokens(out: &std::path::Path) {
    use std::{collections::BTreeMap, fmt::Write};
    const PATH: &str = "../frontend/src/launcher-theme.css";
    println!("cargo:rerun-if-changed={PATH}");
    let css = std::fs::read_to_string(PATH).expect("shared launcher palettes");
    let apply = |map: &mut BTreeMap<String, u32>, selector: &str| {
        let marker = format!("{selector} {{");
        let (_, body) = css
            .split_once(&marker)
            .unwrap_or_else(|| panic!("missing palette {selector}"));
        for prop in body.split_once('}').expect("closed palette").0.split(';') {
            let Some((k, h)) = prop.split_once(':') else {
                continue;
            };
            let Some(hex) = h.trim().strip_prefix('#').filter(|h| h.len() == 6) else {
                continue;
            };
            map.insert(
                k.trim().to_owned(),
                u32::from_str_radix(hex, 16).expect("product colour"),
            );
        }
    };
    let encode = |map: &BTreeMap<String, u32>| {
        let mut result = String::from("Palette{");
        for (k, field) in [
            ("bg", "bg"),
            ("surface", "surface"),
            ("surface-hover", "hover"),
            ("raised", "raised"),
            ("border", "border"),
            ("text", "text"),
            ("muted", "muted"),
            ("accent", "accent"),
            ("accent-ink", "ink"),
            ("danger", "danger"),
        ] {
            write!(&mut result, "{field}:0x{:06x},", map[&format!("--{k}")]).unwrap();
        }
        write!(&mut result, "rail:{:?}}}", map.get("--rail-bg").copied()).unwrap();
        result
    };
    let mut source = String::from("const PLAYER:[[Palette;6];2]=[");
    for light in [false, true] {
        let mut base = BTreeMap::new();
        apply(&mut base, ":root");
        if light {
            apply(&mut base, r#":root[data-theme="light"]"#)
        }
        source.push('[');
        for k in ["forest", "cherry", "desert", "snow", "nether", "end"] {
            let mut map = base.clone();
            if k != "forest" {
                let selector = if light {
                    format!(r#":root[data-theme="light"][data-biome="{k}"]"#)
                } else {
                    format!(r#":root[data-biome="{k}"]:not([data-theme="light"])"#)
                };
                apply(&mut map, &selector)
            }
            source.push_str(&encode(&map));
            source.push(',');
        }
        source.push_str("],");
    }
    source.push_str("];\nconst OPERATOR:[Palette;2]=[");
    for selector in [
        r#".suite-shell, :root[data-workspace="server"]"#,
        r#":root[data-theme="light"] .suite-shell, :root[data-theme="light"][data-workspace="server"]"#,
    ] {
        let mut map = BTreeMap::new();
        apply(&mut map, selector);
        source.push_str(&encode(&map));
        source.push(',')
    }
    source.push_str("];");
    std::fs::write(out.join("product_palette.rs"), source).expect("native product palettes");
}
