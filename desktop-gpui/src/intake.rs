//! One shell-wide handoff for Windows file drops. Hover handles only OS-provided
//! names. A later drop has its own generation and never bypasses a modal.
mod choices;
mod migration;
mod routes;
use crate::{Desktop, Page, ui};
use gpui_kit::{
    assets::IconName,
    base::TestSupportExt as _,
    component::{ActiveTheme, WindowExt},
    prelude::FluentBuilder as _,
    *,
};
use std::path::{Path, PathBuf};
use ylmcl_app::intake::{self, Kind, Pack};

type Hint = std::result::Result<(), &'static str>;

/// Supply an already-chosen file to the same handlers used by the native
/// picker. The owning editor keeps all of its own guards and review steps.
pub(crate) fn select(
    cx: &App,
    supplied: Option<PathBuf>,
    options: PathPromptOptions,
) -> impl Future<Output = std::result::Result<Option<Vec<PathBuf>>, String>> + use<> {
    let picker = supplied.is_none().then(|| cx.prompt_for_paths(options));
    async move {
        match picker {
            Some(ask) => ask
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string()),
            None => Ok(supplied.map(|p| vec![p])),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    hover: Option<Hint>,
    pack_files: bool,
    sequence: u64,
    checking: bool,
    awaiting_games: Option<(Kind, PathBuf)>,
}
impl State {
    #[cfg(all(windows, feature = "ui-replay"))]
    pub(crate) fn pending(&self) -> bool {
        self.checking
    }

    pub(super) fn reset(&mut self) {
        self.sequence = self.sequence.wrapping_add(1);
        self.hover = None;
        self.checking = false;
        self.awaiting_games = None;
    }
}

fn hint(paths: &[PathBuf]) -> Hint {
    if paths.is_empty() {
        return Err("请从文件夹中拖入实际文件。");
    }
    if paths.len() > 100 {
        return Err("一次最多拖入 100 项，请分批添加。");
    }
    if paths
        .iter()
        .any(|p| !p.is_absolute() || p.file_name().is_none())
    {
        return Err("请选择具体的本机文件或目录。");
    }
    if paths.iter().any(|p| {
        p.extension().is_some_and(|s| {
            ["exe", "msi", "cmd", "bat", "ps1", "lnk", "url", "dll"]
                .iter()
                .any(|e| s.eq_ignore_ascii_case(e))
        })
    }) {
        return Err("请拖入实际游戏目录、整合包或签名套件，不能拖入启动程序和快捷方式。");
    }
    Ok(())
}

pub(crate) fn label(format: Pack) -> &'static str {
    match format {
        Pack::Modrinth => "Modrinth",
        Pack::CurseForge => "CurseForge",
        Pack::Prism => "Prism / MultiMC",
        Pack::Hmcl => "HMCL",
        Pack::Mcbbs => "MCBBS",
        Pack::Client => "完整客户端",
        Pack::Packwiz => "packwiz",
        Pack::Ftb => "FTB",
        Pack::Solder => "Solder",
        Pack::AtLauncher => "ATLauncher",
    }
}

fn inspect(paths: Vec<PathBuf>) -> std::result::Result<(Kind, Vec<PathBuf>), String> {
    hint(&paths)?;
    let mut kind = None;
    for p in &paths {
        let mut next = intake::identify(p)?;
        if paths.len() > 1 && next == Kind::Skin {
            next = Kind::Image;
        }
        if paths.len() > 1
            && (!matches!(next, Kind::Image | Kind::Music) || kind.is_some_and(|k| k != next))
        {
            return Err(
                "支持一次添加多张图片或多首音乐。其他内容请逐项拖入，以便分别确认去向。".into(),
            );
        }
        kind = Some(next);
    }
    Ok((kind.ok_or("没有文件")?, paths))
}
/// Use the capture phase for file gestures. Inputs, title controls and
/// exiting overlays may consume ordinary mouse-up events during bubbling.
/// Always re-check the live dialog boundary before consuming a file.
fn receiver<V: 'static>(
    cx: &Context<V>,
    dialog: bool,
    accept: impl Fn(&mut V, &ExternalPaths, &mut Window, &mut Context<V>) -> bool + 'static,
) -> impl IntoElement {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |_, (), w, _| {
            w.on_mouse_event::<MouseUpEvent>(move |event, phase, w, cx| {
                if phase != DispatchPhase::Capture
                    || event.button != MouseButton::Left
                    || !cx.has_active_drag()
                    || w.has_active_dialog(cx) != dialog
                {
                    return;
                }
                let Some(files) = cx.active_external_paths().cloned() else {
                    return;
                };
                if view
                    .update(cx, |s, cx| accept(s, &files, w, cx))
                    .unwrap_or(false)
                {
                    cx.stop_active_drag(w);
                    cx.stop_propagation();
                }
            })
        },
    )
    .absolute()
    .size(px(1.))
}
pub(crate) fn form_target<V: 'static>(
    cx: &Context<V>,
    accept: impl Fn(&mut V, &ExternalPaths, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    receiver(cx, true, move |s, files, w, cx| {
        accept(s, files, w, cx);
        true
    })
}

