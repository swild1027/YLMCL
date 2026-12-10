//! Read-only evidence from the *edition archive*, not the mutable game folder.
use super::pack_intent;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use ylmcl_contract::PackMemberTransition;
use ylmcl_core::SafeRelativePath;
use ylmcl_orchestrator::zip::PackArchive;

const MAX_DESCRIPTOR: usize = 64 * 1024;
const MAX_JAR: usize = 32 * 1024 * 1024;
const MAX_JARS: usize = 2048;
const MAX_EVIDENCE_BYTES: usize = 1024 * 1024 * 1024;

struct Descriptor {
    project: String,
    format: String,
    hash: String,
}

fn provider(data: &[u8]) -> Option<(String, Descriptor)> {
    let doc: toml::Value = toml::from_slice(data).ok()?;
    let filename = doc.get("filename")?.as_str()?;
    if filename.contains(['/', '\\']) || !filename.to_ascii_lowercase().ends_with(".jar") {
        return None;
    }
    let path = format!("mods/{filename}");
    SafeRelativePath::parse(&path).ok()?;
    let update = doc.get("update")?;
    let project = match (update.get("curseforge"), update.get("modrinth")) {
        (Some(cf), None) => {
            let project = cf.get("project-id")?.as_integer().filter(|id| *id > 0)?;
            cf.get("file-id")?.as_integer().filter(|id| *id > 0)?;
            format!("curseforge:{project}")
        }
        (None, Some(mr)) => {
            let project = mr.get("mod-id")?.as_str()?;
            if project.len() != 8
                || !project.bytes().all(|b| b.is_ascii_alphanumeric())
                || mr.get("version")?.as_str()?.is_empty()
            {
                return None;
            }
            format!("modrinth:{project}")
        }
        _ => return None,
    };
    let download = doc.get("download")?;
    Some((
        path,
        Descriptor {
            project,
            format: download.get("hash-format")?.as_str()?.to_owned(),
            hash: download.get("hash")?.as_str()?.to_ascii_lowercase(),
        },
    ))
}

impl Descriptor {
    fn verifies(&self, bytes: &[u8]) -> bool {
        let actual = match self.format.as_str() {
            "sha1" => ylmcl_storage::sha1_hex(bytes),
            "sha256" => format!("{:x}", Sha256::digest(bytes)),
            "sha512" => format!("{:x}", Sha512::digest(bytes)),
            // A fuzzy download fingerprint does not bind this descriptor to these bytes.
            _ => return false,
        };
        self.hash == actual
    }
}

fn repository(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str() != Some("github.com")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    let owner = parts.next()?;
    let repo = parts.next()?;
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && !matches!(s, "." | "..")
    };
    if !valid(owner)
        || !valid(repo)
        || !matches!(
            parts.next(),
            None | Some("" | "releases" | "issues" | "wiki" | "tree" | "blob")
        )
    {
        return None;
    }
    Some(format!("{owner}/{repo}").to_ascii_lowercase())
}

fn legacy(bytes: &[u8]) -> Option<String> {
    let mut jar = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut meta = jar.by_name("mcmod.info").ok()?;
    if meta.size() > MAX_DESCRIPTOR as u64 {
        return None;
    }
    let mut data = Vec::new();
    (&mut meta)
        .take((MAX_DESCRIPTOR + 1) as u64)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > MAX_DESCRIPTOR {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&data).ok()?;
    let mods = json
        .as_array()
        .or_else(|| json.get("modList")?.as_array())?;
    if mods.is_empty() || mods.len() > 32 {
        return None;
    }
    let mut facts = Vec::new();
    for entry in mods {
        let id = entry.get("modid")?.as_str()?;
        if id.is_empty()
            || id.len() > 80
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-|.".contains(&b))
        {
            return None;
        }
        facts.push((
            id.to_ascii_lowercase(),
            repository(entry.get("url")?.as_str()?)?,
        ));
    }
    facts.sort_unstable();
    if facts.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    let evidence = serde_json::to_vec(&facts).ok()?;
    Some(format!("legacy:{}", ylmcl_storage::sha1_hex(&evidence)))
}

