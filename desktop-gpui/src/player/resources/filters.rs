//! Browse decisions are carried to both provider requests and project details.
//! Labels on a project are not a receipt for an installable release.
use super::*;
use std::collections::HashSet;
use ylmcl_contract::{GameCatalogRequest, GameVersionEntry, InstanceSummary};

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Selection {
    game: String,
    loader: String,
}
impl Selection {
    pub(super) fn for_instance(instance: &InstanceSummary) -> Self {
        Self {
            game: instance.game_version().unwrap_or_default().to_owned(),
            loader: instance
                .components
                .iter()
                .find(|c| !matches!(c.id.as_str(), "game" | "minecraft"))
                .map(|c| c.id.clone())
                .unwrap_or_default(),
        }
    }
    pub(super) fn game(&self) -> Option<&str> {
        (!self.game.is_empty()).then_some(&self.game)
    }
    pub(super) fn loader(&self, category: Cat) -> Option<&str> {
        (category == Cat::Mod && !self.loader.is_empty()).then_some(&self.loader)
    }
}

#[derive(Default, PartialEq, Eq)]
pub(super) struct BrowseContext {
    local_games: Vec<String>,
    current: Option<(String, Selection)>,
}
impl BrowseContext {
    pub(super) fn from_shelf(shelf: Option<&crate::player::Shelf>) -> Self {
        let mut local_games = Vec::new();
        let current = shelf.and_then(|s| s.current()).map(|r| {
            if let Some(v) = r.instance.game_version() {
                local_games.push(v.to_owned());
            }
            (r.display_name(), Selection::for_instance(&r.instance))
        });
        for version in shelf
            .into_iter()
            .flat_map(|s| s.rows.iter())
            .filter_map(|r| r.instance.game_version())
        {
            if !local_games.iter().any(|v| v == version) {
                local_games.push(version.to_owned());
            }
        }
        Self {
            local_games,
            current,
        }
    }
}

pub(super) struct Origin {
    pub scope: Option<Row>,
    pub selected: Selection,
    pub context: BrowseContext,
}

pub(super) struct Filters {
    pub selected: Selection,
    context: BrowseContext,
    versions: Vec<GameVersionEntry>,
    fetching: bool,
    problem: Option<String>,
    pub(super) dirty: bool,
}

impl Filters {
    pub fn new(inp: &mut Origin) -> Self {
        Self {
            selected: std::mem::take(&mut inp.selected),
            context: std::mem::take(&mut inp.context),
            versions: Vec::new(),
            fetching: false,
            problem: None,
            dirty: true,
        }
    }

    pub fn current_game(&self) -> Option<&str> {
        self.context.current.as_ref().and_then(|(_, s)| s.game())
    }

    pub fn sync(&mut self, game: &Picker, loader: &Picker, w: &mut Window, cx: &mut App) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }

        let mut seen = HashSet::new();
        let mut games = vec![Choice::new("", "全部版本", "")];
        for id in self
            .context
            .local_games
            .iter()
            .map(String::as_str)
            .chain(self.selected.game())
        {
            if seen.insert(id) {
                games.push(Choice::new(
                    id,
                    id,
                    if self.context.local_games.iter().any(|v| v == id) {
                        "有已登记实例"
                    } else {
                        "当前筛选"
                    },
                ))
            }
        }
        for version in &self.versions {
            if seen.insert(version.id.as_str()) {
                games.push(Choice::new(
                    &version.id,
                    &version.id,
                    version.released.get(..10).unwrap_or(""),
                ));
            }
        }
        picker::sync(game, games, Some(&self.selected.game), w, cx);

        let mut loaders = [
            ("", "全部加载器"),
            ("fabric", "Fabric"),
            ("forge", "Forge"),
            ("neoforge", "NeoForge"),
            ("quilt", "Quilt"),
        ]
        .into_iter()
        .map(|(id, name)| Choice::new(id, name, ""))
        .collect::<Vec<_>>();
        if !loaders.iter().any(|l| l.value == self.selected.loader) {
            loaders.push(Choice::new(
                &self.selected.loader,
                &self.selected.loader,
                "实例指定",
            ));
        }
        picker::sync(loader, loaders, Some(&self.selected.loader), w, cx);
    }
}
impl Resources {
    pub(crate) fn refresh_browse_context(
        &mut self,
        shelf: &crate::player::Shelf,
        cx: &mut Context<Self>,
    ) {
        // Keep the original scope ID even if the game no longer exists.
        // Losing the scope would let a sole remaining game be auto-selected.
        if let Some(scope) = &mut self.scope
            && let Some(current) = shelf
                .rows
                .iter()
                .find(|row| row.instance.id == scope.instance.id)
        {
            *scope = current.clone();
            cx.notify();
        }
        if self.chosen.is_some() && self.category != Cat::Modpack {
            self.targets_dirty = true;
            cx.notify();
        }
        let next = BrowseContext::from_shelf(Some(shelf));
        if self.filters.context != next {
            self.filters.context = next;
            self.filters.dirty = true;
            self.remeasure_results_header();
            cx.notify();
        }
    }

