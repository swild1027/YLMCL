//! Read-only evidence from the *edition archive*, not the mutable game folder.
use super::pack_intent;
use sha2::{Digest, Sha256, Sha512};
use std::{
    collections::BTreeMap,
    io::{Read, Seek},
};
use ylmcl_contract::PackMemberTransition;
use ylmcl_core::SafeRelativePath;
use ylmcl_orchestrator::zip::MemberReader;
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
    fn verifies(&self, input: &mut dyn MemberReader, sha1: Option<&str>) -> bool {
        fn digest<H: Digest + std::io::Write>(input: &mut dyn MemberReader) -> Option<String> {
            let mut hash = H::new();
            std::io::copy(input, &mut hash).ok()?;
            Some(hex::encode(hash.finalize()))
        }
        match self.format.as_str() {
            "sha1" => sha1.map_or_else(
                || digest::<sha1::Sha1>(input).as_deref() == Some(&self.hash),
                |hash| hash == self.hash,
            ),
            "sha256" => digest::<Sha256>(input).as_deref() == Some(&self.hash),
            "sha512" => digest::<Sha512>(input).as_deref() == Some(&self.hash),
            _ => false,
        }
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

fn read_legacy(input: impl Read + Seek) -> Option<String> {
    let mut jar = zip::ZipArchive::new(input).ok()?;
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

/// Decide the evidence budget in logical-path order, not ZIP order. Only
/// descriptors are read up front. Jar bytes come from the hash/extract pass.
#[derive(Default)]
pub(super) struct PrismEvidence {
    jars: BTreeMap<String, (String, u64, Option<Descriptor>)>,
    pub identities: pack_intent::Identities,
}

pub(super) fn prism(
    archive: &mut PackArchive,
    members: &BTreeMap<String, String>,
    cancelled: impl Fn() -> bool,
) -> PrismEvidence {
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
    let mut evidence = PrismEvidence::default();
    for (path, entry) in jars.take(MAX_JARS) {
        if budget == 0 || cancelled() {
            break;
        }
        let Some(size) = archive.member_size(entry) else {
            continue;
        };
        if size > MAX_JAR.min(budget) as u64 {
            continue;
        }
        budget -= size as usize;
        let descriptor = match descriptors.remove(path) {
            Some(None) => continue,
            other => other.flatten(),
        };
        evidence
            .jars
            .insert(entry.clone(), (path.clone(), size, descriptor));
    }
    evidence
}

impl ylmcl_orchestrator::zip::MemberInspector for PrismEvidence {
    fn wants(&self, name: &str, size: u64) -> bool {
        self.jars
            .get(name)
            .is_some_and(|(_, expected, _)| *expected == size)
    }

    fn inspect(&mut self, name: &str, input: &mut dyn MemberReader, sha1: Option<&str>) {
        let Some((path, _, descriptor)) = self.jars.remove(name) else {
            return;
        };
        let id = match descriptor {
            Some(d) => d.verifies(input, sha1).then_some(d.project),
            None => read_legacy(input),
        };
        if let Some(id) = id {
            self.identities.insert(path, id);
        }
    }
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
    use std::io::{Cursor, Write};

    fn legacy(bytes: &[u8]) -> Option<String> {
        read_legacy(Cursor::new(bytes))
    }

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
    fn preview_and_extraction_share_the_same_member_identity_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("prism.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let old = forge_jar(r#"[{"modid":"legacy","url":"https://github.com/Test/Old"}]"#);
        let modern = forge_jar(r#"[{"modid":"other","url":"https://github.com/Test/Modern"}]"#);
        let mut members = BTreeMap::new();
        // Put descriptors last and use a nontrivial archive prefix.
        for (name, data) in [
            ("mods/old.jar", old.clone()),
            ("mods/modern.jar", modern.clone()),
            ("mods/bad.jar", old.clone()),
            ("mods/.index/bad.pw.toml", b"filename='bad.jar'\n[download]\nhash-format='sha1'\nhash='wrong'\n[update.curseforge]\nproject-id=12\nfile-id=2".to_vec()),
            ("mods/.index/new.pw.toml", format!("filename='modern.jar'\n[download]\nhash-format='sha512'\nhash='{:x}'\n[update.modrinth]\nmod-id='ValidAb1'\nversion='current'",Sha512::digest(&modern)).into_bytes()),
        ] {
            let key=format!("root/.minecraft/{name}");
            zip.start_file(&key,zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&data).unwrap();
            members.insert(name.to_owned(),key);
        }
        zip.finish().unwrap();
        let mut pack = PackArchive::open(&path).unwrap();
        let mut preview = prism(&mut pack, &members, || false);
        let wanted = members.values().cloned().collect();
        let hashes = pack
            .sha1_entries_inspected(&wanted, Some(&mut preview))
            .unwrap();
        let mut actual = prism(&mut pack, &members, || false);
        let mut remaining = ylmcl_orchestrator::zip::MAX_UNPACKED_BYTES;
        let proof = pack
            .extract_inspected(
                std::path::Path::new("root/.minecraft"),
                tmp.path(),
                &[],
                &[],
                &mut remaining,
                &wanted,
                Some(&mut actual),
                &|| Ok(()),
            )
            .unwrap();
        assert_eq!(actual.identities, preview.identities);
        assert_eq!(actual.identities.len(), 2);
        assert_eq!(actual.identities["mods/old.jar"], legacy(&old).unwrap());
        assert_eq!(actual.identities["mods/modern.jar"], "modrinth:ValidAb1");
        assert!(actual.jars.is_empty() && preview.jars.is_empty());
        assert!(hashes.iter().all(|(name, hash)| proof[name].sha1 == *hash));
    }

    #[test]
    fn provider_claims_must_match_bytes_and_moves_require_a_unique_pair() {
        let bytes = b"expected release";
        let desc = format!("filename='file.jar'\n[download]\nhash-format='sha512'\nhash='{:x}'\n[update.modrinth]\nmod-id='ValidAb1'\nversion='current'\n", Sha512::digest(bytes));
        let (path, source) = provider(desc.as_bytes()).unwrap();
        assert_eq!(path, "mods/file.jar");
        assert!(source.verifies(&mut Cursor::new(bytes), None));
        assert!(!source.verifies(&mut Cursor::new(b"stale file"), None));
        let old = pack_intent::Identities::from([("mods/old.jar".into(), source.project.clone())]);
        let mut next = pack_intent::Identities::from([(path, source.project.clone())]);
        assert_eq!(moves(&old, &next).len(), 1);
        next.insert("mods/copied.jar".into(), source.project);
        assert!(moves(&old, &next).is_empty());
    }
}
