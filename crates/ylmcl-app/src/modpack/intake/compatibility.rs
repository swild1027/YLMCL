//! Compatibility is guidance for the player, never a write permission.
//! Only release numbers and version predicates we understand can match.
use super::{Kind, PackArchive, Value};
use ylmcl_contract::InstanceSummary;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Compatibility {
    Match,
    Unknown,
    Mismatch,
}
use Compatibility::*;

#[derive(Debug, Clone)]
pub struct Advice {
    pub compatibility: Compatibility,
    pub reason: String,
}

fn advice(compatibility: Compatibility, reason: impl Into<String>) -> Advice {
    Advice {
        compatibility,
        reason: reason.into(),
    }
}

pub(super) enum Rules {
    Mod(Vec<Loader>),
    Pack(Option<Formats>),
    Shader,
}

pub(super) struct Loader {
    name: &'static str,
    versions: Vec<String>,
    loader: Option<Vec<String>>,
    server: bool,
}

type Format = (u32, u32);
#[derive(Clone, Copy, Debug)]
pub(super) struct Formats {
    base: Option<u32>,
    legacy: Option<(u32, u32)>,
    modern: Option<(Format, Format)>,
}

impl Rules {
    pub(super) fn pack(meta: &[u8]) -> Self {
        Self::Pack(
            serde_json::from_slice::<Value>(meta)
                .ok()
                .and_then(|v| formats(&v["pack"])),
        )
    }

