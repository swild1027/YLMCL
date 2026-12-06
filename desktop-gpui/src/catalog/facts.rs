//! Presentation vocabulary shared with the WebView; never use tags or art
//! to infer installation compatibility or substitute for a provider's manifest.
use std::{collections::HashMap, sync::LazyLock};
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Facts {
    special_versions: Vec<String>,
    category_labels: HashMap<String, String>,
}
static FACTS: LazyLock<Facts> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../frontend/src/lib/catalogFacts.json"))
        .expect("valid product catalog vocabulary")
});
pub(super) fn special(id: &str) -> bool {
    FACTS.special_versions.iter().any(|v| v == id)
}
pub(crate) fn tags(raw: &[String]) -> Vec<String> {
    let mut tags = Vec::new();
    for s in raw {
        let key = s.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        let label = FACTS.category_labels.get(&key).cloned().unwrap_or_else(|| {
            let resolution = key.trim_start_matches('x').trim_end_matches('x');
            if !resolution.is_empty() && resolution.bytes().all(|c| c.is_ascii_digit()) {
                format!("{resolution}x")
            } else {
                key.replace(['-', '_'], " ")
            }
        });
        if !tags.contains(&label) {
            tags.push(label)
        }
    }
    tags
}
pub(crate) fn count(n: Option<u64>) -> String {
    match n {
        None => "—".into(),
        Some(v) if v >= 100_000_000 => format!("{:.1}亿", v as f64 / 100_000_000.),
        Some(v) if v >= 10000 => format!("{:.1}万", v as f64 / 10000.),
        Some(v) => v.to_string(),
    }
}
