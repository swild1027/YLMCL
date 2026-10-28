//! Official-first source ordering with the BMCLAPI mirror as a fallback.

use std::fmt;
use std::str::FromStr;

use reqwest::Url;

/// Which download sources a request may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadSourceMode {
    /// Official sources first, then a mirror for every source that has one.
    #[default]
    Auto,
    /// Official sources only.
    Official,
    /// The mirror first, then the official source as a fallback.
    Bmclapi,
}

impl fmt::Display for DownloadSourceMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Auto => "auto",
            Self::Official => "official",
            Self::Bmclapi => "bmclapi",
        };
        f.write_str(name)
    }
}

impl FromStr for DownloadSourceMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "official" => Ok(Self::Official),
            "bmclapi" => Ok(Self::Bmclapi),
            other => Err(format!(
                "download source must be auto, official, or bmclapi, not {other:?}"
            )),
        }
    }
}

/// The mirror that backs the official Minecraft download hosts.
pub const BMCLAPI_BASE: &str = "https://bmclapi2.bangbang93.com";

/// Map one official URL onto the BMCLAPI mirror.
///
/// The six mappings mirror the old C# launcher
/// (`src/YLMCL.Core/Urls.cs` `ToMirror`): the Maven hosts share `/maven`,
/// resource objects live under `/assets`, and the metadata hosts keep their
/// path.  Hosts without a mirror mapping return `None`.
pub fn mirror_url(official: &str) -> Option<String> {
    let url = Url::parse(official).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let path = url.path();
    let mirrored_path = match host.as_str() {
        "libraries.minecraft.net" | "maven.minecraftforge.net" => {
            format!("/maven{path}")
        }
        "maven.neoforged.net" => {
            let rest = path.strip_prefix("/releases").unwrap_or(path);
            format!("/maven{rest}")
        }
        "resources.download.minecraft.net" => format!("/assets{path}"),
        "piston-meta.mojang.com" | "launchermeta.mojang.com" | "piston-data.mojang.com" => {
            path.to_string()
        }
        "meta.fabricmc.net" => format!("/fabric-meta{path}"),
        _ => return None,
    };
    let query = url
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    Some(format!("{BMCLAPI_BASE}{mirrored_path}{query}"))
}

/// Build the ordered source list for a file.
///
/// `mirror_allowed` is false for artifacts without a trustworthy SHA-1: the
/// mirror cannot prove content correctness for those, so the official host is
/// the only source.
pub fn expand_sources(
    official: &[String],
    mode: DownloadSourceMode,
    mirror_allowed: bool,
) -> Vec<String> {
    if mode == DownloadSourceMode::Official || !mirror_allowed {
        return dedup(official.to_vec());
    }
    let mirrors: Vec<String> = official.iter().filter_map(|url| mirror_url(url)).collect();
    let mut ordered = Vec::with_capacity(official.len() + mirrors.len());
    match mode {
        DownloadSourceMode::Auto => {
            ordered.extend(official.iter().cloned());
            ordered.extend(mirrors);
        }
        DownloadSourceMode::Bmclapi => {
            ordered.extend(mirrors);
            ordered.extend(official.iter().cloned());
        }
        DownloadSourceMode::Official => {}
    }
    dedup(ordered)
}

fn dedup(mut sources: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    sources.retain(|source| seen.insert(source.clone()));
    sources
}

#[cfg(test)]
mod tests {
    use super::*;

    fn official(host: &str, path: &str) -> String {
        format!("https://{host}{path}")
    }

    #[test]
    fn every_known_host_maps_to_the_documented_path() {
        assert_eq!(
            mirror_url(&official(
                "libraries.minecraft.net",
                "/com/mojang/brigadier/1.0.18/brigadier-1.0.18.jar"
            )),
            Some(format!(
                "{BMCLAPI_BASE}/maven/com/mojang/brigadier/1.0.18/brigadier-1.0.18.jar"
            ))
        );
        assert_eq!(
            mirror_url(&official(
                "resources.download.minecraft.net",
                "/ab/abcdef0123456789"
            )),
            Some(format!("{BMCLAPI_BASE}/assets/ab/abcdef0123456789"))
        );
        assert_eq!(
            mirror_url(&official(
                "piston-meta.mojang.com",
                "/mc/game/version_manifest_v2.json"
            )),
            Some(format!("{BMCLAPI_BASE}/mc/game/version_manifest_v2.json"))
        );
        assert_eq!(
            mirror_url(&official("meta.fabricmc.net", "/v2/versions/loader/1.20.1")),
            Some(format!(
                "{BMCLAPI_BASE}/fabric-meta/v2/versions/loader/1.20.1"
            ))
        );
        assert_eq!(
            mirror_url(&official(
                "maven.minecraftforge.net",
                "/net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0.jar"
            )),
            Some(format!(
                "{BMCLAPI_BASE}/maven/net/minecraftforge/forge/1.20.1-47.2.0/forge-1.20.1-47.2.0.jar"
            ))
        );
        assert_eq!(
            mirror_url(&official(
                "maven.neoforged.net",
                "/releases/net/neoforged/neoforge/21.1.1/neoforge-21.1.1.jar"
            )),
            Some(format!(
                "{BMCLAPI_BASE}/maven/net/neoforged/neoforge/21.1.1/neoforge-21.1.1.jar"
            ))
        );
    }

    #[test]
    fn unknown_hosts_have_no_mirror() {
        assert_eq!(mirror_url("https://example.com/a.jar"), None);
        assert_eq!(mirror_url("not a url"), None);
    }

    #[test]
    fn auto_puts_official_first_and_bmclapi_puts_the_mirror_first() {
        let sources = vec![
            official("libraries.minecraft.net", "/a.jar"),
            official("piston-data.mojang.com", "/b.jar"),
        ];
        let auto = expand_sources(&sources, DownloadSourceMode::Auto, true);
        assert_eq!(auto[0], sources[0]);
        assert_eq!(auto[1], sources[1]);
        assert!(auto[2].starts_with(BMCLAPI_BASE));
        assert!(auto[3].starts_with(BMCLAPI_BASE));

        let mirror_first = expand_sources(&sources, DownloadSourceMode::Bmclapi, true);
        assert!(mirror_first[0].starts_with(BMCLAPI_BASE));
        assert!(mirror_first[1].starts_with(BMCLAPI_BASE));
        assert_eq!(mirror_first[2], sources[0]);
        assert_eq!(mirror_first[3], sources[1]);
    }

    #[test]
    fn official_mode_and_artifacts_without_a_sha1_only_use_official() {
        let sources = vec![official("libraries.minecraft.net", "/a.jar")];
        assert_eq!(
            expand_sources(&sources, DownloadSourceMode::Official, true),
            sources
        );
        assert_eq!(
            expand_sources(&sources, DownloadSourceMode::Auto, false),
            sources
        );
        assert_eq!(
            expand_sources(&sources, DownloadSourceMode::Bmclapi, false),
            sources
        );
    }

    #[test]
    fn mode_parses_the_three_documented_values() {
        assert_eq!(
            "auto".parse::<DownloadSourceMode>().unwrap(),
            DownloadSourceMode::Auto
        );
        assert_eq!(
            "official".parse::<DownloadSourceMode>().unwrap(),
            DownloadSourceMode::Official
        );
        assert_eq!(
            "bmclapi".parse::<DownloadSourceMode>().unwrap(),
            DownloadSourceMode::Bmclapi
        );
        assert!("cdn".parse::<DownloadSourceMode>().is_err());
    }
}
