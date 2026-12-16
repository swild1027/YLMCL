//! GPUI bridge: measure the applied viewport and translate keyboard input to scrolling.
pub(crate) use crate::catalog_session::{Feed, Ticket, Viewport};
use gpui_kit::component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
};
use gpui_kit::{prelude::*, *};
use std::{cell::Cell, rc::Rc};

pub(crate) fn defer_rank<V: 'static>(
    feed: &mut Feed,
    finish: fn(&mut V, u64, &mut Context<V>),
    cx: &mut Context<V>,
) {
    let Some((generation, delay)) = feed.take_rank_timer() else {
        return;
    };
    cx.spawn(async move |view, cx| {
        cx.background_executor().timer(delay).await;
        let _ = view.update(cx, |s, cx| finish(s, generation, cx));
    })
    .detach();
}

pub(crate) fn search_status<V: 'static>(
    feed: &Feed,
    stop: fn(&mut V, &mut Context<V>),
    cx: &Context<V>,
) -> Option<AnyElement> {
    if feed.loading() {
        return Some(
            Button::new("cancel-catalog-search")
                .small()
                .ghost()
                .label("停止搜索")
                .on_click(cx.listener(move |s, _, _, cx| stop(s, cx)))
                .into_any_element(),
        );
    }
    let message = if feed.cancelled() {
        "已停止。可以重新搜索。"
    } else if feed.selected_count() == 0 {
        "请选择至少一个可用来源。"
    } else {
        return None;
    };
    Some(
        div()
            .id("catalog-search-status")
            .role(Role::Status)
            .aria_label(message)
            .text_sm()
            .text_color(cx.theme().muted_foreground)
            .child(message)
            .into_any_element(),
    )
}

/// Read the applied logical position after the list was prepainted. The locked GPUI wheel
/// event exposes a stale visible range, and does not cover resize or programmatic scroll.
#[derive(Clone, Default)]
pub(crate) struct ViewportProbe(Rc<Cell<Option<(u64, Viewport)>>>);

impl ViewportProbe {
    pub(crate) fn invalidate(&self) {
        self.0.set(None);
    }

    pub(crate) fn overlay<V: 'static>(
        &self,
        cx: &Context<V>,
        list: &ListState,
        feed: &Feed,
        header: usize,
        row_height: f32,
        apply: fn(&mut V, u64, Viewport, &mut Context<V>),
    ) -> impl IntoElement + use<V> {
        let (generation, count) = (feed.generation(), feed.len());
        let previous = self.0.clone();
        let list = list.clone();
        let view = cx.weak_entity();
        canvas(
            move |_, _, cx| {
                let bounds = list.viewport_bounds();
                let height = f32::from(bounds.size.height);
                if height <= 0. {
                    return;
                }
                let logical = list.logical_scroll_top();
                let raw_first = logical.item_ix.saturating_sub(header);
                let first = raw_first.min(count);
                let pixel = f32::from(logical.offset_in_item);
                let header_left = if logical.item_ix < header {
                    list.bounds_for_item(0)
                        .map_or(0., |item| f32::from(item.bottom() - bounds.top()).max(0.))
                } else {
                    0.
                };
                let into_row = if logical.item_ix >= header { pixel } else { 0. };
                let room = (height - header_left).max(0.);
                let end = (first + ((room + into_row) / row_height).ceil() as usize).min(count);
                let estimated = (count - first) as f32 * row_height - into_row - room;
                let remaining = if count == 0 || raw_first >= count {
                    0.
                } else if count - first <= end - first + 2 {
                    list.bounds_for_item(count - 1 + header)
                        .map_or(estimated, |item| f32::from(item.bottom() - bounds.bottom()))
                } else {
                    estimated
                };
                let viewport = Viewport {
                    first,
                    end,
                    top: -f32::from(list.scroll_px_offset_for_scrollbar().y),
                    height,
                    remaining: remaining.max(0.),
                };
                if previous.replace(Some((generation, viewport))) == Some((generation, viewport)) {
                    return;
                }
                let previous = previous.clone();
                let view = view.clone();
                cx.defer(move |cx| {
                    if previous.get() == Some((generation, viewport)) {
                        let _ = view.update(cx, |s, cx| apply(s, generation, viewport, cx));
                    }
                });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }
}

pub(crate) fn page_keys(
    owner: EntityId,
    focus: &FocusHandle,
    list: &ListState,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let direction = match event.keystroke.key.as_str() {
        "pagedown" => 1.,
        "pageup" => -1.,
        _ => return,
    };
    let keys = event.keystroke.modifiers;
    if keys.control || keys.alt || keys.platform || keys.shift {
        return;
    }
    let height = list.viewport_bounds().size.height;
    if height > px(0.) {
        list.scroll_by(height * (0.88 * direction));
        focus.focus(window, cx);
        cx.notify(owner);
        window.refresh();
        cx.stop_propagation();
    }
}

// The back action is explicit, and the retained list will mount this same handle.
pub(crate) fn restore_focus(focus: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    if let Some(focus) = focus {
        focus.focus(window, cx);
    }
}
