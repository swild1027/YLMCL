use super::discovery::Discovery;
use crate::player::{Shelf, subtitle};
use gpui_kit::{App, FocusHandle, ListAlignment, ListOffset, ListState, px};
use std::{collections::HashMap, path::PathBuf};
use ylmcl_contract::{LocalVersionEntry, VersionCategory, VersionIssue, VersionIssueCode};

#[derive(Clone, PartialEq, Eq)]
enum Key {
    Header,
    Group(&'static str),
    Instance(String),
    Unregistered(PathBuf),
    Empty,
}

#[derive(Clone)]
pub(crate) struct Anchor {
    key: Key,
    index: usize,
    source: Option<String>,
    offset: gpui_kit::Pixels,
}

#[derive(Clone, PartialEq, Eq)]
struct Filter {
    query: String,
    favorite: bool,
    source: String,
}

#[derive(Clone)]
pub(super) struct Record {
    pub index: usize,
    pub root_focus: FocusHandle,
    pub open_focus: FocusHandle,
    pub location: Option<PathBuf>,
    pub issues: Vec<VersionIssue>,
}

impl Record {
    pub fn can_launch(&self) -> bool {
        !self.issues.iter().any(|i| {
            matches!(
                i.code,
                VersionIssueCode::MissingClientJar | VersionIssueCode::UnsupportedLoader
            )
        })
    }
}

pub(super) enum Item {
    Header,
    Group(&'static str, usize),
    Instance(String, Record),
    Unregistered(Box<LocalVersionEntry>),
    Empty,
}

impl Item {
    fn key(&self) -> Key {
        match self {
            Self::Header => Key::Header,
            Self::Group(label, _) => Key::Group(label),
            Self::Instance(id, _) => Key::Instance(id.clone()),
            Self::Unregistered(entry) => Key::Unregistered(entry.version_dir.clone()),
            Self::Empty => Key::Empty,
        }
    }
    fn matches(&self, key: &Key) -> bool {
        match (self, key) {
            (Self::Header, Key::Header) | (Self::Empty, Key::Empty) => true,
            (Self::Group(a, _), Key::Group(b)) => a == b,
            (Self::Instance(a, _), Key::Instance(b)) => a == b,
            (Self::Unregistered(entry), Key::Unregistered(path)) => &entry.version_dir == path,
            _ => false,
        }
    }
}

const LOCATE_HOLD: std::time::Duration = std::time::Duration::from_millis(1100);
const LOCATE_FADE: std::time::Duration = std::time::Duration::from_millis(440);

struct Locator {
    id: String,
    since: std::time::Instant,
    _timer: gpui_kit::Task<()>,
}

pub(crate) struct Rows {
    locator: Option<Locator>,
    pub(super) state: ListState,
    pub(super) header_focus: FocusHandle,
    pub(super) items: Vec<Item>,
    dirty: bool,
    filters: Option<Filter>,
    restore: Option<Anchor>,
}

impl Rows {
    pub fn new(cx: &App) -> Self {
        Self {
            state: ListState::new(1, ListAlignment::Top, px(72.)),
            header_focus: cx.focus_handle(),
            items: vec![Item::Header],
            dirty: true,
            filters: None,
            restore: None,
            locator: None,
        }
    }
}

impl Rows {
    pub(crate) fn populated(&self) -> bool {
        self.items.len() > 1
    }

    pub(crate) fn cached_bytes(&self) -> usize {
        // The underlying game records are shared with the shelf.
        self.items.capacity() * size_of::<Item>()
    }

    pub(crate) fn release(&mut self) {
        let anchor = self.restore.take().unwrap_or_else(|| self.anchor());
        self.state = ListState::new(1, ListAlignment::Top, px(72.));
        self.items = vec![Item::Header];
        self.restore(anchor);
    }

    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    pub fn anchor(&self) -> Anchor {
        if !self.populated() && let Some(saved) = &self.restore {
            return saved.clone();
        }
        let position = self.state.logical_scroll_top();
        Anchor {
            key: self
                .items
                .get(position.item_ix)
                .map_or(Key::Header, Item::key),
            index: position.item_ix,
            source: self.filters.as_ref().map(|f| f.source.clone()),
            offset: position.offset_in_item,
        }
    }

