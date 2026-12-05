use super::{Choice, ComponentCatalogEntry};
pub(super) fn loader_icon(ix: usize) -> &'static [u8] {
    match ix {
        0 => include_bytes!("../../../frontend/src/assets/covers/Fabric.png"),
        1 => include_bytes!("../../../frontend/src/assets/covers/Anvil.png"),
        _ => include_bytes!("../../../frontend/src/assets/covers/NeoForge.png"),
    }
}
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let i = a.iter().take_while(|c| c.is_ascii_digit()).count();
            let j = b.iter().take_while(|c| c.is_ascii_digit()).count();
            let x = &a[..i];
            let y = &b[..j];
            let x = &x[x.iter().take_while(|&&c| c == b'0').count()..];
            let y = &y[y.iter().take_while(|&&c| c == b'0').count()..];
            let cmp = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = &a[i..];
            b = &b[j..];
        } else {
            let cmp = a[0].to_ascii_lowercase().cmp(&b[0].to_ascii_lowercase());
            if cmp != Ordering::Equal {
                return cmp;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}
pub(super) fn releases(entry: &ComponentCatalogEntry) -> Vec<Choice> {
    use std::collections::HashMap;
    let facts: HashMap<_, _> = entry
        .version_details
        .iter()
        .map(|v| (v.version.as_str(), v))
        .collect();
    let mut versions: Vec<_> = entry.versions.iter().collect();
    versions.sort_by(|a, b| {
        natural(b.split('-').next().unwrap(), a.split('-').next().unwrap())
            .then_with(|| a.contains('-').cmp(&b.contains('-')))
            .then_with(|| natural(b, a))
    });
    versions
        .into_iter()
        .map(|v| {
            let f = facts.get(v.as_str());
            let date = f
                .and_then(|f| f.published_at.as_deref())
                .and_then(|s| s.get(..10))
                .unwrap_or("日期未提供");
            let kind = match f.and_then(|f| f.release_channel.as_deref()) {
                Some("release" | "stable") => "正式版",
                Some("beta") => "Beta",
                Some("alpha") => "Alpha",
                Some(other) => other,
                None => "未注明渠道",
            };
            Choice::new(v, v, format!("{date}　{kind}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_order_uses_numeric_components_and_only_source_facts() {
        let entry:ComponentCatalogEntry=serde_json::from_value(serde_json::json!({
            "id":"forge","display_name":"Forge","source_id":"test","game_version":"1.21.1",
            "versions":["47.1","47.10-beta.2","47.10","47.2"],"version_details":[{"version":"47.10","published_at":"2024-08-08T12:00:00Z","release_channel":"stable"}],
            "availability":"compatibility_unknown","installable":true
        })).unwrap();
        let choices = releases(&entry);
        assert_eq!(
            choices.iter().map(|v| v.value.as_str()).collect::<Vec<_>>(),
            ["47.10", "47.10-beta.2", "47.2", "47.1"]
        );
        assert_eq!(choices[0].detail, "2024-08-08　正式版");
        assert_eq!(choices[1].detail, "日期未提供　未注明渠道");
    }
}