    pub(super) fn read_filter_versions(&mut self, cx: &mut Context<Self>) {
        if self.filters.fetching {
            return;
        }
        self.filters.fetching = true;
        self.filters.problem = None;
        let service = self.service.clone();
        let request = self.rt.spawn(async move {
            service
                .game_catalog(GameCatalogRequest::default())
                .await
                .map_err(|e| e.message)
        });
        cx.spawn(async move |view, cx| {
            let result = request.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.filters.fetching = false;
                match result {
                    Ok(snapshot) if snapshot.versions.is_empty() => {
                        s.filters.problem = Some(
                            snapshot
                                .empty_reason
                                .unwrap_or_else(|| "来源没有返回可选版本。".into()),
                        );
                    }
                    Ok(snapshot) => {
                        s.filters.versions = snapshot.versions;
                        s.filters.dirty = true;
                    }
                    Err(err) => s.filters.problem = Some(err),
                }
                s.remeasure_results_header();
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }

    pub(super) fn change_filter_value(&mut self, id: String, game: bool, cx: &mut Context<Self>) {
        let old = if game {
            &mut self.filters.selected.game
        } else {
            &mut self.filters.selected.loader
        };
        if *old == id {
            return;
        }
        *old = id;
        self.filters.dirty = true;
        self.search(cx)
    }

    fn apply_filter(&mut self, filters: Selection, cx: &mut Context<Self>) {
        if self.filters.selected == filters {
            return;
        }
        self.filters.selected = filters;
        self.filters.dirty = true;
        self.search(cx)
    }

    pub(super) fn filter_ui(&self, cx: &Context<Self>) -> Div {
        let f = &self.filters;
        let t = cx.theme();
        let label = |name: &'static str| div().text_sm().text_color(t.muted_foreground).child(name);
        let active = f.selected.game().is_some() || f.selected.loader(self.category).is_some();
        let mut group = div()
            .id("catalog-filters")
            .role(Role::Group)
            .aria_label("目录筛选")
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label("版本"))
                    .child(
                        div().w(px(160.)).h(px(34.)).child(
                            Field::new(&self.catalogue_fields().game)
                                .accessibility_label("筛选 Minecraft 版本")
                                .menu_width(px(280.))
                                .search_placeholder("搜索 Minecraft 版本"),
                        ),
                    ),
            )
            .when(self.category == Cat::Mod, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(label("加载器"))
                        .child(
                            div().w(px(136.)).h(px(34.)).child(
                                Field::new(&self.catalogue_fields().loader)
                                    .accessibility_label("筛选模组加载器")
                                    .menu_width(px(158.)),
                            ),
                        ),
                )
            });
        let providers = self.feed.providers();
        group = group.child(
            crate::catalog_selection::controls(
                "catalog-source",
                self.source_choice,
                providers,
                providers,
                Self::choose_sources,
                cx,
            )
            .when(self.category == Cat::Modpack, |row| row.w_full()),
        );
        if let Some((name, current)) = &f.context.current {
            let same = f.selected.game() == current.game()
                && f.selected.loader(self.category) == current.loader(self.category);
            if current.game().is_some() && !same {
                let current = current.clone();
                group = group.child(
                    Button::new("use-active-game")
                        .ghost()
                        .label("适配当前游戏")
                        .accessibility_label("用当前实例筛选")
                        .icon(crate::ui::icon(assets::IconName::SlidersHorizontal))
                        .tooltip(format!(
                            "使用「{name}」的版本和适用加载器；不会更改安装目标"
                        ))
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.apply_filter(current.clone(), cx)),
                        ),
                );
            }
        }
        if active {
            group = group.child(
                Button::new("clear-game-filters")
                    .ghost()
                    .label("清除筛选")
                    .on_click(cx.listener(|s, _, _, cx| s.apply_filter(Selection::default(), cx))),
            );
        }
        let status = if f.fetching {
            Some(label("正在读取版本目录…"))
        } else {
            f.problem.as_ref().map(|e| {
                div()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .child(format!("官方版本目录暂不可用：{e}"))
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(group.px_3().py_2().rounded(px(11.)).bg(t.secondary))
            .children(status)
            .when(f.problem.is_some(), |d| {
                d.child(
                    div().child(
                        Button::new("retry-filter-versions")
                            .ghost()
                            .label("重试版本目录")
                            .on_click(cx.listener(|s, _, _, cx| s.read_filter_versions(cx))),
                    ),
                )
            })
    }
}