    pub fn restore(&mut self, saved: Anchor) {
        self.restore = Some(saved);
        self.dirty = true;
    }

    // Only a deliberate jump from a receipt marks the row. Ordinary
    // back/forward restoration, filtering and reordering never replay it.
    pub(crate) fn reveal(&mut self, id: String, cx: &mut gpui_kit::Context<crate::Desktop>) {
        self.restore(Anchor {
            key: Key::Instance(id.clone()),
            index: 0,
            source: None,
            offset: px(0.),
        });
        let since = std::time::Instant::now();
        let timer = cx.spawn(async move |desktop, cx| {
            // Nothing repaints during the hold. Only the visible target
            // requests frames for the short tail, when effects allow it.
            cx.background_executor().timer(LOCATE_HOLD).await;
            let _ = desktop.update(cx, |_, cx| cx.notify());
            cx.background_executor().timer(LOCATE_FADE).await;
            let _ = desktop.update(cx, |d, cx| {
                if d.library_rows
                    .locator
                    .as_ref()
                    .is_some_and(|l| l.since == since)
                {
                    d.library_rows.clear_locator();
                    cx.notify();
                }
            });
        });
        self.locator = Some(Locator {
            id,
            since,
            _timer: timer,
        });
    }

    pub(crate) fn clear_locator(&mut self) {
        self.locator = None;
    }

    pub(super) fn locate_strength(&self, id: &str, window: &gpui_kit::Window, cx: &App) -> f32 {
        let Some(l) = self.locator.as_ref().filter(|l| l.id == id) else {
            return 0.;
        };
        let Some(elapsed) = l.since.elapsed().checked_sub(LOCATE_HOLD) else {
            return 1.;
        };
        if elapsed >= LOCATE_FADE {
            return 0.;
        }
        let prefs = cx.global::<crate::preferences::Preferences>();
        if cx.reduce_motion() || !prefs.effects.rich(prefs.resources) {
            return 1.;
        }
        window.request_animation_frame();
        let t = elapsed.as_secs_f32() / LOCATE_FADE.as_secs_f32();
        1. - t * t * (3. - 2. * t)
    }

    pub fn start(&mut self) {
        self.clear_locator();
        self.restore(Anchor {
            key: Key::Header,
            index: 0,
            source: None,
            offset: px(0.),
        });
    }

    pub(super) fn neighbor(&self, id: &str) -> Option<String> {
        let at = self
            .items
            .iter()
            .position(|item| matches!(item, Item::Instance(key, _) if key == id))?;
        self.items[at + 1..]
            .iter()
            .chain(self.items[..at].iter().rev())
            .find_map(|item| match item {
                Item::Instance(id, _) => Some(id.clone()),
                _ => None,
            })
    }

    pub(super) fn instance_focus(&self, id: &str) -> Option<&FocusHandle> {
        self.items.iter().find_map(|item| match item {
            Item::Instance(key, row) if key == id => Some(&row.open_focus),
            _ => None,
        })
    }

