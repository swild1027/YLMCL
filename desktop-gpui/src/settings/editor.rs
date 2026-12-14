pub(super) use super::fields::Kind;
use super::{fields::*, muted, section, title};
use crate::file_work::FileWork;
use crate::picker::{self, Choice, Field};
use gpui_kit::{
    assets::IconName,
    component::{
        ActiveTheme, Disableable, Icon, Selectable,
        button::{Button, ButtonGroup, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        slider::{Slider, SliderEvent, SliderState, SliderValue},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::runtime::Handle;
use ylmcl_app::AppService;
mod actions;
enum Control {
    Choice(picker::Picker),
    MemoryMode,
    Text {
        input: Entity<InputState>,
        slider: Option<Entity<SliderState>>,
        presets: Option<picker::Picker>,
    },
    Lines(Entity<TextareaState>),
}
const HEAP_PRESETS: [i32; 6] = [2, 4, 6, 8, 12, 16];
const SPEED_PRESETS: [u64; 6] = [1, 5, 10, 20, 50, 100];
const MIB: u64 = 1024 * 1024;
pub(crate) struct Editor {
    owner: Option<WeakEntity<crate::Desktop>>,
    batch: actions::Batch,
    kind: Kind,
    command_only: bool,
    svc: Arc<AppService>,
    files: FileWork,
    saved: Option<Record>,
    values: Values,
    controls: BTreeMap<&'static str, Control>,
    subs: Vec<Subscription>,
    hydrate: bool,
    busy: bool,
    error: Option<String>,
    notice: Option<&'static str>,
    open: BTreeMap<&'static str, crate::disclosure::Disclosure>,
    capacity: Option<Result<ylmcl_contract::HostMemoryCapacity, String>>,
    instance_preview: Option<Result<ylmcl_contract::VersionMemoryPreview, String>>,
    preview_request: u64,
}
pub(crate) struct LaunchOptionsSaved;
impl EventEmitter<LaunchOptionsSaved> for Editor {}

impl Editor {
    pub(super) fn new(
        kind: Kind,
        svc: Arc<AppService>,
        rt: Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_files(kind, svc, FileWork::Tokio(rt), cx)
    }

    fn with_files(
        kind: Kind,
        svc: Arc<AppService>,
        files: FileWork,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_mode(kind, svc, files, false, cx)
    }

    pub(crate) fn for_command_repair(
        instance: Option<String>,
        svc: Arc<AppService>,
        files: FileWork,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_mode(
            instance.map_or(Kind::Game, Kind::Instance),
            svc,
            files,
            true,
            cx,
        )
    }

    pub(crate) fn saved_java(
        &mut self,
        java: ylmcl_contract::JavaSelection,
        cx: &mut Context<Self>,
    ) {
        if let Some(Record::Instance(doc)) = &mut self.saved {
            doc.settings.java = java;
            cx.notify();
        }
    }
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    pub(super) fn refresh_unchanged(&mut self, cx: &mut Context<Self>) {
        if self
            .saved
            .as_ref()
            .is_none_or(|saved| saved.draft(&self.values).is_ok_and(|draft| &draft == saved))
        {
            self.load(cx);
        }
    }

    fn command_key(&self) -> &'static str {
        if matches!(self.kind, Kind::Instance(_)) {
            INSTANCE_PRE
        } else {
            PRE
        }
    }

    fn with_mode(
        kind: Kind,
        svc: Arc<AppService>,
        files: FileWork,
        command_only: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self {
            kind,
            command_only,
            svc,
            files,
            owner: None,
            batch: Default::default(),
            saved: None,
            values: Values::new(),
            controls: BTreeMap::new(),
            subs: vec![],
            hydrate: false,
            busy: false,
            error: None,
            notice: None,
            open: {
                let mut mark = crate::disclosure::Disclosure::default();
                mark.toggle(true);
                BTreeMap::from([("内存分配", mark)])
            },
            capacity: None,
            instance_preview: None,
            preview_request: 0,
        };
        s.load(cx);
        s
    }
    pub(crate) fn for_instance(
        owner: WeakEntity<crate::Desktop>,
        id: String,
        svc: Arc<AppService>,
        rt: Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut s = Self::new(Kind::Instance(id), svc, rt, cx);
        s.owner = Some(owner);
        s
    }

    fn refresh_instance_preview(&mut self, cx: &mut Context<Self>) {
        if self.command_only {
            return;
        }
        let Kind::Instance(id) = &self.kind else {
            return;
        };
        let Some(Record::Instance(doc)) = &self.saved else {
            return;
        };
        let draft = doc.draft(&self.values).map(|d| d.settings);
        self.instance_preview = None;
        let id = id.clone();
        let svc = self.svc.clone();
        self.preview_request = self.preview_request.wrapping_add(1);
        let ticket = self.preview_request;
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            if !view
                .update(cx, |s, _| s.preview_request == ticket)
                .unwrap_or(false)
            {
                return;
            }
            let task = files.run(move || {
                svc.draft_memory_preview(&id, &draft?)
                    .map_err(|e| e.message)
            });
            let r = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if s.preview_request == ticket {
                    s.instance_preview = Some(r);
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let kind = self.kind.clone();
        let command_only = self.command_only;
        let t = self.files.run(move || {
            let r = kind.read(&svc);
            let cap = (!command_only && matches!(kind, Kind::Game | Kind::Instance(_)))
                .then(|| svc.host_memory_capacity().map_err(|e| e.message));
            (r, cap)
        });
        cx.spawn(async move |v, cx| {
            let r = t.await;
            let _ = v.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok((Ok(item), cap)) => {
                        s.batch = Default::default();
                        s.values = item.fields();
                        s.saved = Some(item);
                        s.hydrate = true;
                        s.capacity = cap;
                        s.refresh_instance_preview(cx);
                    }
                    Ok((Err(e), _)) => s.error = Some(e),
                    Err(e) => s.error = Some(e.to_string()),
                };
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn set(&mut self, key: &'static str, val: String, cx: &mut Context<Self>) {
        if self.busy || self.values.get(key) == Some(&val) {
            return;
        }
        self.values.insert(key, val);
        if matches!(self.kind, Kind::Instance(_)) && !matches!(key, ONCE_MB | ONCE_JAVA) {
            self.refresh_instance_preview(cx);
        }
        self.error = None;
        self.notice = None;
        cx.notify()
    }
    fn limits(&self, key: &'static str) -> Option<(i32, i32)> {
        match key {
            MB => {
                let maximum = self.capacity.as_ref()?.as_ref().ok()?.max_fixed_mb;
                (maximum > 256).then_some((256, maximum))
            }
            LEVEL => Some((
                ylmcl_contract::CONCURRENCY_MIN as i32,
                ylmcl_contract::CONCURRENCY_MAX as i32,
            )),
            _ => None,
        }
    }

    fn set_number(
        &mut self,
        key: &'static str,
        value: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.values[key] == value {
            return;
        }
        let Control::Text { input, slider, .. } = &self.controls[key] else {
            return;
        };
        input.update(cx, |input, cx| input.set_value(value.clone(), w, cx));
        // Programmatic input replacement intentionally emits no Change.
        Self::sync_number(slider.as_ref(), self.limits(key), &value, w, cx);
        self.set(key, value, cx);
    }
    fn sync_number(
        slider: Option<&Entity<SliderState>>,
        limits: Option<(i32, i32)>,
        value: &str,
        w: &mut Window,
        cx: &mut App,
    ) {
        if let (Some(slider), Some((min, max)), Ok(n)) =
            (slider, limits, value.trim().parse::<i32>())
            && (min..=max).contains(&n)
            && slider.read(cx).value() != SliderValue::Single(n as f32)
        {
            slider.update(cx, |slider, cx| slider.set_value(n as f32, w, cx));
        }
    }
    fn bind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.hydrate {
            return;
        }
        self.hydrate = false;
        self.subs.clear();
        self.controls.clear();
        for (&key, value) in &self.values {
            if self.command_only && key != self.command_key() && key != WAIT {
                continue;
            }
            let options = options_for(key);
            let c = if matches!(key, MEMORY | INSTANCE_MEMORY) {
                Control::MemoryMode
            } else if !options.is_empty() {
                let p = picker::new(w, cx);
                picker::sync(
                    &p,
                    options
                        .iter()
                        .map(|(k, l)| {
                            Choice::new(
                                *k,
                                if key == GC
                                    && *k == "default"
                                    && matches!(self.kind, Kind::Instance(_))
                                {
                                    "跟随全局"
                                } else {
                                    *l
                                },
                                "",
                            )
                        })
                        .collect(),
                    Some(value),
                    w,
                    cx,
                );
                self.subs
                    .push(cx.subscribe(&p, move |s, _, ev: &picker::Confirm, cx| {
                        s.set(key, ev.0.clone(), cx)
                    }));
                Control::Choice(p)
            } else if matches!(key, JVM | ARGS) {
                let e = cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .rows(3)
                        .placeholder(if matches!(self.kind, Kind::Instance(_)) {
                            "每行一个参数"
                        } else {
                            "每行一个参数，留空使用默认值"
                        })
                        .default_value(value.clone())
                });
                self.subs
                    .push(cx.subscribe(&e, move |s, e, ev: &InputEvent, cx| {
                        if matches!(ev, InputEvent::Change) {
                            s.set(key, e.read(cx).value().to_string(), cx)
                        }
                    }));
                Control::Lines(e)
            } else {
                let hint = match key {
                    TARGET => "使用实例目录",
                    CACHE => "使用启动器缓存",
                    ONCE_MB | ONCE_JAVA => "留空沿用已保存的配置",
                    EXE => "选择本机 Java 可执行文件",
                    TITLE if matches!(self.kind, Kind::Instance(_)) => "留空跟随全局标题",
                    TITLE => "使用游戏原标题",
                    PRE => "不执行额外命令",
                    INSTANCE_PRE => "只在启动此实例时执行，留空则不执行实例命令",
                    AUTO_JOIN => "服务器地址，可带端口",
                    _ => "",
                };
                let e = cx.new(|cx| {
                    InputState::new(w, cx)
                        .placeholder(hint)
                        .default_value(value.clone())
                });
                let slider = self.limits(key).map(|(min, max)| {
                    let n = value.trim().parse::<i32>().unwrap_or(min).clamp(min, max);
                    let slider = cx.new(|_| {
                        SliderState::new()
                            .min(min as f32)
                            .max(max as f32)
                            .step(1.)
                            .default_value(n as f32)
                    });
                    self.subs
                        .push(cx.subscribe_in(&slider, w, move |s, _, event, w, cx| {
                            if let SliderEvent::Change(SliderValue::Single(n)) = event {
                                s.set_number(key, (*n as i32).clamp(min, max).to_string(), w, cx);
                            }
                        }));
                    slider
                });
                let range = slider.clone();
                self.subs
                    .push(cx.subscribe_in(&e, w, move |s, e, ev: &InputEvent, w, cx| {
                        if !s.busy && matches!(ev, InputEvent::Change) {
                            let value = e.read(cx).value().to_string();
                            Self::sync_number(range.as_ref(), s.limits(key), &value, w, cx);
                            s.set(key, value, cx);
                        }
                    }));
                let presets = (key == RATE).then(|| {
                    let picker = picker::new(w, cx);
                    self.subs.push(cx.subscribe_in(
                        &picker,
                        w,
                        |s, _, ev: &picker::Confirm, w, cx| {
                            s.set_number(RATE, ev.0.clone(), w, cx);
                        },
                    ));
                    picker
                });
                Control::Text {
                    input: e,
                    slider,
                    presets,
                }
            };
            self.controls.insert(key, c);
        }
    }
    pub(crate) fn rebind(&mut self) {
        self.hydrate = self.saved.is_some();
    }
    fn choose(&mut self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let file = matches!(key, EXE | ONCE_JAVA);
        let handle = w.window_handle();
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: file,
            directories: !file,
            multiple: false,
            prompt: Some(format!("选择{key}").into()),
        });
        cx.spawn(async move |view, cx| {
            let r = dialog
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(Some(paths)) => {
                        if let Some(p) = paths.into_iter().next() {
                            let val = p.to_string_lossy().into_owned();
                            s.set(key, val.clone(), cx);
                            if let Some(Control::Text { input: e, .. }) = s.controls.get(key) {
                                let e = e.clone();
                                cx.defer(move |cx| {
                                    let _ = handle.update(cx, |_, w, cx| {
                                        e.update(cx, |i, cx| i.set_value(val, w, cx))
                                    });
                                });
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn field_heading(key: &'static str, cx: &App) -> Div {
        let help = match key {
            MEMORY | INSTANCE_MEMORY => Some((
                "memory-help",
                "内存额度控制游戏可用的 Java 堆。游戏和电脑的总占用还包括其他开销。",
                "自动估算会考虑可用内存和模组数量。固定额度过高可能挤占系统空间。手写参数请核对下方实际采用的策略。",
            )),
            ISO | INSTANCE_ISOLATION => Some((
                "isolation-help",
                "隔离决定哪些版本独立使用存档、配置和模组目录。",
                "修改策略不会搬动原来的存档。切换后若找不到世界，请先核对实际的游戏目录。",
            )),
            PRE | INSTANCE_PRE => Some((
                "pre-command-help",
                "游戏启动前可运行一条你信任的本机命令。",
                "命令以你的权限执行。请确认来源和作用范围，尤其留意实例是否继承了全局命令。",
            )),
            GC => Some((
                "collector-help",
                "垃圾收集器负责回收 Java 堆中的空闲空间。",
                "可用策略取决于 Java 版本。手动填写其他垃圾收集参数时，先核对两处是否冲突。",
            )),
            FILE_CHECK => Some((
                "file-check-help",
                "控制启动前如何复核游戏文件。",
                "复核会增加读取量。它不能证明模组安全，也不会替代世界备份。",
            )),
            CACHE => Some((
                "cache-path-help",
                "下载缓存可复用已校验的文件，减少重复下载。",
                "更改位置后旧文件仍然留在原处。查看历史位置或预览缓存清理，请打开存储中心。",
            )),
            TARGET => Some((
                "target-help",
                "这是未单独指定目录的独立安装位置。",
                "更改这里不会搬动已有游戏。要调整新建游戏实例的保存目录，请使用存储中心。",
            )),
            CON => Some((
                "concurrency-help",
                "并发数影响同时传输的文件数量，过高也可能造成重试。",
                "想限制带宽时请使用传输限速。网络不稳定时可保留默认策略，观察下载任务的来源活动。",
            )),
            SMART | LOCAL_SMART => Some((
                "tuning-help",
                "根据游戏和运行环境准备额外的 Java 参数。",
                "只影响使用这项设置的启动，不能保证提高帧率。手动设置过 JVM 参数时，请核对实际采用的配置。",
            )),
            _ => None,
        };
        crate::ui::row()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(key))
            .children(help.map(|(id, why, scope)| crate::ui::explain(id, key, why, scope, cx)))
    }
    fn row(&self, key: &'static str, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut r = div()
            .min_w_0()
            .max_w(px(650.))
            .flex()
            .flex_col()
            .gap_1()
            .child(Self::field_heading(key, cx));
        match &self.controls[key] {
            Control::MemoryMode => {
                let options = options_for(key);
                let maximum = self
                    .capacity
                    .as_ref()
                    .and_then(|c| c.as_ref().ok())
                    .map(|c| c.max_fixed_mb);
                r = r
                    .child(
                        ButtonGroup::new("memory-policy")
                            .outline()
                            .children(options.iter().enumerate().map(|(i, (mode, name))| {
                                Button::new(("memory-mode", i))
                                    .label(*name)
                                    .selected(self.values[key] == *mode)
                                    .disabled(self.busy || (*mode == "fixed" && maximum.is_none()))
                            }))
                            .on_click(cx.listener(move |s, selected: &Vec<usize>, w, cx| {
                                if let Some((mode, _)) =
                                    selected.first().and_then(|i| options.get(*i))
                                {
                                    if *mode == "fixed"
                                        && let Some(maximum) = maximum
                                    {
                                        let prior =
                                            s.values[MB].trim().parse::<i32>().unwrap_or(4096);
                                        s.set_number(
                                            MB,
                                            prior.clamp(256, maximum.max(256)).to_string(),
                                            w,
                                            cx,
                                        );
                                    }
                                    s.set(key, (*mode).into(), cx);
                                }
                            })),
                    )
                    .child(muted(
                        match self.values[key].as_str() {
                            "default"=>"已手动指定的内存参数优先。未指定时，开启智能调优会自动估算，其他情况沿用默认额度。",
                            "inherit" => "沿用启动器默认值。以后修改默认内存，这个实例也会跟随。",
                            "fixed" => "拖动快速选额度，或直接输入精确的 MiB。",
                            _ => "启动时按可用内存和实例的 Mod 数量估算，同时为系统留出空间。",
                        },
                        cx,
                    ));
            }
            Control::Choice(p) => {
                r = r.child(
                    div()
                        .max_w(px(410.))
                        .h(px(36.))
                        .child(self.choice_field(key, p, w, cx)),
                )
            }
            Control::Text {
                input: e,
                slider,
                presets,
            } => {
                let pick = matches!(key, TARGET | CACHE | EXE | ONCE_JAVA);
                let rail = slider.as_ref().map(|slider| {
                    div()
                        .id(("number-slider", slider.entity_id()))
                        .min_w_0()
                        .flex_1()
                        .child(
                            Slider::new(slider)
                                .w_full()
                                .accessibility_label(format!("调节{key}"))
                                .disabled(self.busy),
                        )
                });
                let common = presets.as_ref().map(|presets| {
                    picker::sync(
                        presets,
                        SPEED_PRESETS
                            .iter()
                            .map(|n| Choice::new((n * MIB).to_string(), format!("{n} MiB/s"), ""))
                            .collect(),
                        Some(&self.values[key]),
                        w,
                        cx,
                    );
                    div().w(rems(9.)).flex_shrink_0().child(
                        Field::new(presets)
                            .accessibility_label("常用限速")
                            .placeholder("自定义")
                            .disabled(self.busy),
                    )
                });
                r = r.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .children(rail)
                        .children(common)
                        .child(
                            div()
                                .when(slider.is_some(), |d| d.w_24().flex_shrink_0())
                                .when(slider.is_none(), |d| d.min_w_0().flex_1())
                                .max_w(px(
                                    if matches!(key, MB | MIN | MAX | LEVEL | RATE | W | H) {
                                        210.
                                    } else {
                                        520.
                                    },
                                ))
                                .child(Input::new(e).id(key).aria_label(key).disabled(self.busy)),
                        )
                        .when(pick, |d| {
                            d.child(
                                Button::new(("browse", e.entity_id()))
                                    .outline()
                                    .label("浏览…")
                                    .accessibility_label(format!("选择{key}"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |s, _, w, cx| s.choose(key, w, cx))),
                            )
                        }),
                );
                if key == MB {
                    r = r.children(self.memory_presets(cx));
                }
            }
            Control::Lines(e) => r = r.child(Textarea::new(e).aria_label(key).disabled(self.busy)),
        }
        r
    }
    fn memory_presets(&self, cx: &Context<Self>) -> Option<Div> {
        let capacity = self.capacity.as_ref()?.as_ref().ok()?;
        let chosen = self.values[MB].trim().parse::<i32>().ok();
        let mut options = HEAP_PRESETS
            .into_iter()
            .filter(|gib| gib * 1024 <= capacity.max_fixed_mb)
            .peekable();
        let presets = options.peek().is_some().then(|| {
            div()
                .id("memory-presets")
                .role(Role::Group)
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(muted("常用额度", cx))
                .children(options.map(|gib| {
                    Button::new(("memory-preset", gib as usize))
                        .outline()
                        .label(format!("{gib} GiB"))
                        .selected(chosen == Some(gib * 1024))
                        .disabled(self.busy)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.set_number(MB, (gib * 1024).to_string(), w, cx)
                        }))
                }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(presets)
                .children(chosen.and_then(|n| {
                    if n > capacity.max_fixed_mb {
                        Some(
                            div()
                                .id("memory-limit-error")
                                .role(Role::Alert)
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(format!(
                                    "此额度超过本机上限 {} MiB。",
                                    capacity.max_fixed_mb
                                )),
                        )
                    } else if n > 0 && n as u64 > capacity.available_mb {
                        Some(
                            muted("超过读取时的可用内存。启动前可释放内存，或降低额度。", cx)
                                .id("memory-pressure-note"),
                        )
                    } else {
                        None
                    }
                })),
        )
    }
    fn choice_field(
        &self,
        key: &'static str,
        p: &picker::Picker,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        picker::sync(
            p,
            options_for(key)
                .iter()
                .map(|(k, l)| {
                    Choice::new(
                        *k,
                        if key == GC && *k == "default" && matches!(self.kind, Kind::Instance(_)) {
                            "跟随全局"
                        } else {
                            *l
                        },
                        "",
                    )
                })
                .collect(),
            self.values.get(key),
            w,
            cx,
        );
        Field::new(p).accessibility_label(key).disabled(self.busy)
    }

    fn policy_icon(name: IconName, cx: &App) -> Icon {
        Icon::from(name)
            .size(px(17.))
            .text_color(cx.theme().primary)
    }

    fn policy_line(
        name: &'static str,
        detail: impl Into<SharedString>,
        icon: IconName,
        control: impl IntoElement,
        cx: &App,
    ) -> Div {
        section(cx).p_4().child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(Self::policy_icon(icon, cx))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                                .child(muted(detail, cx)),
                        ),
                )
                .child(div().w(rems(16.)).max_w_full().h(px(36.)).child(control)),
        )
    }

    fn java_policy(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let Control::Choice(picker) = &self.controls[JAVA] else {
            unreachable!("Java strategy is a choice")
        };
        let detail = match self.values[JAVA].as_str() {
            "range" => "在指定版本范围内匹配 Java。",
            "path" => "使用你选择的本机 Java。",
            _ => "按游戏版本和加载器的要求匹配 Java。",
        };
        let pane = Self::policy_line(
            JAVA,
            detail,
            IconName::Cpu,
            self.choice_field(JAVA, picker, w, cx),
            cx,
        );
        let fields = match self.values[JAVA].as_str() {
            "range" => div().flex().flex_wrap().gap_3().children(
                [MIN, MAX].map(|key| div().w(rems(12.)).max_w_full().child(self.row(key, w, cx))),
            ),
            "path" => self.row(EXE, w, cx),
            _ => return pane,
        };
        pane.child(
            div()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
                .child(fields),
        )
    }

    fn instance_short_policies(&self, w: &mut Window, cx: &mut Context<Self>) -> [Div; 2] {
        let Control::Choice(isolation) = &self.controls[INSTANCE_ISOLATION] else {
            unreachable!("Directory isolation is a choice")
        };
        let Control::Text { input, .. } = &self.controls[AUTO_JOIN] else {
            unreachable!("A server address is text")
        };
        [
            Self::policy_line(
                INSTANCE_ISOLATION,
                match &self.saved {
                    Some(Record::Instance(doc)) if self.values[INSTANCE_ISOLATION] == "inherit" => {
                        let label = doc
                            .isolation
                            .and_then(|p| {
                                options_for(ISO)
                                    .iter()
                                    .find(|(k, _)| *k == p.as_str())
                                    .map(|(_, v)| *v)
                            })
                            .unwrap_or("未读取");
                        format!("全局策略：{label}。不移动已有存档。")
                    }
                    _ => "实例独立策略。更改不会移动现有存档。".to_string(),
                },
                IconName::FolderOpen,
                self.choice_field(INSTANCE_ISOLATION, isolation, w, cx),
                cx,
            ),
            Self::policy_line(
                AUTO_JOIN,
                "留空时不自动连接服务器。",
                IconName::Server,
                Input::new(input)
                    .id(AUTO_JOIN)
                    .aria_label(AUTO_JOIN)
                    .disabled(self.busy),
                cx,
            ),
        ]
    }

    fn group(
        &mut self,
        label: &'static str,
        summary: String,
        keys: &[&'static str],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mark = self.open.entry(label).or_default();
        let open = mark.open();
        let arrow = mark.arrow(w, cx);
        let icon = if matches!(self.kind, Kind::Game) {
            match label {
                "内存分配" => Some(IconName::MemoryStick),
                "游戏窗口" => Some(IconName::Monitor),
                "高级启动选项" => Some(IconName::SlidersHorizontal),
                _ => None,
            }
        } else {
            None
        };
        let (leading, trailing) = if let Some(icon) = icon {
            (Self::policy_icon(icon, cx).into_any_element(), Some(arrow))
        } else {
            (arrow.into_any_element(), None)
        };
        let mut pane = if matches!(self.kind, Kind::Game) {
            section(cx).p_4()
        } else {
            section(cx).p(px(14.))
        };
        pane = pane.child(
            Button::new(label)
                .ghost()
                .aria_expanded(open)
                .accessibility_label(label)
                .w_full()
                .h(px(42.))
                .when(matches!(self.kind, Kind::Game), |b| b.px_0())
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.open.entry(label).or_default().toggle(cx.reduce_motion());
                    cx.notify()
                }))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .when(matches!(self.kind, Kind::Game), |d| d.gap_3())
                        .child(leading)
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                        .child(div().flex_1())
                        .child(muted(summary, cx))
                        .children(trailing),
                ),
        );
        if open {
            if let Some(Record::Instance(doc)) = &self.saved
                && let Ok(draft) = doc.draft(&self.values)
                && let Some(info) = draft.summary(label)
            {
                pane = pane.child(muted(info, cx));
            }
            let mut fields = keys.iter().copied().peekable();
            while let Some(k) = fields.next() {
                let paired = match k {
                    MIN => Some(MAX),
                    W => Some(H),
                    _ => None,
                };
                if let Some(next) = paired
                    && fields.peek() == Some(&next)
                {
                    fields.next();
                    pane = pane.child(
                        div()
                            .max_w(rems(32.))
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .child(div().w(rems(12.)).max_w_full().child(self.row(k, w, cx)))
                            .child(div().w(rems(12.)).max_w_full().child(self.row(next, w, cx))),
                    );
                } else {
                    pane = pane.child(self.row(k, w, cx));
                    if k == GC {
                        let hint = match self.values[GC].as_str() {
                            "zgc" => {
                                "适合 Java 21 及以上、内存充裕的环境，优先缩短停顿。可能增加占用，不保证提高帧率。"
                            }
                            "g1" => "通用选择，适合较老的游戏或整合包。内存吃紧时优先试 G1。",
                            "unspecified" => "由所选 Java 或你填写的 JVM 参数决定。",
                            _ if matches!(self.kind, Kind::Instance(_)) => {
                                "保存后跟随全局 GC 策略，后续全局修改也会生效。"
                            }
                            _ => {
                                "不确定时跟随游戏推荐。G1 较省内存；分代 ZGC 更重视低停顿，适合内存充裕的设备。"
                            }
                        };
                        pane = pane.child(muted(hint, cx));
                    }
                    if matches!(k, SMART | LOCAL_SMART) {
                        let note = if k == LOCAL_SMART && self.values[GC] == "default" {
                            "GC 沿用全局策略。内存预估会随调优设置更新。"
                        } else if matches!(self.values[GC].as_str(), "g1" | "zgc") {
                            "优先采用手动选择的回收器，自动内存仍按负载估算。"
                        } else if self.values[GC] == "unspecified" {
                            "当前由 Java 或自定义参数接管 GC，智能调优不会追加回收参数。"
                        } else {
                            "优先采用游戏推荐的回收器。自动内存参考可用内存和已启用模组，不改变固定上限。"
                        };
                        pane = pane.child(muted(note, cx));
                    }
                }
            }
            if label == "高级启动选项"
                && self.saved.as_ref().is_some_and(|r| match r {
                    Record::Instance(i) => i
                        .defaults
                        .as_ref()
                        .is_ok_and(|d| d.pre_launch_command.is_some()),
                    _ => false,
                })
            {
                pane = pane.child(muted(
                    "若设置了全局启动前命令，会先执行全局命令，再执行本实例的命令。",
                    cx,
                ));
            }
            if label == "内存分配" {
                let note = if matches!(self.kind, Kind::Instance(_)) {
                    match &self.instance_preview {
                        Some(Ok(p)) => {
                            let chosen = if self.values[INSTANCE_MEMORY] == "fixed" {
                                self.values[MB].trim().parse::<i32>().ok()
                            } else {
                                Some(p.allocated_mb)
                            };
                            format!(
                                "物理内存 {} MiB · 当前可用 {} MiB · 分配{} · 固定上限 {} MiB",
                                p.capacity.total_mb,
                                p.capacity.available_mb,
                                chosen.map_or_else(|| "待输入".into(), |n| format!(" {n} MiB")),
                                p.capacity.max_fixed_mb
                            )
                        }
                        Some(Err(e)) => format!("无法读取实例内存预估：{e}"),
                        None => "正在读取实例内存预估…".into(),
                    }
                } else {
                    match &self.capacity {
                        Some(Ok(c)) => format!(
                            "本机物理内存 {} MiB · 当前可用 {} MiB · 固定额度上限 {} MiB",
                            c.total_mb, c.available_mb, c.max_fixed_mb
                        ),
                        Some(Err(e)) => format!("无法读取本机容量：{e}"),
                        None => String::new(),
                    }
                };
                pane = pane.child(muted(note, cx));
                if matches!(self.kind, Kind::Instance(_)) {
                    pane = pane.children(self.memory_share(cx));
                }
            }
            if keys.contains(&MIN) {
                pane = pane.child(muted("只选择同时满足游戏要求和此范围的 Java。", cx));
            }
            if keys.contains(&WINDOW) && self.values[WINDOW] == "launcher"
                || keys.contains(&INSTANCE_WINDOW) && self.values[INSTANCE_WINDOW] == "launcher"
            {
                pane = pane.child(muted(
                    "采用启动时桌面窗口的实际像素尺寸；没有桌面窗口时采用游戏默认尺寸。",
                    cx,
                ));
            }
        }
        pane
    }
    fn memory_share(&self, cx: &App) -> Option<Div> {
        let p = self.instance_preview.as_ref()?.as_ref().ok()?;
        let total = p.capacity.total_mb;
        if total == 0 {
            return None;
        }
        let free = p.capacity.available_mb.min(total);
        let used = total - free;
        let chosen = if self.values[INSTANCE_MEMORY] == "fixed" {
            self.values[MB].trim().parse::<u64>().ok()
        } else {
            Some(p.allocated_mb.max(0) as u64)
        };
        let ratio = |n| relative(n as f32 / total as f32);
        Some(
            div()
                .max_w(rems(35.))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .h_2()
                        .rounded_full()
                        .overflow_hidden()
                        .flex()
                        .bg(cx.theme().muted)
                        .child(
                            div()
                                .w(ratio(used))
                                .h_full()
                                .bg(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .w(ratio(chosen.unwrap_or(0).min(free)))
                                .h_full()
                                .bg(cx.theme().primary),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .gap_2()
                        .child(muted(format!("已使用 {used} / {total} MiB"), cx))
                        .child(muted(
                            chosen.map_or_else(
                                || "游戏分配待输入".into(),
                                |n| format!("游戏分配 {n} MiB"),
                            ),
                            cx,
                        )),
                ),
        )
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(old) = self.saved.clone() else {
            return;
        };
        let next = match old.draft(&self.values) {
            Ok(n) if n != old => n,
            Ok(_) => return,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.notice = None;
        self.error = None;
        let svc = self.svc.clone();
        let t = self.files.run(move || next.save(&old, &svc));
        cx.spawn(async move |view, cx| {
            let r = t.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match r {
                    Ok(n) => {
                        s.batch = Default::default();
                        s.values = n.fields();
                        s.saved = Some(n);
                        s.hydrate = true;
                        s.notice = Some("已保存。");
                        s.refresh_instance_preview(cx);
                        if s.command_only || matches!(s.kind, Kind::Instance(_)) {
                            cx.emit(LaunchOptionsSaved);
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn inherited_summary(&self, key: &'static str) -> String {
        let Some(Record::Instance(doc)) = &self.saved else {
            return self.summary(key);
        };
        let field = match key {
            INSTANCE_MEMORY => MEMORY,
            INSTANCE_WINDOW => WINDOW,
            _ => return self.summary(key),
        };
        if self.values[key] != "inherit" {
            return self.summary(key);
        }
        let Ok(defaults) = &doc.defaults else {
            return "跟随启动器 · 默认值未读取".into();
        };
        if field == MEMORY && defaults.memory.is_none() {
            return "跟随启动器 · 按启动配置解析".into();
        }
        let values = Record::Game(defaults.clone()).fields();
        let current = &values[field];
        let desc = if field == MEMORY && current == "fixed" {
            format!("{} MiB", values[MB])
        } else {
            options_for(field)
                .iter()
                .find(|(k, _)| *k == current)
                .map(|(_, label)| (*label).to_owned())
                .unwrap_or_else(|| current.clone())
        };
        format!("跟随启动器 · {desc}")
    }

    fn advanced_summary(&self, key: &'static str) -> String {
        if key == LOCAL_SMART
            && [JVM_MODE, GAME_MODE, LOCAL_PRIORITY]
                .iter()
                .any(|k| self.values[k] != "inherit")
        {
            return "含实例独立设置".into();
        }
        match self.values[GC].as_str() {
            "g1" => "G1".into(),
            "zgc" => "分代 ZGC".into(),
            "unspecified" => self.summary(GC),
            _ if key == LOCAL_SMART => match self.values[key].as_str() {
                "on" => "智能调优 · GC 跟随全局".into(),
                "off" => "智能调优关闭 · GC 跟随全局".into(),
                _ => "跟随全局".into(),
            },
            _ if self.values[key] == "on" => "智能调优 · 平衡".into(),
            _ => self.summary(GC),
        }
    }
    fn summary(&self, key: &'static str) -> String {
        options_for(key)
            .iter()
            .find(|(k, _)| self.values[key] == *k)
            .map(|(_, n)| n.to_string())
            .unwrap_or_default()
    }
}
impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bind(w, cx);
        let mut d = div().flex().flex_col().gap_3();
        let instance = matches!(self.kind, Kind::Instance(_));
        let (name, desc, save) = match self.kind {
            Kind::Game => (
                "游戏默认值",
                "这些是下一次启动的默认条件。为某个实例单独设过的项目，仍用它自己的值。",
                "保存游戏默认值",
            ),
            Kind::Isolation => (
                "默认版本隔离",
                "为未单独设置的实例选择默认目录布局，不会迁移现有存档。",
                "保存默认策略",
            ),
            Kind::Instance(_) => (
                "这份游戏的启动配置",
                "这些选项只影响当前实例。Java 和登录方式各自保存；更改隔离策略不会移动现有存档。",
                "保存实例设置",
            ),
            Kind::Downloads => (
                "游戏下载",
                "版本列表与安装文件可以使用不同来源。带宽和并发设置影响所有下载任务。",
                "保存下载偏好",
            ),
        };
        let save = if self.command_only {
            "保存并返回诊断"
        } else {
            save
        };
        let loaded = self.saved.is_some();
        if self.command_only {
            d = d.child(muted(
                if instance {
                    "只修改此实例的启动前命令。留空不会禁用已有的全局命令。"
                } else {
                    "此处是全局启动前命令，更改也会影响使用该命令的其他实例。"
                },
                cx,
            ));
            if loaded {
                let key = self.command_key();
                d = d.child(self.row(key, w, cx));
                if !self.values[key].trim().is_empty() {
                    d = d.child(self.row(WAIT, w, cx));
                }
            }
        } else if !instance {
            if !matches!(self.kind, Kind::Game | Kind::Downloads) {
                d = d.child(title(name));
            }
            d = d.child(muted(desc, cx));
        }
        if loaded && !self.command_only {
            match self.kind {
                Kind::Isolation => d = d.child(section(cx).child(self.row(ISO, w, cx))),
                Kind::Downloads => {
                    for (title_, keys) in [
                        ("下载来源", vec![FILE, LIST]),
                        ("带宽与并发", {
                            let mut ks = vec![CON];
                            if self.values[CON] == "fixed" {
                                ks.push(LEVEL)
                            }
                            ks.push(SPEED);
                            if self.values[SPEED] == "limited" {
                                ks.push(RATE)
                            }
                            ks
                        }),
                        ("文件位置", vec![TARGET, CACHE]),
                    ] {
                        let mut g = section(cx).child(title(title_));
                        if title_ == "下载来源" {
                            // These are independent policies; peers are easier to
                            // compare side by side, not as two unrelated sections.
                            g = g.child(div().flex().flex_wrap().gap_3().children(
                                keys.into_iter().map(|key| {
                                    div()
                                        .flex_1()
                                        .min_w(rems(16.))
                                        .max_w_full()
                                        .child(self.row(key, w, cx))
                                }),
                            ));
                        } else {
                            for k in keys {
                                g = g.child(self.row(k, w, cx));
                            }
                        }
                        d = d.child(g)
                    }
                }
                Kind::Instance(_) => {
                    let mut memory = vec![INSTANCE_MEMORY];
                    if self.values[INSTANCE_MEMORY] == "fixed" {
                        memory.push(MB);
                    }
                    let mut window = vec![INSTANCE_WINDOW];
                    if self.values[INSTANCE_WINDOW] == "sized" {
                        window.extend([W, H]);
                    }
                    window.push(TITLE);
                    let mut advanced = vec![LOCAL_SMART, LOCAL_PRIORITY, GC];
                    for (mode, key) in [(JVM_MODE, JVM), (GAME_MODE, ARGS)] {
                        advanced.push(mode);
                        if self.values[mode] == "custom" {
                            advanced.push(key);
                        }
                    }
                    advanced.push(INSTANCE_PRE);
                    if !self.values[INSTANCE_PRE].trim().is_empty() {
                        advanced.push(WAIT);
                    }
                    advanced.extend([MOD_UPDATES, FILE_CHECK]);
                    let default_error = self.saved.as_ref().and_then(|r| match r {
                        Record::Instance(doc) => doc.defaults.as_ref().err().cloned(),
                        _ => None,
                    });
                    d = d
                        .children(
                            default_error.map(|e| muted(format!("启动器默认值读取失败：{e}"), cx)),
                        )
                        .child(self.group(
                            "内存分配",
                            self.inherited_summary(INSTANCE_MEMORY),
                            &memory,
                            w,
                            cx,
                        ))
                        .child(self.group(
                            "游戏窗口",
                            self.inherited_summary(INSTANCE_WINDOW),
                            &window,
                            w,
                            cx,
                        ))
                        .children(self.instance_short_policies(w, cx))
                        .child(self.group(
                            "高级启动选项",
                            self.advanced_summary(LOCAL_SMART),
                            &advanced,
                            w,
                            cx,
                        ));
                }
                Kind::Game => {
                    d = d.child(self.java_policy(w, cx));
                    let mut ks = vec![MEMORY];
                    if self.values[MEMORY] == "fixed" {
                        ks.push(MB)
                    }
                    d = d.child(self.group("内存分配", self.summary(MEMORY), &ks, w, cx));
                    let mut ks = vec![WINDOW];
                    if self.values[WINDOW] == "sized" {
                        ks.extend([W, H])
                    }
                    ks.push(TITLE);
                    d = d.child(self.group("游戏窗口", self.summary(WINDOW), &ks, w, cx));
                    let mut ks = vec![SMART, PRIORITY, GC, JVM, ARGS, PRE];
                    if !self.values[PRE].is_empty() {
                        ks.push(WAIT)
                    }
                    d = d.child(self.group(
                        "高级启动选项",
                        self.advanced_summary(SMART),
                        &ks,
                        w,
                        cx,
                    ));
                }
            }
        }
        let draft = self.saved.as_ref().map(|s| s.draft(&self.values));
        let dirty = match (&self.saved, &draft) {
            (Some(base), Some(Ok(n))) => base != n,
            (_, Some(Err(_))) => true,
            _ => false,
        };
        let err = self.error.clone().or_else(|| draft.and_then(Result::err));
        d = d.children(err.map(|e| div().text_sm().text_color(cx.theme().danger).child(e)));
        let reload = if dirty {
            "舍弃草稿并重新读取"
        } else {
            "重新读取设置"
        };
        let body = if instance || self.command_only {
            // Instance details already own the page scroll; do not nest a second one.
            div().w_full().flex().flex_col().gap_2().child(d)
        } else {
            div().size_full().min_h_0().flex().flex_col().gap_2().child(
                div()
                    .id("settings-form-scroll")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(d),
            )
        };
        body.child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
                .child(muted(
                    if self.busy {
                        "正在处理…"
                    } else if dirty {
                        "尚未保存"
                    } else {
                        self.notice.unwrap_or(if loaded {
                            "当前配置"
                        } else {
                            "未读取设置"
                        })
                    },
                    cx,
                ))
                .child(div().flex_1())
                .child(
                    Button::new("read-settings")
                        .ghost()
                        .label(reload)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.load(cx))),
                )
                .when(loaded, |d| {
                    d.child(
                        Button::new(save)
                            .primary()
                            .label(save)
                            .disabled(self.busy || !dirty)
                            .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                    )
                }),
        )
        .when(instance && loaded && !self.command_only, |d| {
            d.child(self.actions(dirty, w, cx))
        })
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Control, Editor, FileWork, JAVA, Kind, MB, TITLE};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::{Root, slider::SliderValue},
        point, px, size,
        test::{TestAppContextExt, TestQueryExt, TestWindowExt},
    };
    use std::{sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    use ylmcl_contract::{CreateInstanceRequest, GetVersionSettingsRequest, MemorySetting};

    #[gpui_kit::test]
    async fn fixed_memory_pairs_pointer_keyboard_exact_text_and_presets(cx: &mut TestAppContext) {
        let fixture = tempfile::tempdir().unwrap();
        let service = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(fixture.path().to_owned()),
                ..Default::default()
            })
            .unwrap(),
        );
        let maximum = service.host_memory_capacity().unwrap().max_fixed_mb;
        // Real host envelope; choose an intentionally non-preset value.
        let exact = if maximum >= 4097 { 4097 } else { 513 };
        let before = service.launch_defaults().unwrap();
        let mut defaults = before.clone();
        defaults.memory = Some(MemorySetting::Fixed { megabytes: 512 });
        service.save_launch_defaults(defaults, before).unwrap();
        cx.update(gpui_kit::init);
        let mut view = None;
        let window = cx.open_window(size(px(920.), px(960.)), |w, cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            let panel = cx.new(|cx| Editor::with_files(Kind::Game, service.clone(), files, cx));
            view = Some(panel.clone());
            Root::new(panel, w, cx)
        });
        let view = view.unwrap();
        let limit = Duration::from_secs(4);
        let label = format!("调节{MB}");
        cx.wait_for(window.into(), limit, |w, _| {
            w.try_find_by_label(&label).is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            assert!(
                w.try_find_by_label(JAVA)
                    .is_some_and(|control| control.visible())
            );
            assert!(w.try_find_by_label("游戏 Java 策略").is_none());
            let rail = w.find_by_label(&label);
            let id = rail.path().last().unwrap().clone();
            let center = rail.bounds().center();
            let start = point(
                rail.bounds().origin.x + rail.bounds().size.width * 0.25,
                center.y,
            );
            let stop = point(
                rail.bounds().origin.x + rail.bounds().size.width * 0.40,
                center.y,
            );
            w.click_at(id, start - rail.bounds().origin, cx);
            w.drag(start, stop, cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            assert_ne!(w.find(MB).value(), Some("512"));
            let rail = w.find_by_label(&label);
            let id = rail.path().last().unwrap().clone();
            w.click(id, cx);
            w.press("right", cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.click(MB, cx);
            w.press("ctrl-a", cx);
            w.input(&exact.to_string(), cx);
        })
        .unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            let Control::Text {
                slider: Some(slider),
                ..
            } = &view.read(cx).controls[MB]
            else {
                panic!("missing memory slider");
            };
            assert_eq!(slider.read(cx).value(), SliderValue::Single(exact as f32));
            assert_eq!(w.find(MB).value(), Some(exact.to_string().as_str()));
        })
        .unwrap();
        assert_eq!(
            service.launch_defaults().unwrap().memory,
            Some(MemorySetting::Fixed { megabytes: 512 })
        );
        if maximum >= 2048 {
            cx.update_window(window.into(), |_, w, cx| {
                w.click(("memory-preset", 2usize), cx)
            })
            .unwrap();
            cx.update_window(window.into(), |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(w.find(MB).value(), Some("2048"));
                let Control::Text {
                    slider: Some(slider),
                    ..
                } = &view.read(cx).controls[MB]
                else {
                    panic!("missing memory slider");
                };
                assert_eq!(slider.read(cx).value(), SliderValue::Single(2048.));
            })
            .unwrap();
            cx.update_window(window.into(), |_, w, cx| {
                w.click(MB, cx);
                w.press("ctrl-a", cx);
                w.input(&exact.to_string(), cx);
            })
            .unwrap();
        }
        cx.update_window(window.into(), |_, w, cx| w.click("保存游戏默认值", cx))
            .unwrap();
        cx.wait_for(window.into(), limit, |_, _| {
            service.launch_defaults().unwrap().memory
                == Some(MemorySetting::Fixed { megabytes: exact })
        })
        .await;
    }

    #[gpui_kit::test]
    async fn instance_launch_form_saves_the_intended_instance(cx: &mut TestAppContext) {
        let fixture = tempfile::tempdir().unwrap();
        let service = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(fixture.path().to_owned()),
                ..AppConfig::default()
            })
            .unwrap(),
        );
        let create = |name: &str| {
            service
                .create_instance(CreateInstanceRequest {
                    name: name.into(),
                    version: "1.20.1".into(),
                    components: vec![],
                    source: None,
                    java: None,
                    player_name: None,
                    memory_mb: None,
                })
                .unwrap()
                .id
        };
        let id = create("待编辑实例");
        let other = create("保持原样");
        let tested_id = id.clone();
        let svc = service.clone();
        let files = cx.update(|cx| FileWork::Headless(cx.background_executor().clone()));
        cx.update(gpui_kit::init);
        let window = cx.open_window(size(px(960.), px(940.)), |w, cx| {
            let panel = cx.new(|cx| Editor::with_files(Kind::Instance(tested_id), svc, files, cx));
            Root::new(panel, w, cx)
        });
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("游戏窗口").is_some_and(|r| r.visible())
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click("游戏窗口", cx);
            w.click(TITLE, cx);
            w.input("Local title", cx);
            assert_eq!(w.find(TITLE).value(), Some("Local title"));
        })
        .unwrap();
        // Input change notifications are delivered after the enclosing
        // window update releases its borrow, before a separate mouse event.
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("保存实例设置")
                .is_some_and(|b| b.disabled() != Some(true))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("保存实例设置", cx))
            .unwrap();
        let read = |id: &str| {
            service
                .version_settings(&GetVersionSettingsRequest {
                    instance_id: id.into(),
                })
                .unwrap()
                .settings
        };
        cx.wait_for(window.into(), Duration::from_secs(4), |_, _| {
            read(&id).window_title.as_deref() == Some("Local title")
        })
        .await;
        assert!(read(&id).window.is_none());
        assert!(read(&other).window_title.is_none());

        // Round-trip all three states through the actual instance document.
        let saved = read(&id);
        let mut independent = saved.clone();
        independent.jvm_arguments = Some(vec![]);
        independent.game_arguments = Some(vec!["--demo".into()]);
        service
            .save_instance_launch_options(&id, &saved, &independent)
            .unwrap();
        assert_eq!(read(&id), independent);
        service
            .save_instance_launch_options(&id, &independent, &saved)
            .unwrap();
        assert_eq!(read(&id), saved);

        // A stale multi-target preview cannot overwrite a later value.
        let base = read(&other);
        let mut concurrent = base.clone();
        concurrent.window = Some(ylmcl_contract::GameWindow::Fullscreen);
        service
            .save_instance_launch_options(&other, &base, &concurrent)
            .unwrap();
        let mut planned = base.clone();
        planned.window = Some(ylmcl_contract::GameWindow::Maximized);
        assert!(
            service
                .save_instance_launch_options(&other, &base, &planned)
                .is_err()
        );
        assert_eq!(read(&other), concurrent);
    }
}
