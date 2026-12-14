//! One draft per local registration, shared by the visual and raw controls.
//! The signed manager owns credentials, persisted preferences and execution.
use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};
use ylmcl_app::AppService;
use ylmcl_contract::{
    HostMemoryCapacity, JvmPolicy, MEMORY_MIN_MB, ProcessPriority,
    server_jvm::{self, Heap},
};

const MIN: u64 = MEMORY_MIN_MB as u64;
const BYTES_PER_MIB: u64 = 1024 * 1024;

fn from_preferences(prefs: &Value) -> Result<String, String> {
    if !prefs.is_object() {
        return Err("管理器返回的启动偏好格式无效。".into());
    }
    match prefs.get("jvmArgs") {
        Some(Value::String(source)) => Ok(source.clone()),
        None | Some(Value::Null) => Ok(format!(
            "-Xmx{}M",
            prefs["memoryMib"].as_u64().unwrap_or(1024)
        )),
        _ => Err("管理器返回的 JVM 参数格式无效。".into()),
    }
}

fn save_options(
    b: &Binding,
    expected: &str,
    source: &str,
    previous: Option<JvmPolicy>,
    next: JvmPolicy,
) -> Result<(), String> {
    // Continue to work with installed signed managers that do not understand
    // expectedJvmArgs. Read/merge/check before requesting the write; updated
    // managers also check and patch just this field in their critical section.
    let mut prefs: Value = b.call("preferences", json!({"jvmEditor":true}))?;
    if from_preferences(&prefs)? != expected {
        return Err("JVM 参数已被别处改动。草稿仍在；可重读本机保存的版本。".into());
    }
    prefs["jvmArgs"] = json!(source);
    let mut request = json!({"preferences":prefs,"expectedJvmArgs":expected});
    if let Some(previous) = previous {
        if request["preferences"]["jvmPolicy"] != json!(previous) {
            return Err("启动策略已在别处改动，请重读后再保存。".into());
        }
        request["expectedJvmPolicy"] = json!(previous);
        request["preferences"]["jvmPolicy"] = json!(next);
    }
    b.call("savePreferences", request)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Evidence {
    heap: Option<String>,
    tuning: Option<String>,
    started_at: u64,
}

pub(super) struct Editor {
    b: Binding,
    svc: Arc<AppService>,
    command: Entity<TextareaState>,
    number: Entity<InputState>,
    slider: Option<Entity<SliderState>>,
    input_events: Vec<Subscription>,
    slider_event: Option<Subscription>,
    saved: Option<String>,
    policy: JvmPolicy,
    saved_policy: Option<JvmPolicy>,
    draft: String,
    number_draft: Option<String>,
    heap: Result<Heap, String>,
    error: Option<String>,
    status: Option<String>,
    capacity: Option<Result<HostMemoryCapacity, String>>,
    evidence: Option<Result<Option<Evidence>, String>>,
    raw: bool,
    reading: bool,
    writing: bool,
}

impl Editor {
    pub(super) fn new(
        b: Binding,
        svc: Arc<AppService>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let command = cx.new(|cx| TextareaState::new(w, cx).rows(6));
        let number = cx.new(|cx| InputState::new(w, cx).placeholder("MiB"));
        let mut s = Self {
            b,
            svc,
            command,
            number,
            slider: None,
            input_events: Vec::new(),
            slider_event: None,
            saved: None,
            policy: Default::default(),
            saved_policy: None,
            draft: String::new(),
            number_draft: None,
            heap: Ok(Heap::default()),
            error: None,
            status: None,
            capacity: None,
            evidence: None,
            raw: false,
            reading: false,
            writing: false,
        };
        s.bind(w, cx);
        s
    }

    fn bind(&mut self, w: &Window, cx: &mut Context<Self>) {
        self.input_events = vec![
            cx.subscribe_in(&self.command, w, |s, input, event, w, cx| {
                if matches!(event, InputEvent::Change) && !s.writing {
                    s.number_draft = None;
                    s.set_source(input.read(cx).value().to_string(), false, w, cx);
                }
            }),
            cx.subscribe_in(&self.number, w, |s, input, event, w, cx| {
                if matches!(event, InputEvent::Change) && !s.writing {
                    let text = input.read(cx).value().to_string();
                    s.change_number(text, w, cx);
                }
            }),
        ];
    }

    pub(super) fn rebind(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self
            .number_draft
            .clone()
            .unwrap_or_else(|| self.number_value());
        self.command = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(6)
                .default_value(self.draft.clone())
        });
        self.number = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("MiB")
                .default_value(value)
        });
        self.bind(w, cx);
        self.bind_slider(w, cx);
    }

    pub(super) fn enter(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.saved.is_none() && !self.reading {
            self.load(w, cx);
        } else if !self.reading {
            let b = self.b.clone();
            cx.spawn(async move |view, cx| {
                let evidence = b.get("runEvidence", json!({})).await;
                let _ = view.update(cx, |s, cx| {
                    s.evidence = Some(evidence);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    fn load(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.reading || self.writing {
            return;
        }
        self.reading = true;
        self.error = None;
        self.status = None;
        let b = self.b.clone();
        let svc = self.svc.clone();
        let window = w.window_handle();
        let task = b.rt.clone().spawn_blocking(move || {
            let prefs = b
                .call::<Value>("preferences", json!({"jvmEditor":true}))
                .and_then(|p| {
                    let policy = p
                        .get("jvmPolicy")
                        .map(|v| serde_json::from_value::<JvmPolicy>(v.clone()))
                        .transpose()
                        .map_err(|_| "无法读取服务器进程设置")?;
                    Ok((from_preferences(&p)?, policy))
                });
            let capacity = svc.host_memory_capacity().map_err(|e| e.message);
            let evidence = b.call::<Option<Evidence>>("runEvidence", json!({}));
            (prefs, capacity, evidence)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string());
            let _ = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| {
                    s.reading = false;
                    match result {
                        Ok((Ok((source, policy)), capacity, evidence)) => {
                            s.saved_policy = policy;
                            s.policy = policy.unwrap_or_default();
                            s.saved = Some(source.clone());
                            s.capacity = Some(capacity);
                            s.evidence = Some(evidence);
                            s.number_draft = None;
                            s.set_source(source, true, w, cx);
                            s.bind_slider(w, cx);
                        }
                        Ok((Err(e), _, _)) | Err(e) => s.error = Some(e),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
        cx.notify();
    }

    fn maximum(&self) -> Option<u64> {
        self.capacity
            .as_ref()?
            .as_ref()
            .ok()
            .map(|c| c.total_mb)
            .filter(|n| *n >= MIN)
    }

    fn bind_slider(&mut self, w: &Window, cx: &mut Context<Self>) {
        let value = self.heap.as_ref().ok().and_then(|h| h.max_mib());
        self.slider = self.maximum().filter(|n| *n > MIN).map(|max| {
            cx.new(|_| {
                SliderState::new()
                    .min(MIN as f32)
                    .max(max as f32)
                    .step(1.)
                    .default_value(value.unwrap_or(MIN).clamp(MIN, max) as f32)
            })
        });
        self.slider_event = self.slider.as_ref().map(|slider| {
            cx.subscribe_in(slider, w, |s, _, event, w, cx| {
                if let SliderEvent::Change(SliderValue::Single(value)) = event
                    && !s.reading
                    && !s.writing
                {
                    s.change_number((*value as u64).to_string(), w, cx);
                }
            })
        });
    }

    fn number_value(&self) -> String {
        self.heap
            .as_ref()
            .ok()
            .and_then(|h| h.max_mib())
            .map_or_else(String::new, |n| n.to_string())
    }

    fn set_source(
        &mut self,
        value: String,
        sync_raw: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.heap = server_jvm::inspect(&value);
        self.draft = value;
        self.error = None;
        self.status = None;
        if sync_raw && self.command.read(cx).value().as_ref() != self.draft {
            self.command
                .update(cx, |input, cx| input.set_value(self.draft.clone(), w, cx));
        }
        let value = self
            .number_draft
            .clone()
            .unwrap_or_else(|| self.number_value());
        if self.number.read(cx).value().as_ref() != value {
            self.number
                .update(cx, |input, cx| input.set_value(value, w, cx));
        }
        if let (Some(slider), Some(max), Some(mib)) = (
            &self.slider,
            self.maximum(),
            self.heap.as_ref().ok().and_then(|h| h.max_mib()),
        ) {
            let value = SliderValue::Single(mib.clamp(MIN, max) as f32);
            if slider.read(cx).value() != value {
                slider.update(cx, |s, cx| s.set_value(value, w, cx));
            }
        }
        cx.notify();
    }

    fn change_number(&mut self, text: String, w: &mut Window, cx: &mut Context<Self>) {
        let valid = text
            .parse::<u64>()
            .ok()
            .filter(|n| self.maximum().is_some_and(|max| (MIN..=max).contains(n)));
        self.number_draft = Some(text);
        self.status = None;
        self.error = None;
        if let Some(mib) = valid {
            match server_jvm::set_max_mib(&self.draft, mib) {
                Ok(new) => {
                    let adjusts_min = self.heap.as_ref().is_ok_and(|h| {
                        h.min_bytes.is_some_and(|min| min > mib * BYTES_PER_MIB)
                            || h.aikar && h.min_bytes != Some(mib * BYTES_PER_MIB)
                    });
                    self.number_draft = None;
                    self.set_source(new, true, w, cx);
                    if adjusts_min {
                        self.status = Some(format!("初始堆同时调整为 {mib} MiB，尚未保存。"));
                    }
                }
                Err(e) => self.error = Some(e),
            }
        }
        cx.notify();
    }

    fn preset(&mut self, enabled: bool, w: &mut Window, cx: &mut Context<Self>) {
        let target = self.heap.as_ref().ok().and_then(|h| h.max_mib());
        let target = match self.maximum() {
            Some(max) if target.is_some_and(|n| (MIN..=max).contains(&n)) => target,
            Some(max) if self.heap.as_ref().is_ok_and(|h| h.max_bytes.is_none()) => {
                Some(1024.min(max))
            }
            _ => None,
        };
        match server_jvm::set_aikar(&self.draft, enabled, target) {
            Ok(new) => {
                self.number_draft = None;
                self.set_source(new, true, w, cx);
                self.status = Some(if enabled {
                    "已在草稿中加入 Aikar 预设，并设为相同的初始堆和最大堆。".into()
                } else {
                    "已从草稿中移除预设；两项堆额度及其他参数未改动。".into()
                });
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    fn can_save(&self) -> bool {
        !self.writing
            && !self.reading
            && self.number_draft.is_none()
            && (self.saved.as_ref().is_some_and(|old| old != &self.draft)
                || self.saved_policy.is_some_and(|p| p != self.policy))
            && self
                .heap
                .as_ref()
                .is_ok_and(|h| h.validate_bounds().is_ok())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save() {
            return;
        }
        self.writing = true;
        self.error = None;
        self.status = None;
        let b = self.b.clone();
        let expected = self.saved.clone().expect("save requires a baseline");
        let source = self.draft.clone();
        let previous = self.saved_policy;
        let next = self.policy;
        let task = b.rt.clone().spawn_blocking(move || {
            save_options(&b, &expected, &source, previous, next).map(|()| source)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match result {
                    Ok(source) => {
                        s.saved = Some(source);
                        s.saved_policy = previous.map(|_| next);
                        s.status =
                            Some("启动参数已保存，下次开服生效；当前服务器不会重启。".into());
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn policy_controls(&self, cx: &Context<Self>) -> Div {
        let busy = self.reading || self.writing;
        let choices = [
            (ProcessPriority::BelowNormal, "低于正常"),
            (ProcessPriority::Normal, "正常"),
            (ProcessPriority::AboveNormal, "高于正常"),
        ];
        let buttons = choices.into_iter().map(|(priority, label)| {
            let button = Button::new(label).label(label).disabled(busy);
            let button = if priority == self.policy.priority {
                button.primary()
            } else {
                button.outline()
            };
            button.on_click(cx.listener(move |s, _, _, cx| {
                s.policy.priority = priority;
                s.status = None;
                cx.notify();
            }))
        });
        let note = if self.heap.as_ref().is_ok_and(|h| h.aikar) {
            "当前使用 Aikar 固定堆，智能调优不会覆盖这组参数。"
        } else {
            "保留最大堆和手动参数，允许降低整合包预设的初始堆，按需增长。不会强制定时回收。"
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Checkbox::new("server-smart")
                    .label("YLMCL 智能调优参数")
                    .checked(self.policy.smart)
                    .disabled(busy)
                    .on_click(cx.listener(|s, on, _, cx| {
                        s.policy.smart = *on;
                        s.status = None;
                        cx.notify();
                    })),
            )
            .child(quiet(note, cx))
            .child(
                row()
                    .flex_wrap()
                    .child(quiet("服务端进程优先级", cx))
                    .children(buttons),
            )
    }

    fn visual(&self, cx: &Context<Self>) -> Div {
        let heap = self.heap.as_ref().ok();
        let available = self.capacity.as_ref().and_then(|c| c.as_ref().ok());
        let locked = self.writing || self.reading || heap.is_none() || self.maximum().is_none();
        div().flex().flex_col().gap_2()
            .child(quiet("最大堆内存", cx))
            .children(available.map(|c| quiet(format!("系统可见 {:.1} GiB · 读取时可用 {:.1} GiB",
                c.total_mb as f64 / 1024., c.available_mb as f64 / 1024.), cx)))
            .child(row().max_w(rems(43.))
                .children(self.slider.as_ref().map(|rail| div().min_w_0().flex_1().child(
                    Slider::new(rail).w_full().accessibility_label("调节服务端最大堆内存").disabled(locked)
                )))
                .child(div().w_24().flex_shrink_0().child(Input::new(&self.number)
                    .id("server-heap-exact").aria_label("服务端最大堆内存（MiB）").disabled(locked)))
                .child(quiet("MiB", cx)))
            .children((self.maximum().is_none()).then(|| quiet("暂不可读取本机内存范围；仍可编辑原始 JVM 参数。", cx)))
            .children(heap.filter(|h| h.max_bytes.is_none()).map(|_| quiet("尚未指定最大堆，由 JVM 决定。", cx)))
            .children(heap.filter(|h| h.max_bytes.is_some() && h.max_mib().is_none()).map(|_| {
                quiet("原文使用非整数 MiB 的额度。未自动换算；选定新额度后才会替换。", cx)
            }))
            .children(available.zip(heap).filter(|(c, h)| h.max_bytes.is_some_and(|n| n > c.available_mb.saturating_mul(BYTES_PER_MIB))).map(|_| {
                quiet("最大堆超过读取时的可用内存。启动前请核对，也给系统和 Java 的其他内存留余量。", cx)
            }))
            .children(self.number_draft.as_ref().and_then(|_| self.maximum()).map(|max| {
                quiet(format!("请输入 {MIN} 至 {max} MiB 的整数；未改写原参数。"), cx)
            }))
            .children(self.saved_policy.map(|_| self.policy_controls(cx)))
            .child(Checkbox::new("server-aikar")
                .label("Aikar 参数预设")
                .checked(heap.is_some_and(|h| h.aikar))
                .disabled(self.writing || self.reading || heap.is_none() || self.number_draft.is_some()
                    || !heap.is_some_and(|h| h.aikar) && self.maximum().is_none())
                .on_click(cx.listener(|s, checked, w, cx| s.preset(*checked, w, cx))))
            .child(quiet("不确定时保持关闭。启用会加入一组 G1GC 选项，让初始堆与最大堆相同。", cx))
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let loaded = self.saved.is_some();
        let busy = self.reading || self.writing;
        let dirty = self.saved.as_ref().is_some_and(|s| s != &self.draft)
            || self.number_draft.is_some()
            || self.saved_policy.is_some_and(|p| p != self.policy);
        group(cx)
            .child(
                row()
                    .justify_between()
                    .child(row().child(title("内存与性能"))
                        .child(crate::ui::explain("server-heap-guide","最大堆内存","最大堆内存限定 Java 堆的上限，不能代表整个服务端的内存用量。","本机还要为系统和同时运行的客户端留出空间。原始参数与这里的值对应同一次保存。",cx)))
                    .children(loaded.then(|| {
                        Button::new("server-jvm-toggle")
                            .outline()
                            .label(if self.raw {
                                "返回可视设置"
                            } else {
                                "原始 JVM 参数"
                            })
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.raw = !s.raw;
                                s.number_draft = None;
                                s.set_source(s.draft.clone(), false, w, cx);
                            }))
                    })),
            )
            .child(quiet(
                "只对这台服的下次启动生效。保存不会执行命令、替换核心或重启服务器。",
                cx,
            ))
            .children(loaded.then(|| {
                if self.raw {
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(quiet(
                            "JVM 选项原文，保留引号和路径；不填写 java、-jar 或核心文件。",
                            cx,
                        ))
                        .child(
                            Textarea::new(&self.command)
                                .aria_label("JVM 参数原文")
                                .font_family("Consolas")
                                .disabled(busy),
                        )
                } else {
                    self.visual(cx)
                }
            }))
            .children(
                self.error
                    .as_deref()
                    .or_else(|| self.heap.as_ref().err().map(String::as_str))
                    .or_else(|| {
                        self.heap
                            .as_ref()
                            .ok()
                            .and_then(|h| h.validate_bounds().err())
                    })
                    .map(|e| {
                        div()
                            .id("server-jvm-error")
                            .role(Role::Alert)
                            .text_sm()
                            .text_color(cx.theme().danger)
                            .child(e.to_owned())
                    }),
            )
            .children(self.status.as_ref().map(|s| {
                quiet(s.clone(), cx)
                    .id("server-jvm-status")
                    .role(Role::Status)
            }))
            .children(self.evidence.as_ref().map(|e| {
                quiet(
                    match e {
                        Ok(Some(e)) => format!(
                            "上次启动请求 · 最大堆 {} · {}{}",
                            e.heap.as_deref().unwrap_or("由 Java 决定"),
                            moment(e.started_at),
                            e.tuning
                                .as_ref()
                                .map(|t| format!(" · {t}"))
                                .unwrap_or_default()
                        ),
                        Ok(None) => "还没有由套件启动这台服的记录。".into(),
                        Err(_) => "暂时无法读取上一次启动的回执。".into(),
                    },
                    cx,
                )
            }))
            .child(
                row()
                    .justify_between()
                    .child(quiet(
                        if self.reading {
                            "正在读取本机设置"
                        } else if self.writing {
                            "正在等待套件保存"
                        } else if dirty {
                            "尚未保存"
                        } else {
                            ""
                        },
                        cx,
                    ))
                    .child(
                        row()
                            .child(
                                Button::new("server-jvm-reload")
                                    .ghost()
                                    .label(if dirty {
                                        "舍弃草稿并重新读取"
                                    } else {
                                        "重新读取"
                                    })
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, w, cx| s.load(w, cx))),
                            )
                            .children(loaded.then(|| {
                                Button::new("server-jvm-save")
                                    .primary()
                                    .label("保存启动参数")
                                    .disabled(!self.can_save())
                                    .on_click(cx.listener(|s, _, _, cx| s.save(cx)))
                            })),
                    ),
            )
    }
}

#[cfg(all(test, windows))]
mod signed_fixture {
    use crate::server::request;
    use serde_json::json;
    use std::{fs, path::PathBuf};

    #[test]
    #[ignore = "requires a local Windows QA package signed with this build's test key"]
    fn prepare_operator_jvm_fixture() {
        let scratch = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_ROOT").unwrap());
        let package = PathBuf::from(std::env::var_os("YLMCL_OPERATOR_QA_SUITE").unwrap());
        let fixture = tempfile::tempdir_in(scratch).unwrap();
        let data = fixture.path().join("profile");
        let root = fixture.path().join("堆参数测试服");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("server.properties"),
            "server-ip=127.0.0.1\nserver-port=25565\nlevel-name=qa-only\n",
        )
        .unwrap();
        ylmcl_desktop_host::suite_install::install(&data, &package).unwrap();
        let row = request(&data, json!({"op":"register","root":root})).unwrap();
        let id = row["id"].as_str().unwrap();
        let mut prefs = request(&data, json!({"op":"preferences","id":id})).unwrap();
        prefs["jvmArgs"] = json!(r#""-Dserver.label=Test Setup" -Xms2G -Xmx4G -XX:+UseZGC"#);
        request(
            &data,
            json!({"op":"savePreferences","id":id,"preferences":prefs}),
        )
        .unwrap();
        ylmcl_storage::write_atomic_blocking(
            data.join("native-desktop/operator-selection.json"),
            &serde_json::to_vec(id).unwrap(),
        )
        .unwrap();
        assert_eq!(
            request(&data, json!({"op":"status","id":id})).unwrap()["state"],
            "stopped"
        );
        println!("QA_DATA={}", data.display());
        println!("QA_SERVER={id}");
        let _ = fixture.keep();
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Binding, Editor};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestQueryExt, TestWindowExt},
    };
    use std::{sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    use ylmcl_contract::HostMemoryCapacity;

    #[gpui_kit::test]
    async fn server_heap_editor_keeps_original_options_and_blocks_conflicting_presets(
        cx: &mut TestAppContext,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let svc = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(root.clone()),
                ..Default::default()
            })
            .unwrap(),
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let b = Binding::new(root, "qa-server".into(), "QA".into(), rt.handle().clone());
        let baseline = r#""-Dtitle=C:\two words\fixture" -Xms2G -Xmx4G -XX:+UseZGC"#;
        cx.update(gpui_kit::init);
        let mut panel = None;
        let window = cx.open_window(size(px(1000.), px(720.)), |w, cx| {
            let view = cx.new(|cx| {
                let mut s = Editor::new(b, svc, w, cx);
                s.saved = Some(baseline.into());
                s.saved_policy = Some(Default::default());
                s.capacity = Some(Ok(HostMemoryCapacity {
                    total_mb: 16384,
                    available_mb: 8192,
                    max_fixed_mb: 16384,
                }));
                s.set_source(baseline.into(), true, w, cx);
                s.bind_slider(w, cx);
                s
            });
            panel = Some(view.clone());
            Root::new(view, w, cx)
        });
        let panel = panel.unwrap();
        let wait = Duration::from_secs(4);
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("server-heap-exact").is_some()
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| {
            w.click("server-smart", cx);
            w.click("低于正常", cx);
            w.click("server-heap-exact", cx);
            w.press("ctrl-a", cx);
            w.input("3073", cx);
        })
        .unwrap();
        let expected = r#""-Dtitle=C:\two words\fixture" -Xms2G -Xmx3073M -XX:+UseZGC"#;
        cx.update(|cx| {
            let s = panel.read(cx);
            assert_eq!(s.draft, expected);
            assert!(s.policy.smart);
            assert_eq!(
                s.policy.priority,
                ylmcl_contract::ProcessPriority::BelowNormal
            );
        });
        cx.update_window(window.into(), |_, w, cx| w.click("server-aikar", cx))
            .unwrap();
        cx.update(|cx| {
            let editor = panel.read(cx);
            assert_eq!(editor.draft, expected);
            assert_eq!(editor.saved.as_deref(), Some(baseline));
            assert!(editor.error.as_deref().unwrap().contains("冲突"));
        });
        cx.update_window(window.into(), |_, w, cx| w.click("server-jvm-toggle", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find_by_label("JVM 参数原文")
                .is_some_and(|r| r.value() == Some(expected))
        })
        .await;
        cx.update_window(window.into(), |_, w, cx| w.click("server-jvm-toggle", cx))
            .unwrap();
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("server-heap-exact")
                .is_some_and(|r| r.value() == Some("3073"))
        })
        .await;
    }
}
