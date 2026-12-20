//! Read-only projection of an installation receipt. The caller authorizes
//! the owner and index path. The download manager verifies each actual donor
//! against the independently requested hash and size.
use serde::{
    de::{self, DeserializeSeed, MapAccess, Visitor},
    Deserialize,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::Read,
    path::{Path, PathBuf},
};
use ylmcl_storage::FileHash;

type Hints = Vec<(FileHash, PathBuf)>;
#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Field {
    Owner,
    Members,
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
#[serde(transparent)]
struct Key<'a>(#[serde(borrow)] Cow<'a, str>);
#[derive(Deserialize)]
struct Member<'a> {
    #[serde(borrow)]
    sha1: Cow<'a, str>,
    verified_upstream: Option<FileHash>,
}

struct Receipt<'a> {
    owner: &'a str,
    wanted: &'a BTreeSet<FileHash>,
}
impl<'de> Visitor<'de> for Receipt<'_> {
    type Value = Hints;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a material receipt")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Hints, M::Error> {
        let mut owner = None;
        let mut hints = None;
        while let Some(key) = map.next_key::<Field>()? {
            match key {
                Field::Owner if owner.is_none() => owner = Some(map.next_value::<String>()?),
                Field::Members if hints.is_none() => {
                    hints = Some(map.next_value_seed(Members(self.wanted))?)
                }
                Field::Other => {
                    map.next_value::<de::IgnoredAny>()?;
                }
                _ => return Err(de::Error::custom("duplicate receipt field")),
            }
        }
        if owner.as_deref() != Some(self.owner) {
            return Err(de::Error::custom("receipt owner mismatch"));
        }
        hints.ok_or_else(|| de::Error::missing_field("members"))
    }
}
struct Members<'a>(&'a BTreeSet<FileHash>);
impl<'de> DeserializeSeed<'de> for Members<'_> {
    type Value = Hints;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Hints, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de> Visitor<'de> for Members<'_> {
    type Value = Hints;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("pack member map")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Hints, M::Error> {
        // Keep exactly the old sorted, last-record-wins behaviour, including
        // duplicate paths whose final digest is *not* wanted. Validate the
        // member shape even for ignored paths. Borrow unescaped JSON keys.
        let mut hits = BTreeMap::new();
        while let Some((Key(path), m)) = map.next_entry::<Key, Member>()? {
            if !ylmcl_core::pack_repair::eligible(&path) {
                continue;
            }
            let sha = FileHash::sha1(m.sha1.into_owned());
            let other = m.verified_upstream.filter(|h| self.0.contains(h));
            let first = self.0.contains(&sha).then_some(sha);
            if first.is_some() || other.is_some() {
                hits.insert(path, (first, other));
            } else {
                hits.remove(path.as_ref());
            }
        }
        let mut out = Vec::with_capacity(hits.len());
        for (path, (first, other)) in hits {
            for h in first.into_iter().chain(other) {
                out.push((h, PathBuf::from(path.as_ref())));
            }
        }
        Ok(out)
    }
}
pub fn donor_hints(index: &Path, owner: &str, wanted: &BTreeSet<FileHash>) -> Hints {
    const LIMIT: usize = 16 * 1024 * 1024;
    if wanted.is_empty() {
        return Vec::new();
    }
    let read = || {
        let file = std::fs::File::open(index).ok()?;
        let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if size > LIMIT {
            return None;
        }
        // Room for the EOF probe, without growing a full buffer to 2x.
        let mut data = Vec::with_capacity(size + 1);
        file.take(LIMIT as u64 + 1).read_to_end(&mut data).ok()?;
        if data.len() > LIMIT {
            return None;
        }
        let mut decoder = serde_json::Deserializer::from_slice(&data);
        let hints =
            serde::Deserializer::deserialize_map(&mut decoder, Receipt { owner, wanted }).ok()?;
        decoder.end().ok()?;
        Some(hints)
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_rejects_incomplete_or_mismatched_receipts_and_preserves_order() {
        let tmp = tempfile::tempdir().unwrap();
        let index = tmp.path().join("index.json");
        let wanted = [FileHash::sha1("hit")].into_iter().collect();
        let run = |text: &str| {
            std::fs::write(&index, text).unwrap();
            donor_hints(&index, "my", &wanted)
        };
        let json = r#"{"members":{"mods/b.jar":{"sha1":"hit"},"mods/a.jar":{"sha1":"hit"},"mods/b.jar":{"sha1":"miss"},"mods/\u0063.jar":{"sha1":"hit"},"../x.jar":{"sha1":"hit"},"config/x.txt":{"sha1":"hit"}},"owner":"my","more":[{"a":1}]}"#;
        assert_eq!(
            run(json),
            vec![
                (FileHash::sha1("hit"), "mods/a.jar".into()),
                (FileHash::sha1("hit"), "mods/c.jar".into())
            ]
        );
        for bad in [
            json.replace("my", "else"),
            json.replace("miss", "hit")
                .replace(r#""sha1":"hit""#, r#""sha1":42"#),
            format!("{json}x"),
            json.replace(r#""my""#, r#""my","owner":"my""#),
            json[..json.len() - 1].into(),
        ] {
            assert!(run(&bad).is_empty());
        }
    }
}
