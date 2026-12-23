//! Parse only known key slots. Keep ranges into the original UTF-8 document:
//! writing a key must not reserialize an unrelated setting (or even a number).
use super::File;
use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, fmt, ops::Range};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
pub(super) struct Action(pub File, pub String, pub String);

pub(super) struct Slot {
    pub range: Range<usize>,
    pub value: String,
    pub rules: Option<serde_json::Value>,
}
pub(super) type Slots = BTreeMap<Action, Slot>;

struct Object<'a>(BTreeMap<String, &'a RawValue>);
impl<'de> Deserialize<'de> for Object<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Object<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = a.next_entry::<String, &'de RawValue>()? {
                    if out.insert(k, v).is_some() {
                        return Err(de::Error::custom("重复的配置项"));
                    }
                }
                Ok(Object(out))
            }
        }
        d.deserialize_map(Fields)
    }
}
fn object(raw: &str) -> Result<Object<'_>, String> {
    serde_json::from_str(raw).map_err(|_| "配置格式不支持或含有重复项".into())
}
fn groups(file: File) -> &'static [&'static str] {
    match file {
        File::Litematica | File::ItemScroller => &["Hotkeys"],
        File::Tweakeroo => &["GenericHotkeys", "TweakHotkeys", "DisableHotkeys"],
        File::MiniHud => &[
            "GenericHotkeys",
            "InfoHotkeys",
            "RendererHotkeys",
            "StructureHotkeys",
        ],
        _ => &[],
    }
}

fn plain_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 192
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-:/".contains(c))
}

pub(super) fn read(file: File, input: &str) -> Result<Slots, String> {
    let mut out = Slots::new();
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    if file == File::Options {
        for line in text.lines() {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            if !name.starts_with("key_") || !plain_id(name) {
                continue;
            }
            let start = value.as_ptr() as usize - input.as_ptr() as usize;
            let key = Action(file, String::new(), name.into());
            let slot = Slot {
                range: start..start + value.len(),
                value: value.into(),
                rules: None,
            };
            if out.insert(key, slot).is_some() {
                return Err("按键名称重复".into());
            }
        }
        return Ok(out);
    }
    for (group, section) in object(text)?.0 {
        let direct = groups(file).contains(&group.as_str());
        if !direct
            && !matches!(
                group.as_str(),
                "Generic" | "Visuals" | "Fixes" | "Toggles" | "InfoOverlays" | "Debug"
            )
        {
            continue;
        }
        for (id, entry) in object(section.get())?.0 {
            if !plain_id(&id) {
                continue;
            }
            let raw = entry.get();
            let mut rules = None;
            let direct =
                direct || (file == File::Malilib && group == "Generic" && id == "openGuiConfigs");
            let token = if raw.starts_with('"') && direct {
                raw
            } else if raw.starts_with('{') {
                let fields = object(raw)?;
                let key = if direct {
                    fields
                } else {
                    let Some(inner) = fields.0.get("hotkey") else {
                        continue;
                    };
                    if !fields
                        .0
                        .get("enabled")
                        .is_some_and(|v| matches!(v.get(), "true" | "false"))
                    {
                        continue;
                    }
                    object(inner.get())?
                };
                let Some(keys) = key.0.get("keys") else {
                    continue;
                };
                if let Some(settings) = key.0.get("settings") {
                    object(settings.get())?;
                    rules =
                        Some(serde_json::from_str(settings.get()).map_err(|_| "触发规则格式无效")?);
                }
                keys.get()
            } else {
                continue;
            };
            let value: String = serde_json::from_str(token).map_err(|_| "按键内容格式无效")?;
            let start = token.as_ptr() as usize - input.as_ptr() as usize;
            out.insert(
                Action(file, group.clone(), id),
                Slot {
                    range: start..start + token.len(),
                    value,
                    rules,
                },
            );
        }
    }
    Ok(out)
}

pub(super) fn encode(file: File, value: &str) -> String {
    if file == File::Options {
        value.into()
    } else {
        serde_json::to_string(value).expect("string value")
    }
}

pub(super) fn patch(input: &str, mut edits: Vec<(Range<usize>, String)>) -> Result<String, String> {
    edits.sort_unstable_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for (range, token) in edits {
        out.push_str(input.get(last..range.start).ok_or("按键位置重叠")?);
        out.push_str(&token);
        last = range.end;
    }
    out.push_str(input.get(last..).ok_or("按键位置已改变")?);
    Ok(out)
}
