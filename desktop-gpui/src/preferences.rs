//! Portable, shell-owned window behavior. Minecraft settings and instance
//! documents remain owned by AppService. Never replace a malformed file.
use gpui_kit::{
    component::{ActiveTheme, Disableable, checkbox::Checkbox, radio::RadioGroup},
    *,
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use tokio::runtime::Handle;
use ylmcl_storage::{FileLease, write_atomic_blocking};
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LaunchWindow {
    #[default]
    CloseWhenReady,
    MinimizeWhenReady,
    KeepOpen,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub launch_window: LaunchWindow,
    pub reduce_motion: bool,
}
impl Global for Preferences {}
#[derive(Clone, Copy)]
enum Change {
    Window(LaunchWindow),
    Motion(bool),
}
fn read(dir: &Path) -> Result<Preferences, String> {
    match fs::read(dir.join("native-desktop/workspace.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("窗口偏好格式无效：{e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn persist(dir: &Path, change: Change) -> Result<Preferences, String> {
    let _guard = FileLease::acquire_exclusive(&dir.join("native-desktop/workspace.lease"))
        .map_err(|e| e.to_string())?;
    let mut next = read(dir)?;
    match change {
        Change::Window(p) => next.launch_window = p,
        Change::Motion(v) => next.reduce_motion = v,
    }
    write_atomic_blocking(
        dir.join("native-desktop/workspace.json"),
        &serde_json::to_vec(&next).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(next)
}
pub fn apply_motion(cx: &mut App) {
    #[cfg(windows)]
    let system = ylmcl_desktop_host::pointer::reduced_motion();
    #[cfg(not(windows))]
    let system = false;
    cx.set_reduce_motion(system || cx.global::<Preferences>().reduce_motion);
}
pub struct Panel {
    dir: PathBuf,
    runtime: Handle,
    busy: bool,
    error: Option<String>,
}
impl Panel {
    pub fn load(dir: PathBuf, runtime: Handle) -> (Self, Preferences) {
        let (prefs, error) = match read(&dir) {
            Ok(p) => (p, None),
            Err(e) => (
                Preferences {
                    launch_window: LaunchWindow::KeepOpen,
                    reduce_motion: true,
                },
                Some(e),
            ),
        };
        (
            Self {
                dir,
                runtime,
                busy: false,
                error,
            },
            prefs,
        )
    }
    fn save(&mut self, change: Change, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let dir = self.dir.clone();
        let job = self.runtime.spawn_blocking(move || persist(&dir, change));
        cx.spawn(async move |view, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(p) => {
                        cx.set_global(p);
                        apply_motion(cx);
                        s.error = None;
                        cx.refresh_windows()
                    }
                    Err(e) => s.error = Some(e),
                };
                cx.notify()
            });
        })
        .detach()
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = *cx.global::<Preferences>();
        let policies = [
            LaunchWindow::CloseWhenReady,
            LaunchWindow::MinimizeWhenReady,
            LaunchWindow::KeepOpen,
        ];
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("游戏窗口出现后"),
            )
            .child(
                RadioGroup::new("launch-window-policy")
                    .children([
                        "收起启动器，游戏结束后恢复",
                        "最小化启动器",
                        "保持启动器打开",
                    ])
                    .selected_index(policies.iter().position(|p| *p == prefs.launch_window))
                    .disabled(self.busy)
                    .on_change(
                        cx.listener(move |s, i, _, cx| s.save(Change::Window(policies[*i]), cx)),
                    ),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3()
                    .child(
                        Checkbox::new("reduce-motion")
                            .label("减少动态效果")
                            .checked(prefs.reduce_motion)
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, v, _, cx| s.save(Change::Motion(*v), cx))),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("系统已减少动态效果时，启动器也会遵循系统设置。"),
            )
            .children(self.error.as_ref().map(|e| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone())
            }))
    }
}
#[cfg(test)]
mod tests {
    use super::{Change, LaunchWindow, Preferences, fs, persist, read};
    #[test]
    fn independent_edits_survive_restart_and_corrupt_data_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(read(root).unwrap(), Preferences::default());
        persist(root, Change::Window(LaunchWindow::MinimizeWhenReady)).unwrap();
        persist(root, Change::Motion(true)).unwrap();
        assert_eq!(
            read(root).unwrap(),
            Preferences {
                launch_window: LaunchWindow::MinimizeWhenReady,
                reduce_motion: true
            }
        );
        let p = root.join("native-desktop/workspace.json");
        fs::write(&p, b"bad").unwrap();
        assert!(persist(root, Change::Motion(false)).is_err());
        assert_eq!(fs::read(p).unwrap(), b"bad");
    }
}
