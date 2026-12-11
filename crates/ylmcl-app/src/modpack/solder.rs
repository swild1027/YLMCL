//! Technic Solder builds distribute ordered ZIP components, not mod JAR URLs.
use super::{ComponentArchive, LocalPack, OverridesDir};
use serde::Deserialize;
use ylmcl_contract::CommandError;
use ylmcl_core::{ModpackPlan, PackLoader};
use ylmcl_storage::FileHash;

#[derive(Deserialize)]
struct Build {
    minecraft: String,
    forge: Option<String>,
    memory: Option<i32>,
    mods: Vec<Component>,
}
#[derive(Deserialize)]
struct Component {
    name: String,
    version: String,
    url: String,
    md5: String,
    filesize: Option<u64>,
}

pub(super) fn parse(bytes: &[u8]) -> Result<LocalPack, CommandError> {
    let build: Build = serde_json::from_slice(bytes).map_err(invalid)?;
    crate::source::validate_segment(&build.minecraft, "Solder Minecraft version")?;
    let normalize = |version: String| {
        version
            .strip_prefix(&format!("{}-", build.minecraft))
            .unwrap_or(&version)
            .to_string()
    };
    let mut forge = build.forge.filter(|value| !value.is_empty()).map(normalize);
    let mut archives = Vec::new();
    for component in build.mods {
        if component.name == "forge" {
            let version = normalize(component.version);
            if forge.as_ref().is_some_and(|declared| *declared != version) {
                return Err(invalid("Forge 组件版本与 build 声明不一致。"));
            }
            forge = Some(version);
        }
        let url = reqwest::Url::parse(&component.url).map_err(invalid)?;
        if !matches!(url.scheme(), "https" | "http")
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(invalid("组件下载 URL 无效。"));
        }
        archives.push(ComponentArchive {
            url: url.into(),
            checksum: FileHash::new("md5", component.md5).map_err(invalid)?,
            size: component.filesize,
        });
    }
    let loader = forge
        .map(|version| {
            crate::source::validate_segment(&version, "Solder Forge version")?;
            Ok::<_, CommandError>(PackLoader {
                id: "forge".into(),
                version,
            })
        })
        .transpose()?;
    Ok(LocalPack {
        name: None,
        plan: ModpackPlan {
            minecraft: build.minecraft,
            loader,
            files: Vec::new(),
        },
        overrides: OverridesDir {
            pack_icon: None,
            dir: String::new(),
            exclude: Vec::new(),
            prism_patch: None,
            mapped: Vec::new(),
            selected: None,
            memory_mb: build.memory,
            archives,
        },
    })
}
fn invalid(error: impl std::fmt::Display) -> CommandError {
    CommandError::invalid_argument(format!("Solder build 清单：{error}"))
}
