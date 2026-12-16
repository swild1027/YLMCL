//! One instance, three distinct ways to prepare for multiplayer.
mod declaration;
mod friends;
mod recipe;
#[cfg(all(test, feature = "headless-ui"))]
mod tests;

use crate::file_work::FileWork;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, Selectable, WindowExt,
        button::{Button, ButtonVariants},
    },
    *,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_app::AppService;

#[derive(Clone)]
pub(super) struct Target {
    pub id: String,
    pub name: Option<String>,
    pub directory: PathBuf,
    pub service: Arc<AppService>,
    pub files: FileWork,
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Purpose {
    Friends,
    Declaration,
    Recipe,
}

struct Checklist {
    target: Target,
    current: Purpose,
    friends: Option<Entity<friends::Friends>>,
    declaration: Option<Entity<declaration::Check>>,
    recipe: Option<Entity<recipe::Recipe>>,
}

pub(super) fn open(target: Target, purpose: Purpose, window: &mut Window, cx: &mut App) {
    present(target, purpose, None, window, cx)
}
pub(super) fn dropped(target: Target, path: PathBuf, w: &mut Window, cx: &mut App) {
    present(target, Purpose::Friends, Some(path), w, cx)
}
fn present(
    target: Target,
    purpose: Purpose,
    incoming: Option<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    let panel = cx.new(|cx| {
        let mut panel = Checklist {
            target,
            current: purpose,
            friends: None,
            declaration: None,
            recipe: None,
        };
        panel.select(purpose, window, cx);
        if let (Some(friends), Some(path)) = (&panel.friends, incoming) {
            friends.update(cx, |s, _| s.incoming = Some(path));
        }
        panel
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let idle = !panel.read(cx).saving(cx);
        dialog
            .centered()
            .w(px(696.))
            .title("开黑前对个单")
            .keyboard(idle)
            .overlay_closable(idle)
            .close_button(idle)
            .child(panel.clone())
    });
}

impl Checklist {
    fn select(&mut self, purpose: Purpose, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving(cx) {
            return;
        }
        self.current = purpose;
        match purpose {
            Purpose::Friends => {
                self.friends.get_or_insert_with(|| {
                    cx.new(|cx| friends::Friends::new(self.target.clone(), cx))
                });
            }
            Purpose::Declaration => {
                self.declaration.get_or_insert_with(|| {
                    cx.new(|cx| declaration::Check::new(self.target.clone(), w, cx))
                });
            }
            Purpose::Recipe => {
                self.recipe
                    .get_or_insert_with(|| cx.new(|_| recipe::Recipe::new(self.target.clone())));
            }
        }
        cx.notify();
    }

    fn saving(&self, cx: &App) -> bool {
        self.friends.as_ref().is_some_and(|s| s.read(cx).saving())
            || self.recipe.as_ref().is_some_and(|s| s.read(cx).saving())
    }
}

impl Render for Checklist {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.current {
            Purpose::Friends => self.friends.clone().map(IntoElement::into_any_element),
            Purpose::Declaration => self.declaration.clone().map(IntoElement::into_any_element),
            Purpose::Recipe => self.recipe.clone().map(IntoElement::into_any_element),
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(
                self.target
                    .name
                    .clone()
                    .map(|name| div().font_weight(FontWeight::SEMIBOLD).child(name)),
            )
            .child(
                actions().children(
                    [
                        (Purpose::Friends, "checklist-friends", "和朋友对比"),
                        (
                            Purpose::Declaration,
                            "checklist-declaration",
                            "核对入服要求",
                        ),
                        (Purpose::Recipe, "checklist-recipe", "分享下载清单"),
                    ]
                    .into_iter()
                    .map(|(purpose, id, label)| {
                        Button::new(id)
                            .ghost()
                            .label(label)
                            .selected(self.current == purpose)
                            .disabled(self.saving(cx))
                            .on_click(cx.listener(move |s, _, w, cx| s.select(purpose, w, cx)))
                    }),
                ),
            )
            .children(body)
    }
}

fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap_2()
}
fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}
fn status(id: &'static str, text: String, alert: bool, cx: &App) -> impl IntoElement {
    div()
        .id(id)
        .role(if alert { Role::Alert } else { Role::Status })
        .aria_label(text.clone())
        .test_support()
        .text_sm()
        .text_color(if alert {
            cx.theme().danger
        } else {
            cx.theme().foreground
        })
        .child(text)
}
fn output_path(mut path: PathBuf, extension: &str) -> PathBuf {
    // Some platform pickers do not append the suggested extension.
    if path.extension().is_none() {
        path.set_extension(extension);
    }
    path
}
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "所选文件".into())
}

/// Keep each potentially large result in its own bounded scrolling region.
fn lines<T: Send + Sync + 'static>(
    id: &'static str,
    caption: String,
    data: Arc<T>,
    entries: fn(&T) -> &[String],
    cx: &App,
) -> Option<Div> {
    let count = entries(&data).len();
    if count == 0 {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                small(caption.clone(), cx)
                    .id(SharedString::from(format!("{id}-count")))
                    .role(Role::Status)
                    .aria_label(caption)
                    .test_support(),
            )
            .child(
                uniform_list(id, count, move |range, _, _| {
                    range
                        .map(|i| {
                            div()
                                .h(px(25.))
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .child(entries(&data)[i].clone())
                        })
                        .collect::<Vec<_>>()
                })
                .h(px((25.0 * count as f32).min(150.)))
                .w_full(),
            ),
    )
}
