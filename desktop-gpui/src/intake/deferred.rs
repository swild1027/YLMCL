//! A sheet or an editor must not be dismissed by a drop. Remember a single
//! package until the player explicitly continues or dismisses it.
use super::*;
use component::{
    Disableable,
    button::{Button, ButtonVariants},
};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
};
use ylmcl_storage::jar_index::JarObservation;

// Capture listeners run shell first, then the active form. The latter may
// register a one-shot recipient for this gesture. No file or view is held
// by the app. The shell owns the only filesystem probe.
type Recipient = Box<dyn FnOnce(Kind, PathBuf, &mut Window, &mut App) -> bool>;
struct Gesture(Weak<Cell<Option<Recipient>>>);
impl Global for Gesture {}

pub(crate) fn receive_file<V: 'static>(
    cx: &Context<V>,
    accept: impl FnOnce(&mut V, Kind, PathBuf, &mut Window, &mut Context<V>) -> bool + 'static,
) {
    if let Some(slot) = cx.try_global::<Gesture>().and_then(|g| g.0.upgrade()) {
        let view = cx.weak_entity();
        slot.set(Some(Box::new(move |kind, path, w, cx| {
            view.update(cx, |s, cx| accept(s, kind, path, w, cx))
                .unwrap_or(false)
        })));
    }
}
pub(super) struct Offered {
    path: PathBuf,
    kind: Kind,
    observed: JarObservation,
}

impl Offered {
    fn label(&self) -> &'static str {
        match self.kind {
            Kind::Suite => "服主套件",
            Kind::Pack(p) => label(p),
            _ => unreachable!(),
        }
    }
}

impl Desktop {
    pub(super) fn recognize_deferred(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = Rc::new(Cell::new(None));
        cx.set_global(Gesture(Rc::downgrade(&slot)));
        self.intake.hover = None;
        let [path] = paths else {
            w.push_notification("请只拖入一个文件或目录。", cx);
            return;
        };
        if self.intake.recognizing_global {
            w.push_notification("上一份文件还在识别，请稍后再拖入。", cx);
            return;
        }
        self.intake.recognizing_global = true;
        let path = path.clone();
        let window = w.window_handle();
        let sheet = !w.has_active_dialog(cx) && self.modules.read(cx).accepts_drop();
        let task = self.files.run(move || {
            let kind = intake::identify(&path)?;
            let observed = if matches!(kind, Kind::Pack(_) | Kind::Suite) {
                Some(JarObservation::read(&path).ok_or("无法核对文件，请重新拖入。")?)
            } else {
                None
            };
            Ok::<_, String>((kind, path, observed))
        });
        cx.spawn(async move |owner, cx| {
            let found = task.await.and_then(|v| v);
            let _ = window.update(cx, |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    s.intake.recognizing_global = false;
                    cx.notify();
                    let (kind, path, observed) = match found {
                        Ok(file) => file,
                        Err(e) => {
                            w.push_notification(e, cx);
                            return;
                        }
                    };
                    if kind == Kind::Suite {
                        if sheet
                            && !w.has_active_dialog(cx)
                            && w.has_active_sheet(cx)
                            && s.modules.read(cx).accepts_drop()
                        {
                            s.modules.update(cx, |p, cx| p.review(path, cx));
                            return;
                        }
                    } else if w.has_active_dialog(cx)
                        && slot
                            .take()
                            .is_some_and(|accept| accept(kind, path.clone(), w, cx))
                    {
                        return;
                    }
                    let Some(observed) = observed else {
                        let message = if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                            "请先完成或取消当前操作，再拖入这份文件。"
                        } else {
                            "上一份文件还在处理，请稍后重新拖入。"
                        };
                        w.push_notification(message, cx);
                        return;
                    };
                    if s.intake.deferred.is_some() {
                        w.push_notification("已有待核对的文件，请先处理它，再拖入其他文件。", cx);
                        return;
                    }
                    let file = Offered {
                        kind,
                        path,
                        observed,
                    };
                    if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                        w.push_notification(
                            format!("已识别{}，可稍后在左下角核对。", file.label()),
                            cx,
                        );
                    }
                    s.intake.deferred = Some(file);
                });
            });
        })
        .detach();
    }
    pub(super) fn deferred_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let file = self.intake.deferred.as_ref()?;
        let message = format!("{} · {}", file.label(), filename(&file.path));
        Some(
            ui::panel(cx)
                .absolute()
                .bottom(px(18.))
                .left(px(20.))
                .w(px(418.))
                .occlude()
                .px_3()
                .py_2()
                .shadow_md()
                .child(
                    ui::row()
                        .child(ui::icon(IconName::Package).text_color(cx.theme().primary))
                        .child(div().flex_1().min_w_0().truncate().child(message))
                        .child(
                            Button::new("drop-resume-global")
                                .primary()
                                .label("继续核对")
                                .disabled(self.intake.checking || self.intake.writing)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if w.has_active_sheet(cx)
                                        || w.has_active_dialog(cx)
                                        || s.intake.checking
                                        || s.intake.writing
                                    {
                                        return;
                                    }
                                    let Some(file) = s.intake.deferred.take() else {
                                        return;
                                    };
                                    cx.notify();
                                    let path = file.path.clone();
                                    s.read_drop(
                                        move || {
                                            if file.observed.still_matches(&file.path)
                                                && intake::identify(&file.path)? == file.kind
                                            {
                                                Ok(file.kind)
                                            } else {
                                                Err("文件已变化，请重新拖入。".to_owned())
                                            }
                                        },
                                        move |s, kind, w, cx| s.open_package(kind, path, w, cx),
                                        w,
                                        cx,
                                    )
                                })),
                        )
                        .child(
                            Button::new("drop-dismiss-global")
                                .ghost()
                                .label("忽略")
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.intake.deferred = None;
                                    cx.notify()
                                })),
                        ),
                ),
        )
    }
}