    pub(super) fn sync(
        &mut self,
        shelf: Option<&Shelf>,
        discovery: &Discovery,
        raw_query: &str,
        favorite: bool,
        cx: &App,
    ) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let filter = Filter {
            query: raw_query.trim().to_lowercase(),
            favorite,
            source: discovery.source_id().into(),
        };
        let current = self.anchor();
        let old = self.filters.replace(filter.clone());
        let anchor = self
            .restore
            .take()
            .or_else(|| (old.as_ref() == Some(&filter)).then_some(current));
        let prior_foci: HashMap<_, _> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Instance(id, record) => {
                    Some((id.as_str(), (&record.root_focus, &record.open_focus)))
                }
                _ => None,
            })
            .collect();
        let mut items = vec![Item::Header];
        if let Some(shelf) = shelf {
            let mut groups = [Vec::new(), Vec::new(), Vec::new()];
            let mut names = HashMap::new();
            for (index, row) in shelf.rows.iter().enumerate() {
                if !discovery.accepts(row) || (filter.favorite && !row.favorite) {
                    continue;
                }
                if !filter.query.is_empty()
                    && !format!("{} {}", row.instance.name, subtitle(&row.instance))
                        .to_lowercase()
                        .contains(&filter.query)
                {
                    continue;
                }
                let lane = match row.category() {
                    VersionCategory::ModCapable => 0,
                    VersionCategory::Vanilla => 1,
                    VersionCategory::Broken => 2,
                };
                groups[lane].push((index, row));
                *names.entry(row.instance.name.as_str()).or_insert(0) += 1;
            }
            // A registered record can temporarily have no directory entry.
            // Keep the record itself visible; add disk diagnostics when present.
            let mut entries = HashMap::new();
            for entry in discovery.entries() {
                if let Some(id) = &entry.instance_id {
                    entries.entry(id.as_str()).or_insert(entry);
                }
            }
            for (rows, label) in groups.into_iter().zip(["可安装 Mod", "原版", "异常版本"])
            {
                if rows.is_empty() {
                    continue;
                }
                items.push(Item::Group(label, rows.len()));
                for (index, row) in rows {
                    let id = &row.instance.id;
                    let (root_focus, open_focus) = prior_foci
                        .get(id.as_str())
                        .map(|(root, open)| ((*root).clone(), (*open).clone()))
                        .unwrap_or_else(|| (cx.focus_handle(), cx.focus_handle()));
                    let entry = entries.get(id.as_str()).copied();
                    let location = (names.get(row.instance.name.as_str()).copied().unwrap_or(0)
                        > 1)
                    .then(|| {
                        entry.map_or_else(
                            || row.instance.game_dir.clone(),
                            |v| v.version_dir.clone(),
                        )
                    });
                    items.push(Item::Instance(
                        id.clone(),
                        Record {
                            index,
                            root_focus,
                            open_focus,
                            location,
                            issues: entry.map_or_else(Vec::new, |v| v.issues.clone()),
                        },
                    ));
                }
            }
            if let Some(pool) = discovery.active_pool() {
                let found = pool
                    .versions
                    .iter()
                    .filter(|v| {
                        v.instance_id.is_none()
                            && (!filter.favorite || v.favorite)
                            && (filter.query.is_empty()
                                || v.display_name.to_lowercase().contains(&filter.query)
                                || v.version_id.to_lowercase().contains(&filter.query))
                    })
                    .cloned()
                    .map(|entry| Item::Unregistered(Box::new(entry)))
                    .collect::<Vec<_>>();
                if !found.is_empty() {
                    items.push(Item::Group("尚未登记的版本", found.len()));
                    items.extend(found);
                }
            }
        }
        if items.len() == 1 {
            items.push(Item::Empty);
        }
        self.state.splice_focusable(
            0..self.state.item_count(),
            items.iter().map(|item| match item {
                Item::Instance(_, record) => Some(record.root_focus.clone()),
                Item::Header => Some(self.header_focus.clone()),
                _ => None,
            }),
        );
        // Unmeasured items otherwise contribute zero height to GPUI's scroll
        // range. Seed their estimate without building the offscreen controls.
        self.state = self.state.clone().with_uniform_item_height(px(66.));
        self.items = items;
        let offset = match anchor {
            Some(a)
                if a.source
                    .as_ref()
                    .is_none_or(|scope| scope == &filter.source) =>
            {
                if let Some(index) = self.items.iter().position(|item| item.matches(&a.key)) {
                    ListOffset {
                        item_ix: index,
                        offset_in_item: a.offset,
                    }
                } else {
                    ListOffset {
                        item_ix: a.index.min(self.items.len() - 1),
                        offset_in_item: px(0.),
                    }
                }
            }
            _ => ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            },
        };
        self.state.scroll_to(offset);
    }
}