/// A form that is already open can opt in to a compatible drop. The form
/// keeps its existing path and owns the decision to accept a replacement.
pub(crate) fn modal_file<V: 'static>(
    paths: &ExternalPaths,
    files: &crate::file_work::FileWork,
    w: &mut Window,
    cx: &mut Context<V>,
    deliver: impl FnOnce(&mut V, Kind, PathBuf, &mut Window, &mut Context<V>) + 'static,
) {
    let [path] = paths.paths() else {
        w.push_notification("请只拖入一个文件或目录。", cx);
        return;
    };
    let source = path.clone();
    let win = w.window_handle();
    let task = files.run(move || intake::identify(&source).map(|k| (k, source)));
    cx.spawn(async move |view, cx| {
        let result = task.await.and_then(|v| v);
        let _ = win.update(cx, |_, w, cx| {
            if !w.has_active_dialog(cx) {
                return;
            }
            let _ = view.update(cx, |s, cx| match result {
                Ok((k, path)) => deliver(s, k, path, w, cx),
                Err(e) => w.push_notification(e, cx),
            });
        });
    })
    .detach();
}

fn overlay(hint: Hint, supply: bool, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let (title, body, color, icon) = match hint {
        Ok(()) if supply => ("松开以核对整合包文件","只接收与这次安装完全匹配的文件，原件保留",t.primary,IconName::Package),
        Ok(()) => (
            "松开以识别内容",
            "可拖入整合包、服主套件、游戏目录、模组、世界和个人资料",
            t.primary,
            IconName::Package,
        ),
        Err(e) => ("无法导入这项内容", e, t.danger, IconName::Info),
    };
    div()
        .id("local-drop-hint")
        .role(Role::Status)
        .aria_label(title)
        .test_support()
        .absolute()
        .inset_0()
        .bg(t.background.opacity(0.73))
        .flex()
        .items_center()
        .justify_center()
        .child(
            ui::column()
                .max_w(px(540.))
                .rounded(px(18.))
                .items_center()
                .bg(t.background)
                .border_1()
                .border_color(color.opacity(0.65))
                .px_8()
                .py_6()
                .child(ui::icon(icon).size(px(32.)).text_color(color))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_xl()
                        .child(title),
                )
                .child(ui::note(body, cx)),
        )
}

