//! One shell-wide handoff for Windows file drops. Hover handles only OS-provided
//! names. A later drop has its own generation and never bypasses a modal.
mod choices;
mod deferred;
pub(crate) use deferred::receive_file;
mod migration;
mod resources;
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
    awaiting_games: Option<Pending>,
    pub(super) writing: bool,
    deferred: Option<deferred::Offered>,
    recognizing_global: bool,
}
enum Pending {
    Ordinary(Kind, PathBuf),
    Resources(resources::Group),
}
impl State {
    #[cfg(windows)]
    pub(crate) fn pending(&self) -> bool {
        self.checking || self.writing || self.recognizing_global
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

enum Input {
    General(Kind, Vec<PathBuf>),
    Resources(resources::Group),
    Supply(Vec<PathBuf>),
}

fn inspect(
    paths: Vec<PathBuf>,
    waiting: bool,
    operator: bool,
) -> std::result::Result<Input, String> {
    hint(&paths)?;
    // A task waiting for a file cannot swallow a signed suite or a complete
    // distribution. Raw JAR fragments still go to its hash-based verifier.
    if waiting {
        for path in &paths {
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                && let Ok(kind @ (Kind::Suite | Kind::Pack(_))) = intake::identify(path)
            {
                if paths.len() != 1 {
                    return Err("请把整合包或套件单独拖入。".into());
                }
                return Ok(Input::General(kind, paths));
            }
        }
        return Ok(Input::Supply(paths));
    }
    let mut kind = None;
    let mut resources = Vec::new();
    for p in &paths {
        let input = intake::LocalInput::probe(p)?;
        let mut next = input.kind();
        if paths.len() > 1 && next == Kind::Skin {
            next = Kind::Image;
        }
        if paths.len() > 1
            && (!(matches!(next, Kind::Image | Kind::Music) || next.game_resource() && !operator)
                || kind.is_some_and(|k| k != next))
        {
            return Err("请按类型分开拖入。可以一起添加多个同类游戏资源、图片或音乐。".into());
        }
        if next.game_resource() && !(operator && next == Kind::Mod) {
            resources.push(input.into_game_resource()?);
        }
        kind = Some(next);
    }
    let kind = kind.ok_or("没有文件")?;
    if !resources.is_empty() {
        resources::Group::new(kind, resources).map(Input::Resources)
    } else {
        Ok(Input::General(kind, paths))
    }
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
                    || (dialog && !w.has_active_dialog(cx))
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
    accept: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    receiver(cx, true, move |s, _, w, cx| {
        accept(s, w, cx);
        true
    })
}
fn overlay(hint: Hint, supply: bool, in_game: bool, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let (title, body, color, icon) = match hint {
        Ok(()) if supply => (
            "松开以识别文件",
            "补件会核对来源，完整整合包和套件会单独识别",
            t.primary,
            IconName::Package,
        ),
        Ok(()) if in_game => (
            "松开以识别并导入",
            "匹配的游戏资源直接添加到这份游戏。版本不符会先提醒，数据包要选择存档。",
            t.primary,
            IconName::Package,
        ),
        Ok(()) => (
            "松开以识别内容",
            "整合包和服主套件会单独识别。模组、资源包、光影和数据包会先让你选游戏。",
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
                    let pack_files = inside
                        && s.page == Page::Transfers
                        && s.transfers
                            .as_ref()
                            .is_some_and(|t| t.read(cx).takes_pack_files(event.drag(cx).paths()));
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
                // A success toast belongs to the previous gesture. Never
                // leave it over a new target picker or compatibility warning.
                w.remove_notification::<resources::DropNotice>(cx);
                if w.has_active_dialog(cx)
                    || w.has_active_sheet(cx)
                    || s.intake.writing
                    || s.intake.checking
                {
                    s.recognize_deferred(paths.paths(), w, cx);
                    // A form can still opt into this gesture, without doing a second read.
                    return !w.has_active_dialog(cx);
                }
                match hint(paths.paths()) {
                    Ok(()) => s.inspect_drop(paths.paths().to_vec(), w, cx),
                    Err(e) => w.push_notification(e, cx),
                }
                s.intake.hover = None;
                cx.notify();
                true
            }))
            .children(self.deferred_card(cx))
            .children(
                tip.map(|v| overlay(v, self.intake.pack_files, self.page == Page::Manage, cx)),
            )
            .when(
                (self.intake.checking || self.intake.writing) && tip.is_none(),
                |d| {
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
                            .child(if self.intake.writing {
                                "正在导入游戏资源…"
                            } else {
                                "正在识别本地文件…"
                            }),
                    )
                },
            )
    }

    fn inspect_drop(&mut self, paths: Vec<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        if self.intake.checking {
            w.push_notification("上一份文件还在识别，请稍后再拖入。", cx);
            return;
        }
        self.intake.sequence = self.intake.sequence.wrapping_add(1);
        let waiting = self
            .transfers
            .as_ref()
            .filter(|_| self.page == Page::Transfers)
            .map(|t| t.read(cx))
            .filter(|t| t.takes_pack_files(&paths))
            .and_then(|t| t.waiting_pack())
            .map(|p| (p.task_id.clone(), p.execution_id.clone()));
        let supply = waiting.is_some();
        let operator = self.page == Page::Operator;
        self.read_drop(
            move || inspect(paths, supply, operator),
            move |s, input, w, cx| match input {
                Input::Resources(group) => s.game_resources(group, w, cx),
                Input::Supply(paths) => {
                    if let Some(view) = &s.transfers
                        && let Some((id, exec)) = &waiting
                        && view
                            .read(cx)
                            .waiting_pack()
                            .is_some_and(|d| d.task_id == *id && d.execution_id == *exec)
                    {
                        view.update(cx, |t, cx| t.drop_pack_files(&paths, cx));
                    } else {
                        w.push_notification("补件任务已经变化，未提交文件。", cx);
                    }
                }
                Input::General(kind, paths) => match kind {
                    Kind::Suite | Kind::Pack(_) => s.open_package(kind, paths[0].clone(), w, cx),
                    Kind::Server => s.server_folder(paths[0].clone(), w, cx),
                    Kind::Game | Kind::Instance => {
                        s.find_dropped_game(paths[0].clone(), kind == Kind::Instance, w, cx)
                    }
                    _ => s.route_files(kind, paths, w, cx),
                },
            },
            w,
            cx,
        );
    }
    fn open_package(&mut self, kind: Kind, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        match kind {
            Kind::Suite => crate::modules::Modules::dropped(&self.modules, path, w, cx),
            Kind::Pack(format) => {
                self.import_with_hint(path.display().to_string(), Some(label(format)), w, cx)
            }
            _ => unreachable!("only a global package can be resumed"),
        }
    }

    fn enter_player(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page == Page::Operator {
            self.set_page(Page::Player, cx);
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
