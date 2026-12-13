use super::*;
use crate::launch_java::Once;
use gpui_kit::component::checkbox::Checkbox;
use ylmcl_contract::{GetVersionSettingsRequest, VersionSettingsOverrides as Settings};

#[derive(Default)]
pub(super) struct Batch {
    targets: Vec<(String, String, bool)>,
    plan: Vec<(String, String, Settings, Settings)>,
    reset: bool,
    result: String,
}

fn patch(source: &Settings, target: &Settings) -> Settings {
    Settings {
        memory: source.memory,
        window: source.window,
        ..target.clone()
    }
}

fn temporary(values: &Values, maximum: Option<i32>) -> Result<Once, String> {
    let path = values[ONCE_JAVA].trim();
    let java = (!path.is_empty()).then(|| std::path::PathBuf::from(path));
    if java.as_ref().is_some_and(|p| !p.is_absolute()) {
        return Err("请选择 Java 可执行文件的绝对路径。".into());
    }
    let mb = values[ONCE_MB].trim();
    let memory = if mb.is_empty() {
        None
    } else {
        let n = mb.parse::<i32>().map_err(|_| "本次内存需要填写整数。")?;
        let max = maximum.ok_or("无法确认本机内存上限。")?;
        if !(256..=max).contains(&n) {
            return Err(format!("本次内存范围为 256–{max} MiB。"));
        }
        Some(n)
    };
    if memory.is_none() && java.is_none() {
        return Err("请至少指定本次 Java 或内存。".into());
    }
    Ok(Once { java, memory })
}

impl Editor {
    fn launch_once(&mut self, w: &Window, cx: &mut Context<Self>) -> Result<(), String> {
        let Kind::Instance(id) = &self.kind else {
            return Err("未选择实例".into());
        };
        let once = temporary(
            &self.values,
            self.capacity
                .as_ref()
                .and_then(|c| c.as_ref().ok())
                .map(|c| c.max_fixed_mb),
        )?;
        let policy = cx.global::<crate::preferences::Preferences>().launch_window;
        self.owner
            .as_ref()
            .ok_or("无法连接启动器")?
            .update(cx, |desktop, cx| {
                let started = desktop.dispatch_once(id.clone(), policy, once, w).is_some();
                cx.notify();
                started
            })
            .ok()
            .filter(|ok| *ok)
            .ok_or("启动未受理，请检查账号和正在执行的任务。")?;
        self.values.insert(ONCE_MB, String::new());
        self.values.insert(ONCE_JAVA, String::new());
        self.hydrate = true;
        self.notice = Some("已提交本次启动，临时设置已清除。");
        Ok(())
    }