impl Desktop {
    pub(crate) fn drop_target(&self, root: Div, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let active = !w.has_active_dialog(cx) && !w.has_active_sheet(cx);
        let tip = self.intake.hover.filter(|_| active && cx.has_active_drag());
        // File drops belong to a whole workspace. A button, scroll area or
        // outgoing overlay can otherwise swallow the bubble-phase mouse-up.
        // Read the live drag at release, never stash a path from a hover.
        root.relative()
            .on_drag_move::<ExternalPaths>(cx.listener(
                |s, event: &DragMoveEvent<ExternalPaths>, w, cx| {
                    let inside = !w.has_active_dialog(cx)
                        && !w.has_active_sheet(cx)
                        && event.bounds.contains(&event.event.position);
                    let next = inside.then(|| hint(event.drag(cx).paths()));
                    let pack_files = inside && s.page == Page::Transfers && s.transfers.as_ref().is_some_and(|t|t.read(cx).takes_pack_files(event.drag(cx).paths()));
                    if s.intake.hover != next || s.intake.pack_files != pack_files {
                        s.intake.pack_files = pack_files;
                        s.intake.hover = next;
                        cx.notify()
                    }
                },
            ))
            .on_file_drop_exit(cx.listener(|s, _, _, cx| {
                if s.intake.hover.take().is_some() {
                    cx.notify()
                }
            }))
            .child(receiver(cx, false, |s, paths, w, cx| {
                if w.has_active_sheet(cx) {
                    if !s.modules.read(cx).accepts_drop() {
                        return false;
                    }
                    if let [path] = paths.paths() {
                        s.modules.update(cx, |p, cx| p.review(path.clone(), cx))
                    } else {
                        w.push_notification("请一次拖入一个套件 ZIP。", cx)
                    }
                } else {
                    match hint(paths.paths()) {
                        Ok(()) if s.page==Page::Transfers && s.transfers.as_ref().is_some_and(|t|t.read(cx).takes_pack_files(paths.paths())) => {
                            if let Some(t)=&s.transfers { t.update(cx,|p,cx|p.drop_pack_files(paths.paths(),cx)); }
                        }
                        Ok(()) => s.inspect_drop(paths.paths().to_vec(), w, cx),
                        Err(e) => w.push_notification(e, cx),
                    }
                }
                s.intake.hover = None;
                cx.notify();
                true
            }))
            .children(tip.map(|v| overlay(v, self.intake.pack_files, cx)))
            .when(self.intake.checking && tip.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(52.))
                        .right(px(25.))
                        .px_3()
                        .py_2()
                        .rounded(px(9.))
                        .bg(cx.theme().secondary)
                        .text_sm()
                        .child("正在识别本地文件…"),
                )
            })
    }

    fn inspect_drop(&mut self, paths: Vec<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        if self.intake.checking {
            w.push_notification("上一份文件还在识别，请稍后再拖入。", cx);
            return;
        }
        self.intake.checking = true;
        let generation = self.intake.sequence;
        let window = w.window_handle();
        let task = self.files.run(move || inspect(paths));
        cx.spawn(async move |owner, cx| {
            let found = task.await.and_then(|v| v);
            let _ = window.update(cx, |_, w, cx| {
                owner.update(cx, |s, cx| {
                    if generation != s.intake.sequence {
                        return;
                    }
                    s.intake.checking = false;
                    cx.notify();
                    if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                        w.push_notification("请处理当前窗口后重新拖入。", cx);
                        return;
                    }
                    let (kind, paths) = match found {
                        Ok(v) => v,
                        Err(e) => {
                            w.push_notification(e, cx);
                            return;
                        }
                    };
                    match kind {
                        Kind::Suite => {
                            crate::modules::Modules::dropped(&s.modules, paths[0].clone(), w, cx)
                        }
                        Kind::Pack(format) => s.import_with_hint(
                            paths[0].display().to_string(),
                            Some(label(format)),
                            w,
                            cx,
                        ),
                        Kind::Server => s.server_folder(paths[0].clone(), w, cx),
                        Kind::Game | Kind::Instance => {
                            s.find_dropped_game(paths[0].clone(), kind == Kind::Instance, w, cx)
                        }
                        _ => s.route_files(kind, paths, w, cx),
                    }
                })
            });
        })
        .detach();
    }

    fn enter_player(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Operator {
            self.set_page(Page::Player, cx);
            crate::view::install_theme(Page::Player, cx);
            self.player_focus.focus(w, cx);
            if self.shelf.is_none() {
                self.refresh_player()
            }
            cx.notify()
        }
    }
    fn find_dropped_game(
        &mut self,
        path: PathBuf,
        prism: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .discovery
            .update(cx, |d, cx| d.receive_folder(path, prism, cx))
        {
            w.push_notification("当前查找尚未结束。请先停止查找，再拖入游戏目录。", cx);
            return;
        }
        self.enter_player(w, cx);
        self.open_library(w, cx);
    }
    fn server_folder(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if !self.modules.read(cx).installed() {
            crate::modules::Modules::show(&self.modules, w, cx);
            w.push_notification("识别到本机服务端。请先载入服主套件，再拖入此目录。", cx);
            return;
        }
        if self.page != Page::Operator {
            self.open_operator(w, cx);
        }
        if let Some(op) = &self.operator {
            op.update(cx, |s, cx| s.drop_server(path, cx));
        }
    }
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
