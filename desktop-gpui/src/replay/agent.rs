//! Local, versioned stdin/stdout protocol for an agent driving this hidden
//! fixture window. Commands are data: there is no shell, eval, network
//! listener, or path for attaching to the user's launcher.
mod timeline;
mod files;

use super::{Driver, Page, write_png};
use gpui_kit::{
    test::{ElementSnapshot, TestEventExt as _, TestQueryExt as _, TestWindowExt as _},
    *,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Write as _},
    path::Path,
    time::{Duration, Instant},
};
const MAX_LINE: usize = 16 * 1024;
const MAX_COMMANDS: u32 = 500;
const MAX_SCREENSHOTS: u32 = 40;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: u32,
    action: Action,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Describe,
    Inspect {
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        limit: Option<usize>,
    },
    Screenshot {
        #[serde(default)]
        samples: Vec<[f32; 2]>,
    },
    PreviewBackgroundNotice,
    FileDrop {
        #[serde(default)] names: Vec<String>,
        action:files::Phase,
    },
    PreviewInventoryMotion { enabled:bool },
    PreviewCoreMotion { enabled:bool },
    PreviewMemoryPressure,
    PreviewCataloguePark,
    PreviewServerLaunchChoice,
    ServerLaunchChoiceResult,
    Resize {
        width: u32,
        height: u32,
    },
    Click {
        target: Target,
    },
    Move {
        target: Target,
    },
    Sweep {
        to: Target,
        ms: u64,
        steps: u32,
    },
    Down,
    Up,
    Scroll {
        dx: f32,
        dy: f32,
    },
    Press {
        key: String,
    },
    Type {
        text: String,
    },
    Pause {
        ms: u64,
    },
    WaitFor {
        target: Target,
        #[serde(default)]
        absent: bool,
        #[serde(default)]
        state: Option<Condition>,
        timeout_ms: u64,
    },
    SampleMotion {
        trigger: MotionAction,
        reset: MotionAction,
        times_ms: Vec<u64>,
        #[serde(default)]
        reset_ms: u64,
    },
    Timeline {
        events: Vec<timeline::Step>,
        #[serde(default = "default_lateness")]
        lateness_ms: u64,
    },
    Close,
}

