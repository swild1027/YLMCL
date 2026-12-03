//! A mod identity explains a file; it is not required to compare its bytes.
use std::collections::BTreeMap;
use ylmcl_contract::{ChecklistComparison, PlayChecklist};

#[derive(Clone, Copy)]
struct File<'a> {
    id: Option<&'a str>,
    name: Option<&'a str>,
    version: Option<&'a str>,
    hash: Option<&'a str>,
    client_only: bool,
}
impl File<'_> {
    fn edition(&self) -> String {
        let version = self.version.unwrap_or("未登记版本");
        match self.hash.and_then(|s| s.get(..10)) {
            Some(hash) => format!("{version}，指纹 {hash}"),
            None => version.to_owned(),
        }
    }

    fn label(&self) -> String {
        match (self.id, self.name) {
            (Some(id), Some(name)) => format!("{id}（{name}）"),
            (Some(id), None) => id.to_owned(),
            (None, Some(name)) => name.to_owned(),
            (None, None) => format!(
                "未命名文件（指纹 {}）",
                self.hash.and_then(|hash| hash.get(..10)).unwrap_or("未知")
            ),
        }
    }
}
fn inventory(list: &PlayChecklist) -> Vec<Option<File<'_>>> {
    list.mods
        .iter()
        .map(|m| File {
            id: Some(&m.id),
            name: m.file_name.as_deref(),
            version: m.version.as_deref(),
            hash: m.sha1.as_deref(),
            client_only: m.client_only,
        })
        .chain(list.fingerprint_only.iter().map(|f| File {
            id: None,
            name: f.file_name.as_deref(),
            version: None,
            hash: Some(&f.sha1),
            client_only: false,
        }))
        .map(Some)
        .collect()
}
fn unique<'a>(
    rows: &[Option<File<'a>>],
    key: fn(File<'a>) -> Option<&'a str>,
) -> BTreeMap<&'a str, Option<usize>> {
    let mut map = BTreeMap::new();
    for (index, record) in rows.iter().enumerate() {
        if let Some(value) = record.and_then(key) {
            map.entry(value)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(index));
        }
    }
    map
}
fn pair_by<'a>(
    left: &mut [Option<File<'a>>],
    right: &mut [Option<File<'a>>],
    key: fn(File<'a>) -> Option<&'a str>,
    result: &mut ChecklistComparison,
) {
    let available = unique(right, key);
    for (value, index) in unique(left, key) {
        let (Some(i), Some(Some(j))) = (index, available.get(value)) else {
            continue;
        };
        let l = left[i].take().unwrap();
        let r = right[*j].take().unwrap();
        let change = if l.hash.is_some() && r.hash.is_some() {
            Some("文件内容不同")
        } else if l.version.zip(r.version).is_some_and(|(a, b)| a != b) {
            Some("声明的版本不同")
        } else {
            None
        };
        if let Some(change) = change {
            let message = if l.id == r.id && l.name == r.name {
                format!(
                    "{}：{change}。你这边 {}；朋友那边 {}。",
                    l.label(),
                    l.edition(),
                    r.edition()
                )
            } else {
                format!(
                    "{change}：你这边 {}（{}）；朋友那边 {}（{}）。",
                    l.label(),
                    l.edition(),
                    r.label(),
                    r.edition()
                )
            };
            if l.client_only && r.client_only {
                result.client_only.push(message)
            } else {
                result.differences.push(message)
            }
        } else {
            result.unknown.push(format!(
                "{} 没有足够的文件指纹，不能确认是否相同。",
                l.label()
            ));
        }
    }
}
pub(super) fn compare(a: &PlayChecklist, b: &PlayChecklist, result: &mut ChecklistComparison) {
    let mut left = inventory(a);
    let mut right = inventory(b);
    // Match content first, one occurrence at a time (including renamed JARs).
    let mut hashes: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, row) in right.iter().flatten().enumerate() {
        if let Some(hash) = row.hash {
            hashes.entry(hash.to_ascii_lowercase()).or_default().push(i);
        }
    }
    for slot in &mut left {
        let Some(l) = *slot else { continue };
        let Some(j) = l
            .hash
            .and_then(|h| hashes.get_mut(&h.to_ascii_lowercase()))
            .and_then(Vec::pop)
        else {
            continue;
        };
        let r = right[j].take().unwrap();
        *slot = None;
        result.matching_files += 1;
        if l.id.is_some() && l.id == r.id {
            result.matching_mods += 1;
        }
    }
    pair_by(&mut left, &mut right, |r| r.id, result);
    pair_by(&mut left, &mut right, |r| r.name, result);
    for (rows, peer, who) in [(left, b, "你的清单"), (right, a, "朋友的清单")] {
        let peer_has_gaps = peer.unknown_files != 0 || peer.mods.iter().any(|m| m.sha1.is_none());
        for file in rows.into_iter().flatten() {
            let message = format!("只有{who}列出 {}。", file.label());
            if file.client_only {
                result
                    .client_only
                    .push(format!("{message}作者声明为客户端专用。"));
            } else if peer_has_gaps || (file.hash.is_none() && !peer.fingerprint_only.is_empty()) {
                result.unknown.push(format!(
                    "{message}对方有未核实的记录，不能断定没有这份文件。"
                ));
            } else {
                result.differences.push(message);
            }
        }
    }
}
