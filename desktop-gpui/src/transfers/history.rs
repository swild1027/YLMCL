//! Search the full local task history. Active transfers always stay visible.
use super::*;
use component::{
    Selectable,
    input::{Input, InputEvent, InputState},
};
use std::collections::HashMap;

const ROWS: usize = 12;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Attention,
    Complete,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub(super) struct Scope {
    filter: Filter,
    text: String,
    matches: Vec<String>,
    pub(super) offset: usize,
}

impl Scope {
    pub(super) fn initial(&self) -> bool {
        self.filter == Filter::All && self.text.trim().is_empty() && self.offset == 0
    }

    pub(super) fn match_games(&mut self, names: &HashMap<String, String>) -> bool {
        let needle = self.text.trim().to_lowercase();
        let mut ids = Vec::new();
        if !needle.is_empty() {
            ids.extend(
                names
                    .iter()
                    .filter(|(_, name)| name.to_lowercase().contains(&needle))
                    .map(|(id, _)| id.clone()),
            );
            ids.sort_unstable();
        }
        let changed = ids != self.matches;
        self.matches = ids;
        changed
    }

    pub(super) fn load(&self, service: &AppService) -> ylmcl_contract::DownloadTaskPage {
        let states: &[State] = match self.filter {
            Filter::All => &[],
            Filter::Attention => &[State::Failed, State::RequiresResume],
            Filter::Complete => &[State::Succeeded],
        };
        service.search_download_history(self.offset, ROWS, states, &self.text, &self.matches)
    }
}

impl Transfers {
    pub(super) fn init_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("搜索任务或游戏名称")
                .default_value(self.scope.text.clone())
        });
        let sub = cx.subscribe(&field, |s, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                if s.scope.text != text {
                    s.scope.text = text;
                    s.scope.match_games(&s.game_labels);
                    s.history_at(0, cx);
                }
            }
        });
        self.search = Some((field, sub));
    }

    fn history_at(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.scope.offset = offset;
        self.read(cx);
        cx.notify();
    }

    pub(super) fn history_controls(&self, page: &SnapshotPage, cx: &mut Context<Self>) -> Div {
        let mut line = ui::row()
            .flex_wrap()
            .gap_2()
            .pt_2()
            .child(ui::section("任务历史"));
        for (filter, id, label) in [
            (Filter::All, "history-all", "全部"),
            (Filter::Attention, "history-attention", "失败和中断"),
            (Filter::Complete, "history-complete", "已完成"),
        ] {
            line = line.child(
                Button::new(id)
                    .ghost()
                    .label(label)
                    .selected(filter == self.scope.filter)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.scope.filter != filter || s.scope.offset != 0 {
                            s.scope.filter = filter;
                            s.history_at(0, cx);
                        }
                    })),
            );
        }
        if let Some((field, _)) = &self.search {
            line = line.child(
                div().min_w(px(186.)).flex_1().child(
                    Input::new(field)
                        .id("search-download-history")
                        .aria_label("搜索任务历史")
                        .cleanable(true)
                        .prefix(ui::icon(Glyph::Search)),
                ),
            );
        }
        let offset = self.scope.offset;
        if self.scope == page.scope && (offset != 0 || page.more) {
            line = line
                .child(
                    Button::new("newer-tasks")
                        .outline()
                        .icon(ui::icon(Glyph::ChevronLeft))
                        .disabled(offset == 0)
                        .tooltip("上一页")
                        .accessibility_label("上一页任务")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.history_at(offset.saturating_sub(ROWS), cx)
                        })),
                )
                .child(ui::note(format!("第 {} 页", offset / ROWS + 1), cx))
                .child(
                    Button::new("older-tasks")
                        .outline()
                        .icon(ui::icon(Glyph::ChevronRight))
                        .disabled(!page.more)
                        .tooltip("下一页")
                        .accessibility_label("下一页任务")
                        .on_click(cx.listener(move |s, _, _, cx| s.history_at(offset + ROWS, cx))),
                );
        }
        line
    }

    pub(super) fn no_matches(&self, cx: &mut Context<Self>) -> Div {
        let description = match (self.scope.filter, self.scope.text.trim().is_empty()) {
            (Filter::Attention, true) => "没有失败或中断的任务",
            (Filter::Complete, true) => "还没有已完成的任务",
            _ => "没有符合条件的历史任务",
        };
        ui::panel(cx)
            .items_center()
            .gap_2()
            .py_5()
            .child(ui::note(description, cx))
            .child(
                Button::new("reset-download-history")
                    .outline()
                    .label("显示全部历史")
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.scope = Scope::default();
                        if let Some((field, _)) = &s.search {
                            field.update(cx, |i, cx| i.set_value("", w, cx));
                        }
                        s.history_at(0, cx);
                    })),
            )
    }

    pub(super) fn task_row(&self, task: &Summary, cx: &mut Context<Self>) -> Button {
        let id = task.task_id.clone();
        let title = self.label(&task.title, task.instance_id.as_deref());
        let pending = waiting(task);
        let (ink, status) = if pending {
            (waiting_ink(cx), "去补齐")
        } else {
            (
                state_color(task.state, cx),
                task_activity(task.state, task.task_kind(), &task.phase),
            )
        };
        let failure = task.state == State::Failed;
        let t = cx.theme();
        Button::new(SharedString::from(format!("task-{id}")))
            .ghost()
            .accessibility_label(format!("查看任务：{title} · {status}"))
            .tooltip(format!("{title} · {status}"))
            .w_full()
            .h(px(62.))
            .rounded(px(10.))
            .bg(if pending {
                ink.opacity(0.09)
            } else {
                t.secondary
            })
            .child(
                ui::row()
                    .w_full()
                    .gap_3()
                    .px_1()
                    .child(
                        div()
                            .size(px(36.))
                            .flex_shrink_0()
                            .rounded(px(9.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(ink.opacity(0.095))
                            .child(
                                component::Icon::from(kind_icon(task.task_kind()))
                                    .size(px(19.))
                                    .text_color(ink),
                            ),
                    )
                    .child(
                        ui::column()
                            .flex_1()
                            .gap(px(2.))
                            .child(
                                div()
                                    .w_full()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .children(received_time(task.created_unix_ms).map(|v| ui::note(v, cx))),
                    )
                    .child(ui::tag(
                        if failure {
                            "失败 · 查看原因"
                        } else {
                            status
                        },
                        ink,
                    ))
                    .child(ui::icon(Glyph::ChevronRight).text_color(t.muted_foreground)),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                clear_download_notice(w, cx);
                s.select(Some(id.clone()), cx);
            }))
    }
}