fn default_lateness() -> u64 {
    25
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum MotionAction {
    Click { target: Target },
    Move { target: Target },
    Press { key: String },
}
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Condition {
    Visible,
    Absent,
    Disabled,
    Checked,
    Unchecked,
    Selected,
    Unselected,
    Expanded,
    Collapsed,
}

impl Condition {
    fn observed(self, element: Option<&ElementSnapshot>) -> Option<bool> {
        match self {
            Self::Visible => Some(element.is_some()),
            Self::Absent => Some(element.is_none()),
            Self::Disabled => element.and_then(ElementSnapshot::disabled),
            Self::Checked => element.and_then(ElementSnapshot::checked),
            Self::Unchecked => element.and_then(ElementSnapshot::checked).map(|v| !v),
            Self::Selected => element.and_then(ElementSnapshot::selected),
            Self::Unselected => element.and_then(ElementSnapshot::selected).map(|v| !v),
            Self::Expanded => element.and_then(ElementSnapshot::expanded),
            Self::Collapsed => element.and_then(ElementSnapshot::expanded).map(|v| !v),
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
enum Target {
    Label {
        name: String,
        #[serde(default)]
        role: Option<String>,
    },
    Id {
        id: String,
    },
    Path {
        path: Vec<String>,
    },
    Point {
        x: f32,
        y: f32,
    },
}

fn issue(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn path_of(el: &ElementSnapshot) -> Vec<String> {
    el.path().iter().map(ToString::to_string).collect()
}

fn contains(size: Size<Pixels>, p: Point<Pixels>) -> bool {
    p.x >= px(0.) && p.y >= px(0.) && p.x < size.width && p.y < size.height
}

fn find_visible(window: &Window, target: &Target) -> Result<Option<ElementSnapshot>> {
    let size = window.viewport_size();
    let matches: Vec<_> = window
        .elements()
        .into_iter()
        .filter(|el| {
            let wanted = match target {
                Target::Label { name, role } => {
                    el.label() == Some(name)
                        && role
                            .as_ref()
                            .is_none_or(|name| el.role().is_some_and(|v| format!("{v:?}") == *name))
                }
                Target::Id { id } => el.path().last().is_some_and(|p| p.to_string() == *id),
                Target::Path { path } => path_of(el) == *path,
                Target::Point { .. } => false,
            };
            wanted && el.visible() && contains(size, el.bounds().center())
        })
        .collect();
    if matches.len() > 1 {
        let paths: Vec<_> = matches.iter().map(path_of).collect();
        return Err(issue(format!(
            "Ambiguous visible target; use its full path: {paths:?}"
        ))
        .into());
    }
    Ok(matches.into_iter().next())
}

fn resolve(window: &Window, target: &Target, actionable: bool) -> Result<Option<Point<Pixels>>> {
    if let Target::Point { x, y } = target {
        if !((0.0..1.0).contains(x) && (0.0..1.0).contains(y)) {
            return Err(
                issue("Point targets use fractions in [0, 1) of the current viewport").into(),
            );
        }
        let size = window.viewport_size();
        return Ok(Some(point(size.width * *x, size.height * *y)));
    }
    match find_visible(window, target)? {
        Some(el) if actionable && el.disabled() == Some(true) => {
            Err(issue("Target is disabled").into())
        }
        Some(el) => Ok(Some(el.bounds().center())),
        None => Ok(None),
    }
}
fn require(window: &Window, target: &Target) -> Result<Point<Pixels>> {
    resolve(window, target, true)?
        .ok_or_else(|| issue("No matching visible control; inspect the current frame first").into())
}

fn locate_pointer(window: &Window, target: &Target) -> Result<Point<Pixels>> {
    // A person can still move across a disabled control without clicking it.
    resolve(window, target, false)?.ok_or_else(|| {
        issue("No matching visible pointer target; inspect the current frame first").into()
    })
}

#[derive(Default)]
struct Input {
    pressed: bool,
    dropping: bool,
    tainted: bool,
    position: Option<Point<Pixels>>,
    images: u32,
    server_launch_choice: Option<tokio::sync::oneshot::Receiver<Option<crate::LaunchWindow>>>,
}

fn pointer(window: &Window, input: &Input) -> Result<Point<Pixels>> {
    let p = input
        .position
        .ok_or_else(|| issue("Move the window-local pointer first"))?;
    if !contains(window.viewport_size(), p) {
        return Err(issue("Pointer is outside the current viewport; move it before acting").into());
    }
    Ok(p)
}

fn position(p: Point<Pixels>) -> Value {
    json!({"x":f32::from(p.x),"y":f32::from(p.y)})
}

/// Replay one real input event; the timestamp is immediately before its trigger.
/// Pixel reading is never in between the trigger and the planned sample.
fn motion_action(
    w: &mut Window,
    cx: &mut App,
    input: &mut Input,
    action: &MotionAction,
) -> Result<Instant> {
    w.render_frame(cx);
    let at = match action {
        MotionAction::Click { target } => {
            let p = require(w, target)?;
            w.pointer_move(p, None, cx);
            w.pointer_down(p, MouseButton::Left, cx);
            let at = Instant::now();
            w.pointer_up(p, MouseButton::Left, cx);
            input.position = Some(p);
            at
        }
        MotionAction::Move { target } => {
            let p = locate_pointer(w, target)?;
            let at = Instant::now();
            w.pointer_move(p, None, cx);
            input.position = Some(p);
            at
        }
        MotionAction::Press { key } => {
            Keystroke::parse_with_os(key, cx.platform_info().os)
                .map_err(|error| issue(error.to_string()))?;
            let at = Instant::now();
            w.press(key, cx);
            at
        }
    };
    Ok(at)
}

fn page_name(page: Page) -> &'static str {
    match page {
        Page::Player => "home",
        Page::Library => "instances",
        Page::Java => "java",
        Page::Diagnostics => "diagnostics",
        Page::Settings => "settings",
        Page::Manage => "instance",
        Page::Resources => "resources",
        Page::Catalog => "catalog",
        Page::Transfers => "transfers",
        Page::Operator => "operator",
    }
}

fn inspection(
    w: &Window,
    page: Page,
    input: &Input,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<Value> {
    let limit = limit.unwrap_or(80);
    if !(1..=200).contains(&limit) || query.as_ref().is_some_and(|q| q.chars().count() > 120) {
        return Err(
            issue("Inspect requires limit 1..=200 and a query of at most 120 characters").into(),
        );
    }
    let needle = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    let size = w.viewport_size();
    let mut count = 0;
    let mut elements = Vec::new();
    for el in w
        .elements()
        .into_iter()
        .filter(|el| el.visible() && contains(size, el.bounds().center()))
    {
        let id = el.path().last().map(ToString::to_string);
        let role = el.role().map(|r| format!("{r:?}"));
        if needle.as_ref().is_some_and(|q| {
            ![el.label(), id.as_deref(), role.as_deref()]
                .into_iter()
                .flatten()
                .any(|value| value.to_lowercase().contains(q))
        }) {
            continue;
        }
        count += 1;
        if elements.len() >= limit {
            continue;
        }
        let bounds = el.bounds();
        elements.push(json!({
            "path":path_of(&el), "id":id, "label":el.label(), "role":role,
            "disabled":el.disabled(), "checked":el.checked(), "expanded":el.expanded(), "selected":el.selected(),
            "bounds":{"x":f32::from(bounds.origin.x),"y":f32::from(bounds.origin.y),
                      "width":f32::from(bounds.size.width),"height":f32::from(bounds.size.height)},
        }));
    }
    Ok(json!({
        "page":page_name(page), "active":w.is_window_active(),
        "pointer": input.position.map(position), "pressed":input.pressed,
        "viewport":{"width":f32::from(size.width),"height":f32::from(size.height),"scale":w.scale_factor()},
        "query":needle, "matching":count, "truncated":count>elements.len(), "elements":elements,
    }))
}

fn query_is_catalog(value: &Value) -> bool {
    value["query"]
        .as_str()
        .is_some_and(|q| q.starts_with("查看项目：回放项目"))
}

fn describe() -> Value {
    json!({
        "protocol":1, "backend":"gpui", "scope":"hidden fixture window only; not an OS sandbox",
        "workflow":"inspect current controls or take a screenshot, pick an action, then inspect or wait for the result",
        "actions":[
            {"op":"file_drop","required":["action"],"optional":["names"],"purpose":"enter, submit, cancel or replay a Windows shell file drop (shell) from this session's drop-samples folder"},
            {"op":"preview_core_motion","required":["enabled"],"purpose":"Animate the decorative operator block inside the hidden replay window"},
            {"op":"preview_inventory_motion","required":["enabled"],"purpose":"Use window-local mouse events to drive the hidden avatar, observing the system motion setting"},
            {"op":"preview_memory_pressure","purpose":"Apply one low-memory sample to the fixture only"},
            {"op":"inspect","optional":["query","limit"],"purpose":"Discover current visible controls by label, role or ID"},
            {"op":"move","required":["target"]},
            {"op":"sweep","required":["to","ms","steps"],"purpose":"Move over time; no button unless down was sent"},
            {"op":"click","required":["target"]}, {"op":"down"}, {"op":"up"},
            {"op":"scroll","required":["dx","dy"]}, {"op":"press","required":["key"]}, {"op":"type","required":["text"]},
            {"op":"wait_for","required":["target","timeout_ms"],"optional":["state","absent"],
             "states":["visible","absent","disabled","checked","unchecked","selected","unselected","expanded","collapsed"]},
            {"op":"pause","required":["ms"]}, {"op":"resize","required":["width","height"]},
            {"op":"screenshot","optional":["samples"],"purpose":"Up to 32 [x,y] logical points in this window, returned as RGBA"},
            {"op":"timeline","required":["events"],"optional":["lateness_ms"],"purpose":"Timed window input and state/paint probes in one uninterrupted run; no screenshots"},
            {"op":"sample_motion","required":["trigger","reset","times_ms"],"optional":["reset_ms"],"purpose":"Repeatable timed samples, not continuous recording"},
            {"op":"close"}
        ],
        "target_examples":[
            {"by":"label","name":"游戏库","role":"Button"}, {"by":"id","id":"instance-library"},
            {"by":"path","path":["a","b"]}, {"by":"point","x":0.5,"y":0.5}
        ],
        "limits":{"wait_ms":5000,"screenshots":MAX_SCREENSHOTS,"commands":MAX_COMMANDS,"idle_seconds":60}
    })
}
fn emit(log: &mut File, value: &Value) -> Result<()> {
    let line = serde_json::to_string(value)?;
    writeln!(log, "{line}")?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{line}")?;
    stdout.flush()?;
    Ok(())
}

enum Line {
    Json(Vec<u8>),
    Error(String),
}

fn read_stdin() -> Result<tokio::sync::mpsc::Receiver<Line>> {
    use io::{BufRead as _, Read as _};
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    std::thread::Builder::new()
        .name("ylmcl-agent-stdin".into())
        .spawn(move || {
            let mut source = io::stdin().lock();
            loop {
                let mut line = Vec::new();
                match (&mut source)
                    .take((MAX_LINE + 1) as u64)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) => break,
                    Ok(_) if line.len() > MAX_LINE => {
                        let _ = tx.blocking_send(Line::Error(
                            "Input line exceeds 16 KiB; closing session".into(),
                        ));
                        break;
                    }
                    Ok(_) => {
                        if tx.blocking_send(Line::Json(line)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Line::Error(e.to_string()));
                        break;
                    }
                }
            }
        })?;
    Ok(rx)
}

impl Driver {
    pub(super) async fn agent(&mut self, cx: &mut AsyncApp, output: &Path) -> Result<()> {
        let mut log = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output.join("agent.ndjson"))?;
        let mut rx = read_stdin()?;
        let mut input = Input::default();
        let initial = self.update(cx, |w, cx| {
            w.render_frame(cx);
            Ok(page_name(self.desktop.read(cx).page))
        })?;
        emit(
            &mut log,
            &json!({"event":"ready","protocol":1,"backend":"gpui","page":initial}),
        )?;
        for sequence in 1..=MAX_COMMANDS {
            let line = tokio::select! {
                line = rx.recv() => line,
                _ = cx.background_executor().timer(Duration::from_secs(60)) => {
                    emit(&mut log, &json!({"event":"idle_timeout"}))?;
                    return Ok(());
                }
            };
            let Some(line) = line else {
                return Ok(());
            };
            let line = match line {
                Line::Json(line) => line,
                Line::Error(error) => {
                    emit(&mut log, &json!({"id":null,"ok":false,"error":error}))?;
                    return Ok(());
                }
            };
            let request: Request = match serde_json::from_slice(&line) {
                Ok(request) => request,
                Err(error) => {
                    emit(
                        &mut log,
                        &json!({"id":null,"ok":false,"error":error.to_string()}),
                    )?;
                    continue;
                }
            };
            let start = Instant::now();
            let id = request.id;
            if matches!(request.action, Action::Close) {
                emit(
                    &mut log,
                    &json!({"id":id,"ok":true,"result":{"closing":true}}),
                )?;
                return Ok(());
            }
            let response = match self.act(cx, &mut input, output, request.action).await {
                Ok(value) => {
                    json!({"id":id,"ok":true,"elapsed_ms":start.elapsed().as_millis(),"result":value})
                }
                Err(error) => {
                    json!({"id":id,"ok":false,"elapsed_ms":start.elapsed().as_millis(),"error":error.to_string()})
                }
            };
            emit(&mut log, &response)?;
            if sequence == MAX_COMMANDS {
                emit(&mut log, &json!({"event":"command_limit"}))?;
            }
        }
        Ok(())
    }

    async fn act(
        &self,
        cx: &mut AsyncApp,
        input: &mut Input,
        output: &Path,
        action: Action,
    ) -> Result<Value> {
        if input.tainted {
            return Err(issue(
                "An interrupted gesture left a button pressed; close this fixture session",
            )
            .into());
        }
        match action {
            Action::Resize { width, height } => {
                if input.pressed || !(900..=1600).contains(&width) || !(620..=1000).contains(&height) {
                    return Err(issue("Resize needs a released pointer, width 900–1600, height 620–1000 logical pixels").into());
                }
                let (hwnd, scale) = self.update(cx, |w, _| {
                    let raw = HasWindowHandle::window_handle(w)?;
                    let RawWindowHandle::Win32(handle) = raw.as_raw() else {
                        return Err(issue("Expected a Windows replay handle").into());
                    };
                    Ok((handle.hwnd.get(), w.scale_factor()))
                })?;
                super::native::resize_hidden(hwnd, scale, width, height)?;
                input.position = None;
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    let size = self.update(cx, |w, cx| {
                        w.render_frame(cx);
                        Ok([f32::from(w.viewport_size().width), f32::from(w.viewport_size().height)])
                    })?;
                    if (size[0] - width as f32).abs() <= 2.0 && (size[1] - height as f32).abs() <= 2.0 {
                        return Ok(json!({"width":size[0],"height":size[1],"scale":scale}));
                    }
                    if Instant::now() >= deadline {
                        return Err(issue(format!("Requested viewport did not settle; observed {} × {}", size[0], size[1])).into());
                    }
                    cx.background_executor().timer(Duration::from_millis(25)).await;
                }
            }
            Action::Pause { ms } => {
                if ms > 5_000 { return Err(issue("Pause exceeds 5000 ms").into()); }
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                Ok(json!({}))
            }
            Action::Describe => Ok(describe()),
            Action::PreviewCataloguePark => self.update(cx, |w, cx| {
                self.desktop.update(cx, |s, cx| {
                    if s.page != Page::Resources {
                        return Err(issue("Open a resource list first").into());
                    }
                    crate::session_window::park_lists(s, cx);
                    let visit = s.resources.as_ref().ok_or_else(|| issue("No resource visit"))?;
                    let parked = visit.read(cx).replay_status(w);
                    s.manage_resources(true, cx);
                    s.manage_resources(false, cx);
                    cx.notify();
                    Ok(parked)
                })
            }),
            Action::FileDrop{names,action:files::Phase::Shell}=>{
                if input.pressed||input.dropping||names.len()!=1 {
                    return Err(issue("Shell replay needs one sample and a free pointer").into());
                }
                let path=files::sample_root(output,&names)?.join(&names[0]);
                let hwnd=self.update(cx,|w,cx|{
                    if w.is_window_active()||cx.has_active_drag(){return Err(issue("Only idle, inactive test windows accept shell files").into())}
                    w.render_frame(cx);
                    let raw=HasWindowHandle::window_handle(w)?;
                    let RawWindowHandle::Win32(handle)=raw.as_raw() else{return Err(issue("Expected Windows").into())};
                    Ok(handle.hwnd.get())
                })?;
                gpui_windows::replay_file_drop(hwnd,&path)?;
                Ok(json!({"shell_copy":true}))
            }
            Action::FileDrop{names,action}=>self.update(cx,|w,cx|{
                files::dispatch(w,cx,input,output,names,action)
            }),
            Action::PreviewMemoryPressure => self.update(cx, |_, cx| {
                self.desktop.update(cx, |s, cx| s.apply_capacity(false, Some((16384, 512)), cx));
                Ok(json!({}))
            }),
            Action::PreviewCoreMotion { enabled }=>self.update(cx, |w,cx| {
                if w.is_window_active() {return Err(issue("Only a hidden replay accepts simulated hover").into())}
                cx.set_global(crate::command_core::Preview(enabled));
                w.refresh();
                Ok(json!({"reduced":cx.reduce_motion()}))
            }),
            Action::PreviewInventoryMotion { enabled }=>self.update(cx, |w,cx| {
                if w.is_window_active() {return Err(issue("Only a hidden replay accepts simulated hover").into())}
                cx.set_global(crate::portrait::ReplayPointer(enabled));
                w.refresh();
                Ok(json!({"reduced":cx.reduce_motion()}))
            }),
            Action::PreviewBackgroundNotice => self.update(cx, |w, cx| {
                crate::session_window::notify_background_work(w, cx);
                Ok(json!({}))
            }),
            Action::PreviewServerLaunchChoice => {
                let (choice, received) = crate::server::launch_choice::Choice::replay();
                self.update(cx, |w, cx| { choice.show(w, cx); Ok(()) })?;
                input.server_launch_choice = Some(received);
                Ok(json!({}))
            }
            Action::ServerLaunchChoiceResult => {
                let receiver = input.server_launch_choice.as_mut().ok_or_else(|| issue("No server choice preview"))?;
                match receiver.try_recv() {
                    Ok(value) => Ok(json!({"choice":value})),
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => Ok(json!({"pending":true})),
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => Ok(json!({"choice":null})),
                }
            }
            Action::Timeline { events, lateness_ms } => self.timeline(cx, input, events, lateness_ms).await,
            Action::WaitFor { target, absent, state, timeout_ms } => {
                if timeout_ms > 5_000 || matches!(target, Target::Point { .. }) || (absent && state.is_some()) {
                    return Err(issue("wait_for needs an element target, timeout_ms <= 5000, and state or absent, not both").into());
                }
                let state = state.unwrap_or(if absent { Condition::Absent } else { Condition::Visible });
                let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                loop {
                    let (visible, observed) = self.update(cx, |w, cx| {
                        w.render_frame(cx);
                        let element = find_visible(w, &target)?;
                        Ok((element.is_some(), state.observed(element.as_ref())))
                    })?;
                    if observed == Some(true) {
                        return Ok(json!({"visible":visible,"matched":true}));
                    }
                    if Instant::now() >= deadline {
                        return Err(issue(format!("Timed out waiting for {state:?}; visible={visible}, matched={observed:?}")).into());
                    }
                    cx.background_executor().timer(Duration::from_millis(25)).await;
                }
            }
            Action::Sweep { to, ms, steps } => {
                if !(1..=60).contains(&steps) || ms > 5_000 {
                    return Err(issue("Sweep needs 1–60 steps and ms <= 5000").into());
                }
                let (from, end) = self.update(cx, |w, cx| {
                    w.render_frame(cx);
                    Ok((pointer(w, input)?, locate_pointer(w, &to)?))
                })?;
                let started = Instant::now();
                for i in 1..=steps {
                    let deadline = started + Duration::from_millis(ms * u64::from(i) / u64::from(steps));
                    if let Some(rest) = deadline.checked_duration_since(Instant::now()) {
                        cx.background_executor().timer(rest).await;
                    }
                    let f = i as f32 / steps as f32;
                    let p = point(from.x + (end.x-from.x)*f, from.y + (end.y-from.y)*f);
                    self.update(cx, |w, cx| {
                        if !contains(w.viewport_size(), p) { return Err(issue("Viewport changed during sweep").into()); }
                        w.pointer_move(p, input.pressed.then_some(MouseButton::Left), cx);
                        input.position = Some(p);
                        Ok(())
                    })?;
                }
                Ok(json!({"position":position(end),"steps":steps,"pressed":input.pressed}))
            }
            Action::SampleMotion { trigger, reset, times_ms, reset_ms } => {
                if input.pressed || times_ms.is_empty() || times_ms.len() > 16
                    || times_ms.windows(2).any(|w| w[0] >= w[1])
                    || times_ms.last().is_some_and(|ms| *ms > 500)
                    || reset_ms > 500 || input.images + times_ms.len() as u32 > MAX_SCREENSHOTS
                {
                    return Err(issue("Motion needs a released pointer, up to 16 ascending times in 0..500 ms and reset_ms <= 500").into());
                }
                let mut frames = Vec::with_capacity(times_ms.len());
                for (i, target_ms) in times_ms.into_iter().enumerate() {
                    if i != 0 {
                        self.update(cx, |w, cx| motion_action(w, cx, input, &reset))?;
                        if reset_ms > 0 {
                            cx.background_executor().timer(Duration::from_millis(reset_ms)).await;
                        }
                    }
                    let action_at = self.update(cx, |w, cx| motion_action(w, cx, input, &trigger))?;
                    if let Some(rest) = (action_at + Duration::from_millis(target_ms)).checked_duration_since(Instant::now()) {
                        // An isolated retake, not a continuous playback: wait for
                        // this timestamp on the dedicated hidden GUI thread.
                        std::thread::sleep(rest);
                    }
                    let (actual_ms, png) = self.update(cx, |w, cx| {
                        w.render_frame(cx);
                        let measured = action_at.elapsed().as_secs_f64() * 1000.0;
                        Ok((measured, w.render_to_image()?))
                    })?;
                    frames.push(self.store_frame(cx, input, output, png, json!({"target_ms":target_ms,"actual_ms":actual_ms})).await?);
                }
                Ok(json!({"method":"independent_retakes","frames":frames}))
            }
            Action::Screenshot { samples } => {
                if input.images >= MAX_SCREENSHOTS { return Err(issue("Screenshot limit reached").into()); }
                if samples.len() > 32 { return Err(issue("Too many sample points").into()); }
                let (image, scale) = self.update(cx, |w, cx| {
                    w.render_frame(cx);
                    w.render_to_image().map(|image| (image, w.scale_factor()))
                })?;
                let mut pixels = Vec::with_capacity(samples.len());
                for [x, y] in samples {
                    let (x, y) = (x * scale, y * scale);
                    if !(0.0..image.width() as f32).contains(&x) || !(0.0..image.height() as f32).contains(&y) {
                        return Err(issue("Sample point outside this window").into());
                    }
                    pixels.push(image.get_pixel(x as u32, y as u32).0);
                }
                let mut result = self.store_frame(cx, input, output, image, Value::Null).await?;
                if !pixels.is_empty() { result["samples"] = json!(pixels); }
                Ok(result)
            }
            other => self.update(cx, |w, cx| {
                w.render_frame(cx);
                match other {
                    Action::Inspect { query, limit } => {
                        use gpui_kit::component::WindowExt as _;
                        let notifications = w.notifications(cx).len();
                        let dialog=w.has_active_dialog(cx);
                        let sheet=w.has_active_sheet(cx);
                        let desktop = self.desktop.read(cx);
                        let mut value = inspection(w, desktop.page, input, query, limit)?;
                        value["notifications"] = json!(notifications);
                        if value["query"].as_str()==Some("intake"){
                            value["intake"]=json!({
                                "pending":desktop.intake.pending(),
                                "drag":cx.has_active_drag(),
                                "suite":desktop.modules.read(cx).installed(),
                                "dialog":dialog,
                                "sheet":sheet,
                                "tasks":desktop.service.active_downloads().tasks.len()
                            });
                        }
                        if value["query"].as_str()==Some("operator-stage"){
                            value["operator"]=desktop.operator.as_ref().map(|s|s.read(cx).replay_status(cx)).unwrap_or(serde_json::Value::Null);
                        }
                        if value["query"].as_str()==Some("player-stage"){
                            value["portrait"]=desktop.portrait.read(cx).inventory_probe();
                            let [lists, identity]=desktop.home_selection.read_counts();
                            value["managed"]=json!(desktop.manager.as_ref().map(|m|m.read(cx).instance_id()));
                            value["shelf_reads"]=json!({"library":lists,"identity":identity});
                            if let Some(text)=&cx.global::<crate::launch_feedback::TestClipboard>().0 {
                                value["launchCopy"]=json!({"witness":text.contains("YLMCL-WITNESS-EXIT"), "masked": !text.contains("FAKE-DO-NOT-COPY") && !text.contains("TEST-REDACTION-ONLY"), "error":text.contains("required library is missing")});
                            }
                            value["busy"]=json!(desktop.home_selection.is_reading() || desktop.starting_install || desktop.game_launch.active());
                            let prefs=cx.global::<crate::preferences::Preferences>();
                            value["effects"]=json!({"preference":prefs.effects,"rich":prefs.effects.rich(prefs.resources),"reduced":cx.reduce_motion(),"manual":prefs.reduce_motion,"color":prefs.color,"biome":prefs.biome,"classic":prefs.classic_valley,"resources":prefs.resources});
                            value["selected"]=json!(desktop.shelf.as_ref().and_then(|s|s.current()).map(|r| r.instance.id.clone()));
                        }
                        if value["query"].as_str() == Some("resource-lifecycle") {
                            value["resources"] = json!({
                                "mode": crate::resource_policy::Mode::selected(cx),
                                "capacity_reads": desktop.retention.capacity_reads,
                                "task_reads": desktop.transfers.as_ref().map(|v| v.read(cx).reads),
                                "detail_reads": desktop.transfers.as_ref().map(|v| v.read(cx).detail_reads),
                                "library": desktop.library_rows.populated(),
                                "inventory": desktop.portrait.read(cx).inventory_cached(),
                                "valley": desktop.home_scene.read(cx).cached_valley(cx),
                                "transfers": desktop.transfers.as_ref().is_some_and(|t| t.read(cx).cached()),
                                "gallery": crate::catalog_art::existing(cx).is_some_and(|g| g.read(cx).resident()),
                            });
                        }
                        let catalogue_probe = value["query"].as_str() == Some("catalogue-lifecycle");
                        if (catalogue_probe || (desktop.page == Page::Resources && query_is_catalog(&value)))
                            && let Some(view) = &desktop.resources {
                            value["catalog"] = view.read(cx).replay_status(w);
                        }
                        if value["query"].as_str()==Some("player-stage") && desktop.page==Page::Player {
                            let sky=desktop.home_scene.read(cx).current_valley();
                            value["sky_ready"]=json!(sky.map(|image|image.prime_decode(cx)));
                        }
                        return Ok(value);
                    }
                    Action::Click { target } => {
                        if input.pressed { return Err(issue("Release the held button before clicking").into()); }
                        let p = require(w, &target)?;
                        w.pointer_move(p, None, cx);
                        w.pointer_down(p, MouseButton::Left, cx);
                        w.pointer_up(p, MouseButton::Left, cx);
                        input.position = Some(p);
                    }
                    Action::Move { target } => {
                        let p = locate_pointer(w, &target)?;
                        w.pointer_move(p, input.pressed.then_some(MouseButton::Left), cx);
                        input.position = Some(p);
                    }
                    Action::Down | Action::Up => {
                        let down = matches!(other, Action::Down);
                        if input.pressed == down { return Err(issue("Mouse button is already in the requested state").into()); }
                        let p = pointer(w, input)?;
                        if down { w.pointer_down(p, MouseButton::Left, cx); }
                        else { w.pointer_up(p, MouseButton::Left, cx); }
                        input.pressed = down;
                    }
                    Action::Scroll { dx, dy } => {
                        if !dx.is_finite() || !dy.is_finite() || dx.abs() > 2000. || dy.abs() > 2000. {
                            return Err(issue("Scroll deltas must be finite and within ±2000 logical pixels").into());
                        }
                        let p = pointer(w, input)?;
                        w.dispatch_event(ScrollEvent {
                            position: p,
                            delta: ScrollDelta::Pixels(point(px(dx),px(dy))),
                            modifiers: w.modifiers(),
                            ..Default::default()
                        }.to_platform_input(), cx);
                        w.render_frame(cx);
                    }
                    Action::Press { key } => {
                        Keystroke::parse_with_os(&key, cx.platform_info().os)
                            .map_err(|error| issue(error.to_string()))?;
                        w.press(&key, cx);
                    }
                    Action::Type { text } => {
                        if text.chars().count() > 256 || text.chars().any(char::is_control) || w.focused(cx).is_none() {
                            return Err(issue("Type needs a focused control and at most 256 non-control characters").into());
                        }
                        w.input(&text, cx);
                    }
                    _ => unreachable!(),
                }
                Ok(json!({"position":input.position.map(position),"pressed":input.pressed}))
            }),
        }
    }
    async fn store_frame(
        &self,
        cx: &mut AsyncApp,
        input: &mut Input,
        output: &Path,
        image: image::RgbaImage,
        timing: Value,
    ) -> Result<Value> {
        let dimensions = image.dimensions();
        input.images += 1;
        let file = output.join(format!("agent-{:03}.png", input.images));
        let path = file.clone();
        cx.background_executor()
            .spawn(async move { write_png(&path, &image) })
            .await?;
        Ok(json!({"path":file,"width":dimensions.0,"height":dimensions.1,"timing":timing}))
    }
}
