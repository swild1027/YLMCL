//! Product-styled single selection. Base Select owns native combobox semantics,
//! focus and keyboard opening; Kit List owns IME search, virtualization,
//! highlight navigation and Enter/Escape. A small list opens directly to its
//! choices; only a long unfiltered list warrants a search field.
use crate::disclosure::Disclosure;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::{
    base::{self, Align, Placement, Positioner, StyledExt as _},
    component::{
        ActiveTheme, ElementExt, IndexPath,
        list::{List, ListDelegate, ListEvent, ListItem, ListState},
    },
    prelude::FluentBuilder as _,
    *,
};
const SEARCH_MIN_OPTIONS: usize = 16;
fn has_search(options: usize) -> bool {
    options >= SEARCH_MIN_OPTIONS
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub detail: String,
}
impl Choice {
    pub fn new(
        value: impl Into<String>,
        label: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            detail: detail.into(),
        }
    }
}
#[derive(Default)]
struct Choices {
    all: Vec<Choice>,
    visible: Vec<usize>,
    cursor: Option<IndexPath>,
    committed: Option<String>,
}
impl Choices {
    fn filter(&mut self, query: &str) {
        let q = query.trim().to_lowercase();
        self.visible.clear();
        let exact =
            |r: &Choice| r.label.eq_ignore_ascii_case(&q) || r.value.eq_ignore_ascii_case(&q);
        self.visible.extend(
            self.all
                .iter()
                .enumerate()
                .filter(|(_, r)| !q.is_empty() && exact(r))
                .map(|(i, _)| i),
        );
        self.visible.extend(
            self.all
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    q.is_empty()
                        || (!exact(r)
                            && (r.label.to_lowercase().contains(&q)
                                || r.detail.to_lowercase().contains(&q)))
                })
                .map(|(i, _)| i),
        );
    }
    fn at(&self, ix: IndexPath) -> Option<&Choice> {
        self.visible.get(ix.row).and_then(|&i| self.all.get(i))
    }
}
impl ListDelegate for Choices {
    type Item = ListItem;
    fn items_count(&self, _: usize, _: &App) -> usize {
        self.visible.len()
    }
    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) {
        self.cursor = ix
    }
    fn perform_search(
        &mut self,
        q: &str,
        _: &mut Window,
        _: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        self.filter(q);
        Task::ready(())
    }
    fn render_item(
        &mut self,
        ix: IndexPath,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<ListItem> {
        let item = self.at(ix)?;
        let checked = self.committed.as_ref() == Some(&item.value);
        let t = cx.theme();
        Some(
            ListItem::new(SharedString::from(format!("option-{}", item.value)))
                // Keep focus inside the picker until List receives pointer-up.
                // A normal row has no focus target of its own: allowing the
                // default mouse-down would blur/dismiss the overlay mid-click.
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .selected(self.cursor == Some(ix))
                .child(
                    div()
                        .id("option")
                        .test_support()
                        .role(Role::ListBoxOption)
                        .aria_label(item.label.clone())
                        .aria_selected(checked)
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(item.label.clone()))
                                .children((!item.detail.is_empty()).then(|| {
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child(item.detail.clone())
                                })),
                        )
                        .when(checked, |d| {
                            d.child(
                                component::Icon::new(component::IconName::Check)
                                    .text_color(t.primary),
                            )
                        }),
                ),
        )
    }
    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
            .p_3()
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child("没有匹配项")
    }
}
pub struct Confirm(pub String);
pub type Picker = Entity<Model>;
pub(crate) fn focus(picker: &Picker, w: &mut Window, cx: &mut App) {
    picker.read(cx).focus.clone().focus(w, cx);
}
struct Options {
    label: SharedString,
    placeholder: SharedString,
    search: SharedString,
    width: Pixels,
    disabled: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            label: "选择".into(),
            placeholder: "请选择".into(),
            search: "搜索".into(),
            width: px(320.),
            disabled: false,
        }
    }
}
pub struct Model {
    list: Entity<ListState<Choices>>,
    focus: FocusHandle,
    mark: Disclosure,
    bounds: Bounds<Pixels>,
    opts: Options,
    selected: Option<Choice>,
    token: Option<base::DeferredPopover>,
    window: AnyWindowHandle,
    _sub: Subscription,
    blur: Option<Subscription>,
    side: std::rc::Rc<std::cell::Cell<Option<Placement>>>,
}
impl EventEmitter<Confirm> for Model {}
pub fn new(window: &mut Window, cx: &mut App) -> Picker {
    cx.new(|cx| {
        let list = cx.new(|cx| ListState::new(Choices::default(), window, cx));
        let sub = cx.subscribe(&list, |s: &mut Model, list, event: &ListEvent, cx| {
            let (confirmed, cancel) = match event {
                ListEvent::Confirm(ix) => (list.read(cx).delegate().at(*ix).cloned(), false),
                ListEvent::Cancel => (None, true),
                _ => return,
            };
            if !s.mark.open() {
                return;
            }
            if let Some(choice) = confirmed {
                s.selected = Some(choice.clone());
                cx.emit(Confirm(choice.value));
            } else if !cancel {
                return;
            }
            s.close(cx);
            let focus = s.focus.clone();
            let w = s.window;
            cx.defer(move |cx| {
                let _ = w.update(cx, |_, w, cx| focus.focus(w, cx));
            });
        });
        Model {
            list,
            focus: cx.focus_handle(),
            mark: Default::default(),
            bounds: Default::default(),
            selected: None,
            token: None,
            opts: Default::default(),
            window: window.window_handle(),
            _sub: sub,
            blur: None,
            side: Default::default(),
        }
    })
}
impl Model {
    pub(crate) fn selected(&self) -> Option<&Choice> {
        self.selected.as_ref()
    }
    /// Number of committed options, independent of the popup's text filter.
    pub(crate) fn option_count(&self, cx: &App) -> usize {
        self.list.read(cx).delegate().all.len()
    }
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.mark.open() {
            self.mark.toggle(cx.reduce_motion());
            self.token = None;
            self.blur = None;
            self.side.set(None);
            cx.notify()
        }
    }
    pub(crate) fn open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.change(true, w, cx);
    }
    fn change(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !open {
            self.close(cx);
            return;
        }
        if self.mark.open() || self.opts.disabled {
            return;
        }
        let focus = self.list.focus_handle(cx);
        self.blur = Some(cx.on_blur(&focus, w, |s, w, cx| {
            if !s.focus.is_focused(w) && !s.list.focus_handle(cx).contains_focused(w, cx) {
                s.close(cx)
            }
        }));
        self.window = w.window_handle();
        self.mark.toggle(cx.reduce_motion());
        self.token = Some(base::GlobalState::register_deferred_popover(cx));
        let key = self.selected.as_ref().map(|v| v.value.clone());
        self.list.update(cx, |l, cx| {
            if has_search(l.delegate().all.len()) {
                l.set_query("", w, cx);
            }
            let d = l.delegate_mut();
            d.filter("");
            d.committed = key.clone();
            let ix = key
                .as_ref()
                .and_then(|k| d.all.iter().position(|r| &r.value == k))
                .or_else(|| (!d.all.is_empty()).then_some(0))
                .map(|r| IndexPath::default().row(r));
            l.set_selected_index(ix, w, cx);
            l.focus(w, cx);
        });
        cx.notify()
    }
}
pub fn sync(
    picker: &Picker,
    rows: Vec<Choice>,
    selected: Option<&String>,
    window: &mut Window,
    cx: &mut App,
) {
    picker.update(cx, |s, cx| {
        // An editable path/version may not be present in the offered items.
        // Compare what can actually be selected; an unmatched value must not
        // repeatedly close the popup and schedule another frame.
        let choice = selected.and_then(|key| rows.iter().find(|row| &row.value == key));
        if s.list.read(cx).delegate().all == rows && s.selected.as_ref() == choice {
            return;
        }
        s.close(cx);
        s.selected = choice.cloned();
        let committed = s.selected.as_ref().map(|row| row.value.clone());
        let searchable = has_search(rows.len());
        s.list.update(cx, |l, cx| {
            l.set_searchable(searchable, cx);
            let d = l.delegate_mut();
            d.all = rows;
            d.filter("");
            d.committed = committed;
            l.set_selected_index(None, window, cx)
        });
        cx.notify();
    })
}
#[derive(IntoElement)]
pub struct Field {
    model: Picker,
    opts: Options,
}
impl Field {
    pub fn new(model: &Picker) -> Self {
        Self {
            model: model.clone(),
            opts: Default::default(),
        }
    }
    pub fn accessibility_label(mut self, text: impl Into<SharedString>) -> Self {
        self.opts.label = text.into();
        self
    }
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.opts.placeholder = text.into();
        self
    }
    pub fn search_placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.opts.search = text.into();
        self
    }
    pub fn menu_width(mut self, width: Pixels) -> Self {
        self.opts.width = width;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.opts.disabled = disabled;
        self
    }
}
impl RenderOnce for Field {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.model.update(cx, |s, cx| {
            if self.opts.disabled {
                s.close(cx)
            }
            s.opts = self.opts;
        });
        div().size_full().child(self.model)
    }
}
impl Render for Model {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.mark.open();
        let disabled = self.opts.disabled;
        let t = cx.theme();
        let border = if open || self.focus.is_focused(w) {
            t.primary
        } else {
            t.border
        };
        let ink = t.foreground;
        let muted = t.muted_foreground;
        let panel = t.secondary;
        let value = self
            .selected
            .as_ref()
            .map(|c| SharedString::from(c.label.clone()));
        let label = value
            .clone()
            .unwrap_or_else(|| self.opts.placeholder.clone());
        let owner = cx.weak_entity();
        let seen = owner.clone();
        let opener = owner.clone();
        let trigger = div()
            .id("picker-trigger")
            .size_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .rounded(px(7.))
            .border_1()
            .border_color(border)
            .bg(panel)
            .when(disabled, |d| d.opacity(0.55))
            .when(!disabled, |d| d.hover(|d| d.bg(cx.theme().button_hover)))
            .on_prepaint(move |b, _, cx| {
                let _ = seen.update(cx, |s, _| s.bounds = b);
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                if !s.opts.disabled {
                    if open {
                        s.close(cx);
                        s.focus.focus(w, cx)
                    } else {
                        s.change(true, w, cx)
                    }
                }
            }))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_color(if value.is_some() { ink } else { muted })
                    .child(label),
            )
            .child(self.mark.arrow(w, cx));
        let mut root = base::Select::new("anchored-picker")
            .open(open)
            .disabled(disabled)
            .focus_handle(&self.focus)
            .content_focus_handle(&self.list.focus_handle(cx))
            .accessibility_label(self.opts.label.clone())
            .accessibility_value(value.unwrap_or_default())
            .on_open_change(move |open, w, cx| {
                let _ = opener.update(cx, |s, cx| s.change(open, w, cx));
            })
            .size_full()
            .child(trigger);
        if open {
            let width = self
                .opts
                .width
                .max(self.bounds.size.width)
                .min(w.viewport_size().width - px(16.));
            let surface = div()
                .id("picker-popup")
                .w(width)
                .border_1()
                .border_color(t.border)
                .rounded(px(8.))
                .shadow_md()
                .bg(t.secondary)
                .occlude()
                .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if !s.bounds.contains(&e.position) {
                        s.close(cx)
                    }
                }))
                .child(
                    List::new(&self.list)
                        .max_h(px(300.))
                        .search_placeholder(self.opts.search.clone())
                        .paddings(Edges::all(px(4.))),
                );
            let side = self.side.clone();
            let enter = Animation::new(std::time::Duration::from_millis(150))
                .with_easing(|t| 1. - (1. - t).powi(3));
            let popup = Positioner::side(self.bounds)
                .placement(side.get().unwrap_or(Placement::Bottom))
                .align(Align::Start)
                .offset(px(5.))
                .margin(px(8.))
                .on_position(move |p| {
                    if side.get().is_none() {
                        side.set(p.placement);
                    }
                })
                .child(surface.with_animation("dropdown-enter", enter, |el, t| {
                    el.top(px(-4. * (1. - t))).opacity(t)
                }));
            root = root.child(deferred(popup).with_priority(base::POPUP_PRIORITY))
        }
        root
    }
}
#[cfg(test)]
mod tests {
    use super::{Choice, Choices, has_search};
    #[test]
    fn only_more_than_fifteen_options_show_search() {
        assert!(!has_search(0));
        assert!(!has_search(15));
        assert!(has_search(16));
    }

    #[test]
    fn exact_version_precedes_a_newer_partial_match() {
        let mut d = Choices {
            all: ["1.21.11", "1.21.1", "1.21"]
                .map(|v| Choice::new(v, v, ""))
                .to_vec(),
            ..Default::default()
        };
        d.filter(" 1.21.1 ");
        assert_eq!(d.visible, [1, 0]);
        d.filter("");
        assert_eq!(d.visible, [0, 1, 2]);
    }
}
