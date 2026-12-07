//! Recovery for a known failed pre-launch command. The recorded scope chooses
//! the existing settings transaction; saving does not start another attempt.
use super::*;
use crate::settings::{Editor, LaunchOptionsSaved};
use gpui_kit::component::dialog::DialogEntrance;

#[cfg(all(test, windows, feature = "headless-ui"))]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Instance,
    Global,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Plan {
    instance: String,
    attempt: String,
    scope: Scope,
}

impl Plan {
    pub(super) fn from(attempt: &LaunchAttempt) -> Option<Self> {
        if !attempt.finished || attempt.session_id.is_some() {
            return None;
        }
        // The launcher engine writes these scope prefixes. Do not infer a
        // scope from a command string, its contents, or the selected instance.
        let message = &attempt.error.as_ref()?.message;
        let scope = if message.starts_with("instance pre-launch: ") {
            Scope::Instance
        } else if message.starts_with("global pre-launch: ") {
            Scope::Global
        } else {
            return None;
        };
        Some(Self {
            instance: attempt.instance_id.clone(),
            attempt: attempt.id.clone(),
            scope,
        })
    }

    pub(super) fn matches(&self, attempt: &LaunchAttempt) -> bool {
        self.instance == attempt.instance_id && self.attempt == attempt.id
    }

    pub(super) fn label(&self) -> &'static str {
        match self.scope {
            Scope::Instance => "检查实例启动前命令",
            Scope::Global => "检查全局启动前命令",
        }
    }
}

impl Diagnostics {
    pub(super) fn repair_is_saved(&self, attempt: &LaunchAttempt) -> bool {
        self.repaired.as_ref().is_some_and(|p| p.matches(attempt))
    }

    pub(super) fn open_command_repair(
        &mut self,
        plan: Plan,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || !self.has_target(&plan.instance)
            || !self.selected().is_some_and(|attempt| plan.matches(attempt))
        {
            return;
        }
        let title = plan.label();
        let instance = (plan.scope == Scope::Instance).then(|| plan.instance.clone());
        let editor = cx.new(|cx| {
            Editor::for_command_repair(instance, self.svc.clone(), self.files.clone(), cx)
        });
        let window = w.window_handle();
        self.command_saved = Some(cx.subscribe(
            &editor,
            move |s, _, _: &LaunchOptionsSaved, cx| {
                if s.has_target(&plan.instance) && s.selected().is_some_and(|a| plan.matches(a)) {
                    // Pin the actual failed attempt even when Diagnostics had
                    // been displaying "latest". Its record is never rewritten.
                    s.record = Some(plan.attempt.clone());
                    s.repaired = Some(plan.clone());
                    s.sync_soon(cx);
                    cx.notify();
                }
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, w, cx| w.close_dialog(cx));
                });
            },
        ));
        w.open_dialog(cx, move |d, w, cx| {
            let idle = !editor.read(cx).busy();
            d.centered()
                .title(title)
                .entrance(DialogEntrance::FadeSlide)
                .w((w.viewport_size().width - px(36.)).min(px(545.)))
                .keyboard(idle)
                .overlay_closable(idle)
                .close_button(idle)
                .child(editor.clone())
        });
    }
}
