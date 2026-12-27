//! Project the two existing AppService read paths into text-only notices.
use super::store::{AnnouncementMode, Settings};
use chrono::DateTime;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use ylmcl_app::{AppService, ProductVersion};
use ylmcl_contract::VersionSummary;

pub(super) const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    Release,
    Snapshot,
    Launcher,
    Announcement,
}

impl Kind {
    pub fn publisher(self) -> bool {
        matches!(self, Self::Launcher | Self::Announcement)
    }
}

#[derive(Debug)]
pub(super) struct Item {
    pub kind: Kind,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub important: bool,
    pub actionable: bool,
}

#[derive(Default)]
pub(super) struct Report {
    pub items: Vec<Item>,
    pub errors: Vec<String>,
}

pub(super) async fn check(service: &AppService, settings: &Settings) -> Report {
    let game = async {
        if settings.releases || settings.snapshots {
            service
                .list_versions()
                .await
                .map(|list| game_items(settings, list.versions))
                .map_err(|e| format!("Minecraft 版本清单未能读取：{}", e.message))
        } else {
            Ok(Vec::new())
        }
    };
    let issuer = async {
        if !settings.publisher_enabled() {
            return Report::default();
        }
        if settings.feed.is_empty() {
            return Report {
                errors: vec!["未配置发行者通知源，未检查启动器版本或公告。".into()],
                ..Default::default()
            };
        }
        match service.read_workspace_feed(&settings.feed).await {
            Ok(value) => publisher_items(settings, value),
            Err(e) => Report {
                errors: vec![format!("发行者通知源未能读取：{}", e.message)],
                ..Default::default()
            },
        }
    };
    let (game, mut publisher) = tokio::join!(game, issuer);
    match game {
        Ok(mut items) => {
            for (enabled, kind, label) in [
                (settings.releases, Kind::Release, "Minecraft 正式版"),
                (settings.snapshots, Kind::Snapshot, "Minecraft 快照"),
            ] {
                if enabled && !items.iter().any(|item| item.kind == kind) {
                    publisher
                        .errors
                        .push(format!("版本清单里没有可确认发布时间的{label}。"));
                }
            }
            items.append(&mut publisher.items);
            publisher.items = items;
        }
        Err(e) => publisher.errors.insert(0, e),
    }
    publisher
}

fn game_items(settings: &Settings, versions: Vec<VersionSummary>) -> Vec<Item> {
    let mut latest = [None, None];
    for version in versions {
        let slot = match version.kind.as_str() {
            "release" if settings.releases => 0,
            "snapshot" if settings.snapshots => 1,
            _ => continue,
        };
        let date = DateTime::parse_from_rfc3339(&version.released)
            .map(|v| v.timestamp())
            .or_else(|_| {
                chrono::NaiveDate::parse_from_str(&version.released, "%Y-%m-%d")
                    .map(|v| v.and_time(chrono::NaiveTime::MIN).and_utc().timestamp())
            });
        let Ok(date) = date else { continue };
        if latest[slot]
            .as_ref()
            .is_none_or(|(previous, _)| date > *previous)
        {
            latest[slot] = Some((date, version));
        }
    }
    latest
        .into_iter()
        .zip([
            (Kind::Release, "Minecraft 正式版"),
            (Kind::Snapshot, "Minecraft 快照"),
        ])
        .filter_map(|(result, (kind, label))| {
            let (_, latest) = result?;
            let local = DateTime::parse_from_rfc3339(&latest.released).map_or_else(
                |_| latest.released.clone(),
                |date| {
                    date.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                },
            );
            Some(Item {
                kind,
                id: latest.id.clone(),
                title: format!("{label} · {}", latest.id),
                detail: format!("发布时间 · {local}"),
                actionable: true,
                important: false,
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Announcement {
    id: String,
    title: String,
    text: String,
    #[serde(default)]
    important: bool,
}

fn text(raw: &str, limit: usize, multiline: bool) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control() || (multiline && matches!(c, '\n' | '\t')))
        .take(limit)
        .collect()
}

pub(super) fn publisher_items(settings: &Settings, value: Value) -> Report {
    let mut report = Report::default();
    if value.get("format").and_then(Value::as_str) != Some("ylmcl-notices/1") {
        report.errors.push("需要 ylmcl-notices/1 发行清单。".into());
        return report;
    }
    if settings.updates {
        let candidate = value
            .get("version")
            .and_then(Value::as_str)
            .filter(|v| v.len() <= 120);
        match candidate.and_then(|v| ProductVersion::parse(v).ok().map(|parsed| (v, parsed))) {
            Some((candidate, parsed)) => {
                let newer = ProductVersion::parse(CURRENT).is_ok_and(|current| parsed > current);
                report.items.push(Item {
                    kind: Kind::Launcher,
                    id: candidate.into(),
                    title: if newer {
                        format!("启动器有新版 · {candidate}")
                    } else {
                        "订阅源未提供更新版本".into()
                    },
                    detail: format!("本机兼容版本 {CURRENT} · 订阅源兼容版本 {candidate}"),
                    important: false,
                    actionable: newer,
                });
            }
            None => report.errors.push("发行清单缺少有效的启动器版本。".into()),
        }
    }
    if settings.announcements != AnnouncementMode::Off {
        if let Some(list) = value.get("announcements").and_then(Value::as_array) {
            let mut ids = HashSet::new();
            let mut bad = 0;
            for raw in list.iter().take(50) {
                let Some(n) = Announcement::deserialize(raw).ok().filter(|n| {
                    !n.id.trim().is_empty()
                        && n.id.chars().count() <= 128
                        && !n.id.chars().any(char::is_control)
                }) else {
                    bad += 1;
                    continue;
                };
                let title = text(&n.title, 120, false);
                if title.is_empty() || !ids.insert(n.id.clone()) {
                    bad += 1;
                    continue;
                }
                if settings.announcements == AnnouncementMode::All || n.important {
                    report.items.push(Item {
                        kind: Kind::Announcement,
                        id: n.id,
                        title,
                        detail: text(&n.text, 1200, true),
                        important: n.important,
                        actionable: true,
                    });
                }
            }
            if bad != 0 {
                report
                    .errors
                    .push(format!("已跳过 {bad} 条格式无效或编号重复的公告。"));
            }
        } else {
            report.errors.push("发行清单的公告列表格式不正确。".into());
        }
    }
    report
}