    fn batch_step(&mut self, cx: &mut Context<Self>) {
        let Some(Record::Instance(doc)) = &self.saved else {
            return;
        };
        if self.busy {
            return;
        }
        let id = doc.id.clone();
        let svc = self.svc.clone();
        let mut batch = std::mem::take(&mut self.batch);
        let applying = !batch.plan.is_empty();
        let source = if batch.reset {
            Settings::default()
        } else {
            doc.settings.clone()
        };
        self.busy = true;
        self.error = None;
        let task = self.files.run(move || -> Result<Batch, String> {
            if !batch.targets.is_empty()
                && !batch.reset
                && patch(
                    &svc.version_settings(&GetVersionSettingsRequest {
                        instance_id: id.clone(),
                    })
                    .map_err(|e| e.message)?
                    .settings,
                    &source,
                ) != source
            {
                return Err("来源设置已改变，请重新读取后再复制。".into());
            }
            if batch.targets.is_empty() {
                batch.result.clear();
                batch.targets = svc
                    .list_instances()
                    .map_err(|e| e.message)?
                    .instances
                    .into_iter()
                    .filter(|i| i.id != id)
                    .map(|i| (i.id, i.name, false))
                    .collect();
                if batch.targets.is_empty() {
                    return Err("没有可选的其他实例。".into());
                }
            } else if batch.plan.is_empty() {
                for (id, name, _) in batch.targets.iter().filter(|t| t.2) {
                    let old = svc
                        .version_settings(&GetVersionSettingsRequest {
                            instance_id: id.clone(),
                        })
                        .map_err(|e| format!("{name}：{}", e.message))?
                        .settings;
                    let new = patch(&source, &old);
                    if new != old {
                        batch.plan.push((id.clone(), name.clone(), old, new));
                    }
                }
                batch.result = if batch.plan.is_empty() {
                    "所选实例无需更改。".into()
                } else {
                    format!("将修改 {} 个实例，请确认。", batch.plan.len())
                };
            } else {
                let mut count = 0;
                let mut failed = vec![];
                for (id, name, old, new) in batch.plan.drain(..) {
                    match svc.save_instance_launch_options(&id, &old, &new) {
                        Ok(_) => count += 1,
                        Err(e) => failed.push(format!("{name}：{}", e.message)),
                    }
                }
                batch.targets.clear();
                batch.reset = false;
                batch.result = format!(
                    "已保存 {count} 个，失败 {} 个。{}",
                    failed.len(),
                    failed.join(" / ")
                );
            }
            Ok(batch)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.and_then(|v| v);
            let _ = view.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(b) => {
                        s.batch = b;
                        if applying {
                            cx.emit(LaunchOptionsSaved);
                        }
                    }
                    Err(e) => s.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify();
    }
    pub(super) fn actions(&mut self, dirty: bool, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut d = div().flex().flex_col().gap_2();
        if dirty {
            d = d.child(muted("请先保存或舍弃实例设置草稿，再临时启动或复制。", cx));
        }
        let once = "仅本次启动";
        d = d.child(self.group(once, "不写入配置".into(), &[ONCE_JAVA, ONCE_MB], w, cx));
        if self.open[once].open() {
            d = d
                .child(muted(
                    "留空项沿用已保存的配置。临时选择仅用于这次启动及其 Java 补装重试。",
                    cx,
                ))
                .child(
                    Button::new("launch-once")
                        .outline()
                        .label("用临时设置启动")
                        .disabled(self.busy || dirty)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.error = s.launch_once(w, cx).err();
                            cx.notify()
                        })),
                );
        }
        let batch = "复制与批量调整";
        d = d.child(self.group(batch, "内存与窗口模式".into(), &[], w, cx));
        if !self.open[batch].open() {
            return d;
        }
        d=d.child(muted("复制当前已保存的内存与窗口策略（含跟随状态），或让目标恢复跟随全局。不会复制标题、参数、Java 或命令。",cx));
        let b = &self.batch;
        let choosing = !b.targets.is_empty() && b.plan.is_empty();
        if choosing {
            d = d.child(
                Checkbox::new("batch-reset")
                    .label("改为恢复跟随全局")
                    .checked(b.reset)
                    .on_click(cx.listener(|s, value, _, cx| {
                        s.batch.reset = *value;
                        cx.notify()
                    })),
            );
            for (i, (id, name, on)) in b.targets.iter().enumerate() {
                d = d.child(
                    Checkbox::new(("batch-target", i))
                        .label(format!("{name} · {id}"))
                        .checked(*on)
                        .on_click(cx.listener(move |s, value, _, cx| {
                            if let Some(t) = s.batch.targets.get_mut(i) {
                                t.2 = *value;
                            }
                            cx.notify()
                        })),
                );
            }
        }
        for (id, name, old, new) in &b.plan {
            d = d.child(muted(
                format!("{name} · {id}　{} → {}", describe(old), describe(new)),
                cx,
            ));
        }
        d.child(muted(b.result.clone(), cx)).child(
            div()
                .flex()
                .gap_2()
                .child(
                    Button::new("batch-action")
                        .outline()
                        .label(if choosing {
                            "预览修改"
                        } else if b.plan.is_empty() {
                            "选择其他实例"
                        } else {
                            "确认逐个保存"
                        })
                        .disabled(self.busy || dirty || choosing && !b.targets.iter().any(|t| t.2))
                        .on_click(cx.listener(|s, _, _, cx| s.batch_step(cx))),
                )
                .when(!b.targets.is_empty(), |d| {
                    d.child(Button::new("batch-cancel").ghost().label("取消").on_click(
                        cx.listener(|s, _, _, cx| {
                            s.batch = Default::default();
                            cx.notify()
                        }),
                    ))
                }),
        )
    }
}
fn describe(s: &Settings) -> String {
    use ylmcl_contract::{GameWindow as W, MemorySetting as M};
    let m = match s.memory {
        Some(M::Fixed { megabytes }) => format!("{megabytes} MiB"),
        Some(M::Auto) => "自动内存".into(),
        _ => "内存跟随".into(),
    };
    let w = match s.window {
        None => "窗口跟随".into(),
        Some(W::Default) => "游戏默认".into(),
        Some(W::Fullscreen) => "全屏".into(),
        Some(W::Maximized) => "最大化".into(),
        Some(W::LauncherSize) => "启动器尺寸".into(),
        Some(W::Sized { width, height }) => format!("{width}×{height}"),
    };
    format!("{m} / {w}")
}

#[core::prelude::v1::test]
fn only_memory_and_window_cross_instance_boundaries() {
    let source = Settings {
        memory: Some(ylmcl_contract::MemorySetting::Auto),
        window: Some(ylmcl_contract::GameWindow::Fullscreen),
        pre_launch_command: Some("private".into()),
        ..Default::default()
    };
    let original = Settings {
        jvm_arguments: Some(vec![]),
        window_title: Some("mine".into()),
        ..Default::default()
    };
    let next = patch(&source, &original);
    assert_eq!(next.memory, source.memory);
    assert_eq!(next.window, source.window);
    assert_eq!(patch(&Settings::default(), &next), original);
}
#[core::prelude::v1::test]
fn temporary_values_validate_without_entering_the_saved_draft() {
    let mut v = Values::from([(ONCE_MB, "512".into()), (ONCE_JAVA, String::new())]);
    assert_eq!(temporary(&v, Some(1024)).unwrap().memory, Some(512));
    assert!(temporary(&v, Some(511)).is_err());
    v.insert(ONCE_JAVA, "relative".into());
    assert!(temporary(&v, Some(1024)).is_err());
    v.insert(
        ONCE_JAVA,
        std::env::current_exe().unwrap().display().to_string(),
    );
    assert!(temporary(&v, Some(1024)).unwrap().java.is_some());
}
