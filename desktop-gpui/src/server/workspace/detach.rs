//! Removing a registration is neither stopping its process nor deleting its files.
use super::*;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, WindowExt,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
};
use std::path::Path;

#[derive(Clone)]
pub(in crate::server) struct LocalRegistration {
    id: String,
    pub(in crate::server) name: String,
    pub(in crate::server) root: String,
}

impl LocalRegistration {
    fn picked(row: &ServerRow) -> Option<Self> {
        row.provider.is_none().then(|| Self {
            id: row.id.clone(),
            name: row.name.clone(),
            root: row.root.clone(),
        })
    }
    fn matches(&self, row: &ServerRow) -> bool {
        row.provider.is_none() && self.id == row.id && self.root == row.root
    }
}

#[derive(Deserialize)]
struct ScheduleHead {
    state: String,
}

enum Eligibility {
    Reading,
    Ready,
    Running,
    Scheduled,
    Failed(String),
}

fn check(data: &Path, target: &LocalRegistration) -> Result<Eligibility, String> {
    let status: Status = rpc(data, &target.id, "status")?;
    if !status.stopped() {
        return Ok(Eligibility::Running);
    }
    let plan: Option<ScheduleHead> = rpc(data, &target.id, "scheduleInfo")?;
    Ok(if plan.is_some_and(|plan| plan.state == "waiting") {
        Eligibility::Scheduled
    } else {
        Eligibility::Ready
    })
}

impl Workspace {
    pub(in crate::server) fn confirm_local_detach(
        &self,
        expected: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut target) = self.selected_row().and_then(LocalRegistration::picked) else {
            return;
        };
        if self.writing || target.id != expected || !self.is_detach_target(&target) {
            return;
        }
        if self
            .rows
            .iter()
            .any(|row| row.id != target.id && row.name == target.name)
            && let Some(choice) = super::fleet_choices(&self.rows)
                .into_iter()
                .find(|choice| choice.value == target.id)
        {
            target.name = choice.label;
        }
        let owner = cx.weak_entity();
        let form = cx.new(|cx| {
            let mut form = ConfirmDetach {
                target,
                data: self.data.clone(),
                runtime: self.runtime.clone(),
                owner,
                window: w.window_handle(),
                state: Eligibility::Reading,
                writing: false,
            };
            form.refresh(cx);
            form
        });
        w.open_dialog(cx, move |dialog, _, cx| {
            let idle = !form.read(cx).writing;
            dialog
                .centered()
                .w(px(530.))
                .title("解除本机服管理？")
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(form.clone())
        });
    }

    fn is_detach_target(&self, target: &LocalRegistration) -> bool {
        self.active
            && self.tab == Tab::Preferences
            && self.selected_row().is_some_and(|row| target.matches(row))
    }

    fn finish_detach(&mut self, target: LocalRegistration, success: bool, cx: &mut Context<Self>) {
        self.writing = false;
        if !success {
            if self.active {
                self.read(false, cx);
            }
            cx.notify();
            return;
        }
        self.rows.retain(|row| !target.matches(row));
        if self.selected.as_ref() == Some(&target.id) {
            self.goto(Tab::Library, cx);
            self.update_selection(None, cx);
            self.sync_remote(cx);
        }
        self.detached = Some(target);
        if self.active {
            self.with_window(cx, |s, w, cx| {
                let choices = super::fleet_choices(&s.rows);
                picker::sync(&s.selector, choices, s.selected.as_ref(), w, cx);
                if s.selected.is_none() {
                    s.command.update(cx, |i, cx| i.set_value("", w, cx));
                    s.filter.update(cx, |i, cx| i.set_value("", w, cx));
                }
                cx.notify();
            });
        }
        cx.notify();
    }

    pub(in crate::server) fn inspect_detached_path(&mut self, cx: &mut Context<Self>) {
        if self.tab != Tab::Library || self.writing || self.import.reading {
            return;
        }
        let Some(target) = &self.detached else { return };
        self.import.open = true;
        self.import.path = Some(PathBuf::from(&target.root));
        self.import.issue = None;
        self.inspect_import(cx);
    }
}