    pub(super) fn jar(archive: &mut PackArchive) -> Result<Self, String> {
        let mut loaders = Vec::new();
        for (file, name) in [
            ("fabric.mod.json", "Fabric"),
            ("quilt.mod.json", "Quilt"),
            ("META-INF/neoforge.mods.toml", "NeoForge"),
            ("META-INF/mods.toml", "Forge"),
        ] {
            let Some(bytes) = archive.read_optional(file, 1 << 20)? else {
                continue;
            };
            if let Some(rule) = loader_rule(name, &bytes) {
                loaders.push(rule);
            }
        }
        if loaders.is_empty() {
            for file in ["mcmod.info", "META-INF/mcmod.info"] {
                let Some(raw) = archive.read_optional(file, 1 << 20)? else {
                    continue;
                };
                if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                    if let Some(version) = v[0]["mcversion"]
                        .as_str()
                        .or_else(|| v["modList"][0]["mcversion"].as_str())
                    {
                        loaders.push(Loader {
                            name: "Forge",
                            versions: alternatives(&Value::String(version.into())),
                            loader: None,
                            server: false,
                        });
                        break;
                    }
                }
            }
        }
        Ok(Self::Mod(loaders))
    }

    pub(super) fn description(&self, kind: Kind) -> String {
        match self {
            Self::Mod(loaders) if loaders.is_empty() => {
                "未找到可识别的模组声明。只添加确认来自可信来源的 JAR。".into()
            }
            Self::Mod(loaders) => loaders
                .iter()
                .map(|l| {
                    let versions = if l.versions.is_empty() {
                        "未声明游戏版本".into()
                    } else {
                        l.versions
                            .iter()
                            .map(|v| version_hint(v))
                            .collect::<Vec<_>>()
                            .join(" 或 ")
                    };
                    format!(
                        "{} · {}{}",
                        l.name,
                        versions,
                        if l.server { " · 仅服务端" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join(" / "),
            Self::Shader => "光影包由 Iris 或 OptiFine 等组件加载，实际效果还取决于显卡。".into(),
            Self::Pack(None) => "未能读取包的适用版本。".into(),
            Self::Pack(Some(range)) => {
                let label = if kind == Kind::DataPack {
                    "数据包"
                } else {
                    "资源包"
                };
                range
                    .releases(kind)
                    .map(|versions| format!("Minecraft {versions}"))
                    .unwrap_or_else(|| {
                        format!("{label}格式 {}，未找到对应的游戏版本", range.label())
                    })
            }
        }
    }

    pub(super) fn evaluate(&self, kind: Kind, game: &InstanceSummary) -> Advice {
        let Some(version) = game.game_version() else {
            return advice(Unknown, "无法确认游戏版本");
        };
        match self {
            Self::Shader => advice(Unknown, "需在游戏中选择光影并检查效果"),
            Self::Pack(None) => advice(Unknown, "未能确认包格式"),
            Self::Pack(Some(range)) => {
                let Some(format) = release_format(version, kind) else {
                    return advice(Unknown, "未收录这个版本的包格式");
                };
                let label = format_text(format);
                match range.compatibility(kind, format) {
                    Match => advice(Match, format!("格式 {label} 匹配")),
                    Unknown => advice(Unknown, "包的版本声明不完整，无法确认是否适用"),
                    Mismatch if format.0 == 0 => {
                        advice(Mismatch, "这个版本的 Minecraft 不支持数据包")
                    }
                    Mismatch => advice(
                        Mismatch,
                        range
                            .releases(kind)
                            .map(|versions| format!("适用于 Minecraft {versions}"))
                            .unwrap_or_else(|| {
                                format!("游戏需要格式 {label}，这个包声明 {}", range.label())
                            }),
                    ),
                }
            }
            Self::Mod(loaders) if loaders.is_empty() => advice(Unknown, "无法确认模组版本和加载器"),
            Self::Mod(loaders) => {
                let loader = game
                    .components
                    .iter()
                    .find(|c| matches!(c.id.as_str(), "fabric" | "forge" | "neoforge" | "quilt"));
                let Some(installed) = loader else {
                    return advice(Mismatch, "这份游戏没有配置对应的模组加载器。");
                };
                let Some(rule) = loaders
                    .iter()
                    .find(|l| l.name.eq_ignore_ascii_case(&installed.id))
                else {
                    return advice(Mismatch, "加载器与模组声明不符");
                };
                if rule.server {
                    return advice(Mismatch, "模组声明仅用于服务端");
                }
                let game_match = constraint(version, &rule.versions);
                if game_match == Mismatch {
                    return advice(Mismatch, "当前 Minecraft 版本不在模组声明的范围内。");
                }
                if let Some(required) = &rule.loader {
                    let actual = installed.version.as_str();
                    let actual = if matches!(rule.name, "Forge" | "NeoForge") {
                        actual
                            .strip_prefix(version)
                            .and_then(|s| s.strip_prefix('-'))
                            .unwrap_or(actual)
                    } else {
                        actual
                    };
                    match constraint(actual, required) {
                        Match => {}
                        Mismatch => {
                            return advice(
                                Mismatch,
                                format!(
                                    "这份游戏使用 {} {actual}，模组要求 {}",
                                    rule.name,
                                    required
                                        .iter()
                                        .map(|v| readable_range(v))
                                        .collect::<Vec<_>>()
                                        .join(" 或 ")
                                ),
                            )
                        }
                        Unknown => {
                            return advice(Unknown, format!("需核对 {} 加载器版本", rule.name))
                        }
                    }
                }
                if game_match == Match {
                    advice(Match, format!("{} 和游戏版本匹配", rule.name))
                } else {
                    advice(Unknown, format!("{} 匹配，游戏版本待核对", rule.name))
                }
            }
        }
    }
}

fn version_hint(rule: &str) -> String {
    if rule == "*" {
        "不限游戏版本".into()
    } else {
        format!("Minecraft {}", readable_range(rule))
    }
}

fn readable_range(rule: &str) -> String {
    if let Some(lower) = rule
        .strip_prefix(">=")
        .or_else(|| rule.strip_prefix('[')?.strip_suffix(",)"))
        .map(str::trim)
        .filter(|v| release(v).is_some())
    {
        return format!("{lower} 及以上");
    }
    let mut chars = rule.split_whitespace();
    let first = chars.next().unwrap_or_default();
    if let Some((lower, upper)) = first
        .strip_prefix(">=")
        .zip(chars.next().and_then(|v| v.strip_prefix('<')))
    {
        if chars.next().is_none() && release(lower).is_some() && release(upper).is_some() {
            return format!("{lower} 及以上，低于 {upper}");
        }
    }
    if let Some((lower, upper)) = rule
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.split_once(','))
    {
        if release(lower.trim()).is_some() && release(upper.trim()).is_some() {
            return format!("{} 及以上，低于 {}", lower.trim(), upper.trim());
        }
    }
    rule.to_owned()
}

fn alternatives(v: &Value) -> Vec<String> {
    let items = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(v));
    if items.len() > 32 {
        return vec![];
    }
    items
        .iter()
        .map(|item| {
            let text = item.as_str()?.trim();
            (!text.is_empty()
                && text.len() <= 128
                && text.is_ascii()
                && !text.contains(char::is_control))
            .then(|| text.to_owned())
        })
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

// A missing loader requirement is different from a declared but unreadable one.
// An empty set for a declared constraint always requires review.
fn loader_rule(mut name: &'static str, raw: &[u8]) -> Option<Loader> {
    let mut server = false;
    let (versions, loader) = match name {
        "Fabric" => {
            let v: Value = serde_json::from_slice(raw).ok()?;
            v["id"].as_str().filter(|id| !id.trim().is_empty())?;
            server = v["environment"] == "server";
            let deps = &v["depends"];
            let valid = v["version"].as_str().is_some_and(|s| !s.trim().is_empty())
                && matches!(
                    v.get("environment").map(Value::as_str),
                    None | Some(Some("*" | "client" | "server"))
                );
            (
                if valid {
                    alternatives(&deps["minecraft"])
                } else {
                    vec![]
                },
                deps.get("fabricloader").map(alternatives),
            )
        }
        "Quilt" => {
            let v: Value = serde_json::from_slice(raw).ok()?;
            let q = &v["quilt_loader"];
            q["id"].as_str().filter(|id| !id.trim().is_empty())?;
            q["version"].as_str().filter(|id| !id.trim().is_empty())?;
            let requirement = |id: &str| {
                let mut matching = q["depends"]
                    .as_array()?
                    .iter()
                    .filter(|d| d["id"] == id && d["optional"] != true);
                let first = matching.next()?;
                Some(
                    if matching.next().is_some() || first.get("unless").is_some() {
                        vec![]
                    } else {
                        alternatives(&first["versions"])
                    },
                )
            };
            (
                requirement("minecraft").unwrap_or_default(),
                requirement("quilt_loader"),
            )
        }
        _ => {
            let v: toml::Value = toml::from_str(std::str::from_utf8(raw).ok()?).ok()?;
            v.get("mods")?.as_array()?.first()?.get("modId")?.as_str()?;
            let mut minecraft = None;
            let mut platform = None;
            for dep in v
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .into_iter()
                .flat_map(|t| t.values())
                .filter_map(toml::Value::as_array)
                .flatten()
            {
                let field = |key: &str| dep.get(key).and_then(toml::Value::as_str);
                if field("side") == Some("SERVER")
                    || field("type").is_some_and(|kind| kind != "required")
                    || dep.get("mandatory").and_then(toml::Value::as_bool) == Some(false)
                {
                    continue;
                }
                let target: &mut Option<Vec<String>> = match field("modId") {
                    Some("minecraft") => &mut minecraft,
                    Some("forge") => &mut platform,
                    Some("neoforge") => {
                        name = "NeoForge";
                        &mut platform
                    }
                    _ => continue,
                };
                // Bare Maven versions are preferences. Separate required
                // dependencies are cumulative, never alternatives.
                let range = field("versionRange").unwrap_or("").trim();
                let rule = target.get_or_insert_with(|| vec![range.to_owned()]);
                if range.len() > 128
                    || !range.is_ascii()
                    || range.contains(char::is_control)
                    || !range.starts_with(['[', '('])
                    || rule.first().is_none_or(|r| r != range)
                {
                    rule.clear();
                }
            }
            (minecraft.unwrap_or_default(), platform)
        }
    };
    Some(Loader {
        name,
        versions,
        loader,
        server,
    })
}

fn constraint(version: &str, rules: &[String]) -> Compatibility {
    rules
        .iter()
        .map(|r| check_predicate(version, r))
        .min()
        .unwrap_or(Unknown)
}

type Release = [u32; 3];
fn release(raw: &str) -> Option<Release> {
    let mut version = [0; 3];
    for (i, part) in raw.split('.').enumerate() {
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *version.get_mut(i)? = part.parse().ok()?;
    }
    Some(version)
}

fn check_predicate(version: &str, rule: &str) -> Compatibility {
    let rule = rule.trim();
    if rule == "*" || rule == version || rule.strip_prefix('=') == Some(version) {
        return Match;
    }
    let Some(current) = release(version) else {
        return Unknown;
    };
    let check = |ok| if ok { Match } else { Mismatch };
    if rule.starts_with(['[', '(']) && rule.ends_with([']', ')']) {
        let range = &rule[1..rule.len() - 1];
        if let Some((a, b)) = range.split_once(',') {
            if (a.trim().is_empty() && (rule.starts_with('[') || b.trim().is_empty()))
                || (b.trim().is_empty() && rule.ends_with(']'))
                || release(a.trim())
                    .zip(release(b.trim()))
                    .is_some_and(|(lo, hi)| lo > hi)
            {
                return Unknown;
            }
            let left = if a.trim().is_empty() {
                Some(true)
            } else {
                release(a.trim()).map(|v| current > v || current == v && rule.starts_with('['))
            };
            let right = if b.trim().is_empty() {
                Some(true)
            } else {
                release(b.trim()).map(|v| current < v || current == v && rule.ends_with(']'))
            };
            return left
                .zip(right)
                .map(|(a, b)| check(a && b))
                .unwrap_or(Unknown);
        }
        if rule.starts_with('[') && rule.ends_with(']') {
            return release(range)
                .map(|v| check(current == v))
                .unwrap_or(Unknown);
        }
        return Unknown;
    }
    if rule.is_empty() {
        return Unknown;
    }
    let mut result = Match;
    for predicate in rule.split_whitespace() {
        let raw = predicate.trim_start_matches(['<', '>', '=', '~', '^']);
        let op = &predicate[..predicate.len() - raw.len()];
        if let Some((prefix, "x" | "X" | "*")) = raw.rsplit_once('.') {
            if !matches!(op, "" | "=") {
                return Unknown;
            }
            let count = prefix.split('.').count();
            let Some(v) = release(prefix) else {
                return Unknown;
            };
            if count >= 3 {
                return Unknown;
            }
            result = result.max(check(current[..count] == v[..count]));
            continue;
        }
        let Some(v) = release(raw) else {
            return Unknown;
        };
        result = result.max(check(match op {
            ">=" => current >= v,
            ">" => current > v,
            "<=" => current <= v,
            "<" => current < v,
            "" | "=" => current == v,
            "~" => current >= v && current[..2] == v[..2],
            "^" => current >= v && current[0] == v[0],
            _ => return Unknown,
        }));
    }
    result
}

fn number(v: &Value) -> Option<u32> {
    v.as_u64()
        .and_then(|n| i32::try_from(n).ok())
        .map(|n| n as u32)
}
fn bound(v: &Value, upper: bool) -> Option<Format> {
    let minor = if upper { i32::MAX as u32 } else { 0 };
    match v.as_array().map(Vec::as_slice) {
        Some([a, b]) => Some((number(a)?, number(b)?)),
        Some([a]) => Some((number(a)?, minor)),
        Some(_) => None,
        None => Some((number(v)?, minor)),
    }
}
fn formats(pack: &Value) -> Option<Formats> {
    let base = match pack.get("pack_format") {
        Some(v) => Some(number(v).filter(|n| *n > 0)?),
        None => None,
    };
    let legacy = if let Some(range) = pack.get("supported_formats") {
        let (lo, hi) = match range.as_array().map(Vec::as_slice) {
            Some([a, b]) => (number(a)?, number(b)?),
            None if range.is_object() => (
                number(&range["min_inclusive"])?,
                number(&range["max_inclusive"])?,
            ),
            None => (number(range)?, number(range)?),
            _ => return None,
        };
        if lo == 0 || !(lo..=hi).contains(&base?) {
            return None;
        }
        Some((lo, hi))
    } else {
        None
    };
    let modern = if pack.get("min_format").is_some() || pack.get("max_format").is_some() {
        let lo = bound(&pack["min_format"], false)?;
        let hi = bound(&pack["max_format"], true)?;
        if lo.0 == 0 || lo > hi {
            return None;
        }
        Some((lo, hi))
    } else {
        None
    };
    (base.is_some() || modern.is_some()).then_some(Formats {
        base,
        legacy,
        modern,
    })
}

fn format_text((major, minor): Format) -> String {
    if minor == 0 || minor == i32::MAX as u32 {
        major.to_string()
    } else {
        format!("{major}.{minor}")
    }
}

impl Formats {
    // Read only the fields supported by the target release. The same file can
    // contain metadata for older readers and a distinct major/minor range.
    fn compatibility(self, kind: Kind, format: Format) -> Compatibility {
        let first_modern = if kind == Kind::DataPack { 82 } else { 65 };
        let major = format.0;
        if major == 0 {
            return Mismatch;
        }
        let matches = if major >= first_modern {
            let Some((lo, hi)) = self.modern else {
                return if self.base.is_some_and(|b| b >= first_modern)
                    || self.legacy.is_some_and(|(_, max)| max >= first_modern)
                {
                    Unknown
                } else {
                    Mismatch
                };
            };
            if (lo.0 < first_modern) != self.legacy.is_some() {
                return Unknown;
            }
            (lo..=hi).contains(&format)
        } else if let Some((lo, hi)) = self.legacy.filter(|_| major >= 18) {
            (lo..=hi).contains(&major)
        } else {
            self.base == Some(major)
        };
        if matches {
            Match
        } else {
            Mismatch
        }
    }

    fn label(self) -> String {
        let (min, max) = self.modern.unwrap_or_else(|| {
            let b = self.base.unwrap_or_default();
            let (lo, hi) = self.legacy.unwrap_or((b, b));
            ((lo, 0), (hi, 0))
        });
        let (a, b) = (format_text(min), format_text(max));
        if a == b {
            a
        } else {
            format!("{a} 至 {b}")
        }
    }

    fn releases(self, kind: Kind) -> Option<String> {
        let mut spans = Vec::new();
        let mut start = None;
        let mut end = "";
        for (ids, f) in release_groups(kind).chain([(&[][..], (0, 0))]) {
            if self.compatibility(kind, f) == Match {
                start.get_or_insert(ids[0]);
                end = ids[ids.len() - 1];
            } else if let Some(first) = start.take() {
                spans.push(if first == end {
                    first.to_owned()
                } else {
                    format!("{first} 至 {end}")
                });
            }
        }
        (!spans.is_empty()).then(|| spans.join("、"))
    }
}

fn release_format(version: &str, kind: Kind) -> Option<Format> {
    release_groups(kind).find_map(|(ids, format)| ids.contains(&version).then_some(format))
}

fn release_groups(
    kind: Kind,
) -> impl DoubleEndedIterator<Item = (&'static [&'static str], Format)> {
    RELEASES.iter().map(move |(names, resource, data)| {
        (
            *names,
            if kind == Kind::DataPack {
                *data
            } else {
                *resource
            },
        )
    })
}

// Exact release IDs only. Unknown snapshots and future builds stay unclassified.
// Source and update boundaries are documented in docs/GPUI-INSTANCE-DETAIL.md.
const RELEASES: &[(&[&str], Format, Format)] = &[
    (
        &[
            "1.6.1", "1.6.2", "1.6.4", "1.7.2", "1.7.3", "1.7.4", "1.7.5", "1.7.6", "1.7.7",
            "1.7.8", "1.7.9", "1.7.10", "1.8", "1.8.1", "1.8.2", "1.8.3", "1.8.4", "1.8.5",
            "1.8.6", "1.8.7", "1.8.8", "1.8.9",
        ],
        (1, 0),
        (0, 0),
    ),
    (
        &[
            "1.9", "1.9.1", "1.9.2", "1.9.3", "1.9.4", "1.10", "1.10.1", "1.10.2",
        ],
        (2, 0),
        (0, 0),
    ),
    (
        &["1.11", "1.11.1", "1.11.2", "1.12", "1.12.1", "1.12.2"],
        (3, 0),
        (0, 0),
    ),
    (
        &[
            "1.13", "1.13.1", "1.13.2", "1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4",
        ],
        (4, 0),
        (4, 0),
    ),
    (
        &["1.15", "1.15.1", "1.15.2", "1.16", "1.16.1"],
        (5, 0),
        (5, 0),
    ),
    (&["1.16.2", "1.16.3", "1.16.4", "1.16.5"], (6, 0), (6, 0)),
    (&["1.17", "1.17.1"], (7, 0), (7, 0)),
    (&["1.18", "1.18.1"], (8, 0), (8, 0)),
    (&["1.18.2"], (8, 0), (9, 0)),
    (&["1.19", "1.19.1", "1.19.2"], (9, 0), (10, 0)),
    (&["1.19.3"], (12, 0), (10, 0)),
    (&["1.19.4"], (13, 0), (12, 0)),
    (&["1.20", "1.20.1"], (15, 0), (15, 0)),
    (&["1.20.2"], (18, 0), (18, 0)),
    (&["1.20.3", "1.20.4"], (22, 0), (26, 0)),
    (&["1.20.5", "1.20.6"], (32, 0), (41, 0)),
    (&["1.21", "1.21.1"], (34, 0), (48, 0)),
    (&["1.21.2", "1.21.3"], (42, 0), (57, 0)),
    (&["1.21.4"], (46, 0), (61, 0)),
    (&["1.21.5"], (55, 0), (71, 0)),
    (&["1.21.6"], (63, 0), (80, 0)),
    (&["1.21.7", "1.21.8"], (64, 0), (81, 0)),
    (&["1.21.9", "1.21.10"], (69, 0), (88, 0)),
    (&["1.21.11"], (75, 0), (94, 1)),
    (&["26.1", "26.1.1", "26.1.2"], (84, 0), (101, 1)),
    (&["26.2"], (88, 0), (107, 1)),
    (&["26.3"], (97, 1), (121, 0)),
    (&["26.4", "26.4.1"], (104, 0), (129, 0)),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strict_ranges_do_not_turn_an_unknown_format_or_snapshot_into_a_match() {
        for (game, rule, expected) in [
            ("1.20.1", ">=1.20 <1.21", Match),
            ("1.21", "[1.20.1,1.21)", Mismatch),
            ("1.21.10", ">1.21.9", Match),
            ("1.21.3", "1.21.x", Match),
            ("1.19.2", "1.20.*", Mismatch),
            ("1.20.1", "[1.20.1]", Match),
            ("1.21", "(,1.21]", Match),
            ("1.21", "[1.21.1,)", Mismatch),
            ("26w14a", "26w14a", Match),
            ("26w14a", ">=1.15", Unknown),
            ("1.21.1", "^1.21.0", Match),
            ("1.21.1", "~1.20.1", Mismatch),
            ("1.21.1", "requires 1.20", Unknown),
            ("1.20.1", "", Unknown),
            ("1.21.1", "1.21.x.x", Unknown),
            ("1.21.1", "1.21.1.2", Unknown),
            ("1.21.1", "(,)", Unknown),
            ("1.21.1", "[1.21.1,]", Unknown),
            ("1.21.1", "[1.21.2,1.20)", Unknown),
        ] {
            assert_eq!(check_predicate(game, rule), expected, "{game} {rule}");
        }
        assert_eq!(release_format("1.21.1", Kind::DataPack), Some((48, 0)));
        assert_eq!(release_format("1.21.1", Kind::ResourcePack), Some((34, 0)));
        assert_eq!(release_format("1.21.99", Kind::ResourcePack), None);
        assert_eq!(release_format("1.6.3", Kind::ResourcePack), None);
        assert_eq!(release_format("1.7.10", Kind::ResourcePack), Some((1, 0)));
        assert_eq!(release_format("1.10.2", Kind::ResourcePack), Some((2, 0)));
        assert_eq!(readable_range(">=0.19"), "0.19 及以上");
        assert_eq!(readable_range("[47.2,)"), "47.2 及以上");
        assert_eq!(release_format("26.3", Kind::ResourcePack), Some((97, 1)));
        assert_eq!(release_format("26.4", Kind::DataPack), Some((129, 0)));
    }

    #[test]
    fn pack_ranges_honor_major_and_minor_inclusive_bounds() {
        let modern = formats(&json!({"min_format":[94,1], "max_format":[101]})).unwrap();
        let resource = Kind::ResourcePack;
        assert_eq!(modern.compatibility(resource, (94, 0)), Mismatch);
        assert_eq!(modern.compatibility(resource, (94, 1)), Match);
        assert_eq!(modern.compatibility(resource, (101, 10)), Match);
        assert_eq!(modern.compatibility(resource, (102, 0)), Mismatch);
        let exact = formats(&json!({"min_format":94, "max_format":[94,0]})).unwrap();
        assert_eq!(exact.compatibility(resource, (94, 1)), Mismatch);
        for old in [
            json!([32, 34]),
            json!({"min_inclusive":32,"max_inclusive":34}),
        ] {
            let range = formats(&json!({"pack_format":34,"supported_formats":old})).unwrap();
            assert_eq!(
                range.releases(Kind::ResourcePack).unwrap(),
                "1.20.5 至 1.21.1"
            );
        }
        for invalid in [
            json!({"supported_formats":[15,18]}),
            json!({"pack_format":12,"supported_formats":[15,18]}),
            json!({"min_format":1}),
            json!({"pack_format":0}),
            json!({"min_format":[100,2],"max_format":[100,1]}),
            json!({"pack_format":-1}),
        ] {
            assert!(formats(&invalid).is_none());
        }
    }

    #[test]
    fn pack_readers_differ_by_release_and_by_resource_kind() {
        let r = Kind::ResourcePack;
        let d = Kind::DataPack;
        let old = formats(&json!({"pack_format":9,"supported_formats":[9,22]})).unwrap();
        assert_eq!(old.compatibility(r, (15, 0)), Mismatch);
        assert_eq!(old.compatibility(r, (18, 0)), Match);
        assert_eq!(old.releases(r).unwrap(), "1.19 至 1.19.2、1.20.2 至 1.20.4");
        assert_eq!(old.compatibility(d, (0, 0)), Mismatch);
        let old_only = formats(&json!({"pack_format":69})).unwrap();
        assert_eq!(old_only.compatibility(r, (69, 0)), Unknown);
        assert_eq!(old_only.compatibility(d, (69, 0)), Match);
        let mixed = formats(
            &json!({"pack_format":64,"supported_formats":[64,64],"min_format":64,"max_format":82}),
        )
        .unwrap();
        assert_eq!(mixed.compatibility(r, (65, 1)), Match);
        assert_eq!(mixed.compatibility(d, (82, 0)), Match);
        let modern = formats(&json!({"min_format":65,"max_format":90})).unwrap();
        assert_eq!(modern.compatibility(r, (66, 0)), Match);
        assert_eq!(modern.compatibility(d, (82, 0)), Unknown);
        let invalid = formats(
            &json!({"min_format":65,"max_format":90,"pack_format":66,"supported_formats":66}),
        )
        .unwrap();
        assert_eq!(invalid.compatibility(r, (66, 0)), Unknown);
    }
}