pub(super) fn prism(
    archive: &mut PackArchive,
    members: &BTreeMap<String, String>,
    cancelled: impl Fn() -> bool,
) -> pack_intent::Identities {
    let mut descriptors = BTreeMap::new();
    for (path, entry) in members {
        if cancelled() {
            return Default::default();
        }
        if path
            .strip_prefix("mods/.index/")
            .is_some_and(|name| !name.contains('/') && name.ends_with(".pw.toml"))
        {
            let Some((target, descriptor)) = archive
                .read(entry, MAX_DESCRIPTOR)
                .ok()
                .and_then(|bytes| provider(&bytes))
            else {
                continue;
            };
            // Two declarations for one destination are ambiguous, including when they agree.
            descriptors
                .entry(target)
                .and_modify(|old| *old = None)
                .or_insert(Some(descriptor));
        }
    }
    let jars = members.iter().filter(|(path, _)| {
        path.strip_prefix("mods/")
            .is_some_and(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".jar"))
    });
    let mut budget = MAX_EVIDENCE_BYTES;
    let mut results = pack_intent::Identities::new();
    for (path, entry) in jars.take(MAX_JARS) {
        if budget == 0 || cancelled() {
            break;
        }
        let Ok(bytes) = archive.read(entry, MAX_JAR.min(budget)) else {
            continue;
        };
        budget -= bytes.len();
        let id = match descriptors.get(path) {
            Some(Some(descriptor)) if descriptor.verifies(&bytes) => {
                Some(descriptor.project.clone())
            }
            Some(_) => None,
            None => legacy(&bytes),
        };
        if let Some(id) = id {
            results.insert(path.clone(), id);
        }
    }
    results
}

pub(super) fn moves(
    old: &pack_intent::Identities,
    new: &pack_intent::Identities,
) -> Vec<PackMemberTransition> {
    fn unique(map: &pack_intent::Identities) -> BTreeMap<&str, Option<&str>> {
        let mut result = BTreeMap::new();
        for (path, id) in map {
            result
                .entry(id.as_str())
                .and_modify(|old| *old = None)
                .or_insert(Some(path.as_str()));
        }
        result
    }
    let next = unique(new);
    unique(old)
        .into_iter()
        .filter_map(|(id, path)| {
            let from = path?;
            let to = (*next.get(id)?)?;
            (from != to && !old.contains_key(to) && !new.contains_key(from)).then(|| {
                PackMemberTransition {
                    from: from.to_owned(),
                    to: to.to_owned(),
                    evidence: if id.starts_with("legacy:") {
                        "项目仓库与 Mod 声明一致"
                    } else {
                        "平台项目一致"
                    }
                    .into(),
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn forge_jar(metadata: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("mcmod.info", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(metadata.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn legacy_evidence_uses_the_repository_and_entire_declared_mod_set_not_version_or_name() {
        let old = forge_jar(
            r#"[{"modid":"example","url":"https://github.com/Owner/Example/releases","version":"1"}]"#,
        );
        let next = forge_jar(
            r#"{"modList":[{"modid":"example","url":"https://github.com/owner/example","version":"2"}]}"#,
        );
        let fork = forge_jar(r#"[{"modid":"example","url":"https://github.com/Other/Example"}]"#);
        let bundle = forge_jar(
            r#"[{"modid":"example","url":"https://github.com/owner/example"},{"modid":"addon","url":"https://github.com/owner/example"}]"#,
        );
        let spoofed = forge_jar(
            r#"[{"modid":"example","url":"https://github.com.example.org/owner/example"}]"#,
        );
        assert!(legacy(&old).is_some());
        assert_eq!(legacy(&old), legacy(&next));
        assert_ne!(legacy(&old), legacy(&fork));
        assert_ne!(legacy(&old), legacy(&bundle));
        assert_eq!(legacy(&spoofed), None);
    }

    #[test]
    fn provider_claims_must_match_bytes_and_moves_require_a_unique_pair() {
        let bytes = b"expected release";
        let desc = format!("filename='file.jar'\n[download]\nhash-format='sha512'\nhash='{:x}'\n[update.modrinth]\nmod-id='ValidAb1'\nversion='current'\n", Sha512::digest(bytes));
        let (path, source) = provider(desc.as_bytes()).unwrap();
        assert_eq!(path, "mods/file.jar");
        assert!(source.verifies(bytes));
        assert!(!source.verifies(b"stale file"));
        let old = pack_intent::Identities::from([("mods/old.jar".into(), source.project.clone())]);
        let mut next = pack_intent::Identities::from([(path, source.project.clone())]);
        assert_eq!(moves(&old, &next).len(), 1);
        next.insert("mods/copied.jar".into(), source.project);
        assert!(moves(&old, &next).is_empty());
    }
}