struct ConfirmDetach {
    target: LocalRegistration,
    data: PathBuf,
    runtime: Handle,
    owner: WeakEntity<Workspace>,
    window: AnyWindowHandle,
    state: Eligibility,
    writing: bool,
}

impl ConfirmDetach {
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        self.state = Eligibility::Reading;
        let data = self.data.clone();
        let target = self.target.clone();
        let probe = self.runtime.spawn_blocking(move || check(&data, &target));
        cx.spawn(async move |form, cx| {
            let result = probe.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = form.update(cx, |s, cx| {
                s.state = result.unwrap_or_else(Eligibility::Failed);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        if self.writing || !matches!(self.state, Eligibility::Ready) {
            return;
        }
        let approved = self.owner.update(cx, |s, cx| {
            s.is_detach_target(&self.target) && s.begin_write(cx)
        });
        if !matches!(approved, Ok(true)) {
            self.state = Eligibility::Failed("所选服务器已变化，请关闭后重新核对。".into());
            cx.notify();
            return;
        }
        self.writing = true;
        let owner = self.owner.clone();
        let data = self.data.clone();
        let target = self.target.clone();
        let window = self.window;
        let work = self.runtime.spawn_blocking(move || {
            request(&data, json!({"op":"detach","id":target.id})).map(drop)
        });
        let target = self.target.clone();
        cx.spawn(async move |form, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = owner.update(cx, |s, cx| s.finish_detach(target, result.is_ok(), cx));
            match result {
                Ok(()) if form.upgrade().is_some() => {
                    let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
                }
                Ok(()) => {}
                Err(e) => {
                    let _ = form.update(cx, |s, cx| {
                        s.writing = false;
                        s.state = Eligibility::Failed(e);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
        cx.notify();
    }
}

impl Render for ConfirmDetach {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = match &self.state {
            _ if self.writing => "正在解除管理…",
            Eligibility::Reading => "正在核对停服和预约状态…",
            Eligibility::Ready => "这台服当前离线，且没有待执行的预约。",
            Eligibility::Running => "请先在运行概况保存并停服。解除管理不会自动停服。",
            Eligibility::Scheduled => "请先在「配置与扩展 → 待执行改动」取消预约维护。",
            Eligibility::Failed(message) => message,
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.target.name.clone()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::server::display_path(&self.target.root).to_owned()),
            )
            .child("只从服务器列表移除。原目录、世界、备份、草稿和管理记录都会保留。")
            .child(
                div()
                    .id("local-detach-status")
                    .role(Role::Status)
                    .aria_label(label.to_owned())
                    .test_support()
                    .text_sm()
                    .text_color(match self.state {
                        Eligibility::Failed(_) => cx.theme().danger,
                        _ => cx.theme().muted_foreground,
                    })
                    .child(label.to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .when(matches!(self.state, Eligibility::Scheduled), |row| {
                        row.child(
                            Button::new("view-detach-schedule")
                                .ghost()
                                .label("查看预约维护")
                                .on_click(cx.listener(|s, _, w, cx| {
                                    let changed = s.owner.update(cx, |workspace, cx| {
                                        if !workspace.is_detach_target(&s.target) {
                                            return false;
                                        }
                                        workspace.goto(Tab::Changes, cx);
                                        true
                                    });
                                    if matches!(changed, Ok(true)) {
                                        w.close_dialog(cx);
                                    }
                                })),
                        )
                    })
                    .when(
                        matches!(
                            self.state,
                            Eligibility::Failed(_) | Eligibility::Running | Eligibility::Scheduled
                        ),
                        |row| {
                            row.child(
                                Button::new("retry-local-detach")
                                    .ghost()
                                    .label("重新核对")
                                    .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                            )
                        },
                    )
                    .child(
                        Button::new("cancel-local-detach")
                            .outline()
                            .label("取消")
                            .disabled(self.writing)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("confirm-local-detach")
                            .danger()
                            .label("解除管理")
                            .disabled(self.writing || !matches!(self.state, Eligibility::Ready))
                            .on_click(cx.listener(|s, _, _, cx| s.run(cx))),
                    ),
            )
    }
}
