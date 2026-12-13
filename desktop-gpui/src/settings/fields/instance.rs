use super::*;

pub(in crate::settings) const INSTANCE_MEMORY: &str = "实例内存策略";
pub(in crate::settings) const INSTANCE_WINDOW: &str = "此实例的窗口模式";
pub(in crate::settings) const INSTANCE_ISOLATION: &str = "版本隔离";
pub(in crate::settings) const INSTANCE_PRE: &str = "实例启动前命令";
pub(in crate::settings) const AUTO_JOIN: &str = "自动进入服务器";
pub(in crate::settings) const MOD_UPDATES: &str = "Mod 更新";
pub(in crate::settings) const FILE_CHECK: &str = "启动前文件复核";

pub(in crate::settings) const JVM_MODE: &str = "JVM 参数来源";
pub(in crate::settings) const GAME_MODE: &str = "游戏参数来源";
pub(in crate::settings) const ONCE_MB: &str = "本次内存（MiB）";
pub(in crate::settings) const ONCE_JAVA: &str = "本次 Java 可执行文件";
pub(super) fn instance_options(key: &str) -> &'static [(&'static str, &'static str)] {
    match key {
        JVM_MODE | GAME_MODE => &[
            ("inherit", "跟随全局"),
            ("empty", "不使用自定义参数"),
            ("custom", "实例独立参数"),
        ],
        INSTANCE_MEMORY => &[
            ("inherit", "跟随启动器"),
            ("auto", "自动配置"),
            ("fixed", "固定额度"),
        ],
        INSTANCE_WINDOW => &[
            ("inherit", "跟随启动器"),
            ("default", "游戏默认"),
            ("launcher", "与启动器同尺寸"),
            ("fullscreen", "全屏"),
            ("max", "最大化"),
            ("sized", "指定大小"),
        ],
        INSTANCE_ISOLATION => &[
            ("inherit", "跟随默认设置"),
            ("off", "关闭 · 共享游戏目录"),
            ("all", "开启 · 使用独立目录"),
            ("mod_capable", "安装加载器时开启"),
            ("non_release", "非正式版本开启"),
            ("mod_capable_or_non_release", "安装加载器或非正式版本时开启"),
        ],
        MOD_UPDATES => &[("default", "允许检查更新"), ("disabled", "禁止更新 Mod")],
        FILE_CHECK => &[("default", "复核文件"), ("disabled", "跳过启动前文件复核")],
        _ => &[],
    }
}

#[derive(Clone, PartialEq)]
pub(in crate::settings) struct InstanceLaunch {
    pub id: String,
    pub settings: VersionSettingsOverrides,
    pub defaults: Result<LaunchDefaults, String>,
    pub isolation: Option<IsolationPolicy>,
}

impl InstanceLaunch {
    pub(super) fn read(id: &str, svc: &AppService) -> Result<Self, String> {
        let settings = svc
            .version_settings(&GetVersionSettingsRequest {
                instance_id: id.to_owned(),
            })
            .map_err(|e| e.message)?
            .settings;
        Ok(Self {
            id: id.into(),
            settings,
            defaults: svc.launch_defaults().map_err(|e| e.message),
            isolation: svc.launcher_state().ok().map(|s| s.isolation_policy),
        })
    }

    fn common(&self) -> Values {
        let s = &self.settings;
        let mut values = Record::Game(LaunchDefaults {
            memory: s.memory,
            window: s.window.unwrap_or_default(),
            window_title: s.window_title.clone(),
            gc: s.gc,
            jvm_arguments: s.jvm_arguments.clone(),
            game_arguments: s.game_arguments.clone(),
            pre_launch_wait: s.pre_launch_wait,
            ..LaunchDefaults::default()
        })
        .fields();
        for key in [JAVA, MIN, MAX, EXE, PRE, SMART, PRIORITY] {
            values.remove(key);
        }
        values
    }

    pub(super) fn fields(&self) -> Values {
        let s = &self.settings;
        let mut v = self.common();
        v.insert(ONCE_MB, String::new());
        v.insert(ONCE_JAVA, String::new());
        for (mode, args) in [(JVM_MODE, &s.jvm_arguments), (GAME_MODE, &s.game_arguments)] {
            v.insert(
                mode,
                match args {
                    None => "inherit",
                    Some(a) if a.is_empty() => "empty",
                    Some(_) => "custom",
                }
                .into(),
            );
        }
        v.insert(
            LOCAL_SMART,
            match s.smart_tuning {
                Some(true) => "on",
                Some(false) => "off",
                None => "inherit",
            }
            .into(),
        );
        v.insert(
            LOCAL_PRIORITY,
            s.process_priority
                .map(priority_key)
                .unwrap_or("inherit")
                .into(),
        );
        let memory = v.remove(MEMORY).unwrap();
        v.insert(
            INSTANCE_MEMORY,
            if matches!(s.memory, None | Some(MemorySetting::FollowGlobal)) {
                "inherit".into()
            } else {
                memory
            },
        );
        let window = v.remove(WINDOW).unwrap();
        v.insert(
            INSTANCE_WINDOW,
            if s.window.is_none() {
                "inherit".into()
            } else {
                window
            },
        );
        v.insert(
            INSTANCE_ISOLATION,
            s.isolation_policy
                .map(IsolationPolicy::as_str)
                .unwrap_or("inherit")
                .into(),
        );
        v.insert(
            INSTANCE_PRE,
            s.pre_launch_command.clone().unwrap_or_default(),
        );
        v.insert(AUTO_JOIN, s.auto_join_server.clone().unwrap_or_default());
        v.insert(
            MOD_UPDATES,
            if s.disable_mod_updates == Some(true) {
                "disabled"
            } else {
                "default"
            }
            .into(),
        );
        v.insert(
            FILE_CHECK,
            if s.pre_launch_file_check == Some(false) {
                "disabled"
            } else {
                "default"
            }
            .into(),
        );
        v
    }

    pub(in crate::settings) fn draft(&self, v: &Values) -> Result<Self, String> {
        let base = self.fields();
        let changed = |k| v[k] != base[k];
        let text = |k| {
            let value = v[k].trim();
            (!value.is_empty()).then(|| value.to_owned())
        };
        let mut n = self.clone();
        let s = &mut n.settings;
        if changed(INSTANCE_MEMORY) || v[INSTANCE_MEMORY] == "fixed" && changed(MB) {
            s.memory = match v[INSTANCE_MEMORY].as_str() {
                "inherit" => None,
                "auto" => Some(MemorySetting::Auto),
                "fixed" => Some(MemorySetting::Fixed {
                    megabytes: v[MB].trim().parse().map_err(|_| "固定内存需要填写整数。")?,
                }),
                _ => return Err("无法识别内存策略。".into()),
            };
        }
        if changed(INSTANCE_WINDOW) || v[INSTANCE_WINDOW] == "sized" && (changed(W) || changed(H)) {
            s.window = if v[INSTANCE_WINDOW] == "inherit" {
                None
            } else {
                let mut values = v.clone();
                values.insert(WINDOW, v[INSTANCE_WINDOW].clone());
                Some(draft_window(&values)?)
            };
        }
        if changed(INSTANCE_ISOLATION) {
            s.isolation_policy = match v[INSTANCE_ISOLATION].as_str() {
                "inherit" => None,
                "off" => Some(IsolationPolicy::Off),
                "all" => Some(IsolationPolicy::All),
                "mod_capable" => Some(IsolationPolicy::ModCapable),
                "non_release" => Some(IsolationPolicy::NonRelease),
                "mod_capable_or_non_release" => Some(IsolationPolicy::ModCapableOrNonRelease),
                _ => return Err("无法识别目录隔离策略。".into()),
            };
        }
        if changed(TITLE) {
            s.window_title = text(TITLE);
        }
        if changed(AUTO_JOIN) {
            s.auto_join_server = text(AUTO_JOIN);
        }
        if changed(LOCAL_SMART) {
            s.smart_tuning = match v[LOCAL_SMART].as_str() {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            };
        }
        if changed(LOCAL_PRIORITY) {
            s.process_priority = priority_value(&v[LOCAL_PRIORITY]);
        }
        if changed(GC) {
            s.gc = match v[GC].as_str() {
                "zgc" => Some(GcSetting::GenerationalZgc),
                "g1" => Some(GcSetting::StandardG1),
                "unspecified" => Some(GcSetting::Unspecified),
                _ => None,
            };
        }
        for (k, mode, dest) in [
            (JVM, JVM_MODE, &mut s.jvm_arguments),
            (ARGS, GAME_MODE, &mut s.game_arguments),
        ] {
            if changed(mode) || changed(k) {
                *dest = match v[mode].as_str() {
                    "inherit" => None,
                    "empty" => Some(vec![]),
                    "custom" => Some(
                        argument_lines(&v[k])
                            .ok_or_else(|| format!("请填写{k}，或选择不使用自定义参数。"))?,
                    ),
                    _ => return Err("未知参数来源".into()),
                };
            }
        }
        if changed(INSTANCE_PRE) {
            s.pre_launch_command = text(INSTANCE_PRE);
            if s.pre_launch_command.is_none() {
                s.pre_launch_wait = None;
            }
        }
        if s.pre_launch_command.is_some() && changed(WAIT) {
            s.pre_launch_wait = (v[WAIT] == "no").then_some(false);
        }
        if changed(MOD_UPDATES) {
            s.disable_mod_updates = (v[MOD_UPDATES] == "disabled").then_some(true);
        }
        if changed(FILE_CHECK) {
            s.pre_launch_file_check = (v[FILE_CHECK] == "disabled").then_some(false);
        }
        s.validate().map_err(|e| e.message)?;
        Ok(n)
    }

    pub(super) fn save(&self, old: &Self, svc: &AppService) -> Result<Self, String> {
        let saved = svc
            .save_instance_launch_options(&self.id, &old.settings, &self.settings)
            .map_err(|e| e.message)?;
        Ok(Self {
            id: self.id.clone(),
            settings: saved.settings,
            defaults: self.defaults.clone(),
            isolation: self.isolation,
        })
    }
}

impl InstanceLaunch {
    pub(in crate::settings) fn summary(&self, label: &str) -> Option<String> {
        let g = self.defaults.as_ref().ok()?;
        let l = &self.settings;
        let e = g.effective(l);
        let origin = |local| if local { "实例" } else { "全局" };
        let memory = |m| match m {
            Some(MemorySetting::Fixed { megabytes }) => format!("{megabytes} MiB"),
            Some(MemorySetting::Auto) => "自动估算".into(),
            _ => "按 JVM 参数或默认预算".into(),
        };
        let window = |w| match w {
            GameWindow::Sized { width, height } => format!("{width} × {height}"),
            GameWindow::Default => "游戏默认".into(),
            GameWindow::LauncherSize => "启动器尺寸".into(),
            GameWindow::Fullscreen => "全屏".into(),
            GameWindow::Maximized => "最大化".into(),
        };
        let java = |j: &JavaSelection| match j {
            JavaSelection::Auto => "自动匹配".into(),
            JavaSelection::GameDefault => "游戏推荐".into(),
            JavaSelection::Range { min, max } => format!("Java {min}–{max}"),
            JavaSelection::Path { path } => path.display().to_string(),
            JavaSelection::Bundled => "实例内置".into(),
        };
        let args = |v: &Option<Vec<String>>| {
            v.as_ref().map_or_else(
                || "无".into(),
                |a| {
                    if a.is_empty() {
                        "已清空".into()
                    } else {
                        a.join("  ")
                    }
                },
            )
        };
        Some(match label {
            "内存分配" => format!(
                "全局 {} · 生效策略 {}（{}）",
                memory(g.memory),
                memory(e.memory),
                origin(!matches!(
                    l.memory,
                    None | Some(MemorySetting::FollowGlobal)
                ))
            ),
            "游戏窗口" => format!(
                "全局 {} · 生效 {}（{}） · 标题 {}（{}）",
                window(g.window),
                window(e.window?),
                origin(l.window.is_some()),
                e.window_title.as_deref().unwrap_or("游戏原标题"),
                origin(l.window_title.is_some())
            ),
            "高级启动选项" => format!(
                "调优 {}（{}） · 优先级 {}（{}） · GC {}（{}）\nJVM 参数（{}）{}\n游戏参数（{}）{}",
                if e.smart_tuning? { "开" } else { "关" },
                origin(l.smart_tuning.is_some()),
                match e.process_priority? {
                    ProcessPriority::Normal => "正常",
                    ProcessPriority::AboveNormal => "高于正常",
                    ProcessPriority::BelowNormal => "低于正常",
                },
                origin(l.process_priority.is_some()),
                match e.gc {
                    Some(GcSetting::GenerationalZgc) => "分代 ZGC",
                    Some(GcSetting::StandardG1) => "G1",
                    Some(GcSetting::Unspecified) => "JVM 或手动参数",
                    _ => "游戏推荐",
                },
                origin(!matches!(l.gc, None | Some(GcSetting::FollowGlobal))),
                origin(l.jvm_arguments.is_some()),
                args(&e.jvm_arguments),
                origin(l.game_arguments.is_some()),
                args(&e.game_arguments)
            ),
            "仅本次启动" => format!(
                "已保存的 Java（{}）{} · 内存 {}",
                origin(!l.java.is_auto()),
                java(&e.java),
                memory(e.memory)
            ),
            _ => return None,
        })
    }
}

#[test]
fn argument_modes_are_independent_and_follow_future_defaults() {
    let mut defaults = LaunchDefaults {
        jvm_arguments: Some(vec!["-Da=1".into()]),
        game_arguments: Some(vec!["--demo".into()]),
        ..Default::default()
    };
    let doc = InstanceLaunch {
        id: "a".into(),
        settings: Default::default(),
        defaults: Ok(defaults.clone()),
        isolation: None,
    };
    let mut v = doc.fields();
    v.insert(JVM_MODE, "empty".into());
    v.insert(GAME_MODE, "custom".into());
    v.insert(ARGS, "--name\ntwo words".into());
    let n = doc.draft(&v).unwrap();
    let e = defaults.effective(&n.settings);
    assert_eq!(e.jvm_arguments, Some(vec![]));
    assert_eq!(
        e.game_arguments,
        Some(vec!["--name".into(), "two words".into()])
    );
    let mut v = n.fields();
    v.insert(JVM_MODE, "custom".into());
    assert!(n.draft(&v).is_err());
    v.insert(JVM_MODE, "inherit".into());
    v.insert(GAME_MODE, "inherit".into());
    let restored = n.draft(&v).unwrap();
    assert_eq!(restored.settings, doc.settings);
    defaults.jvm_arguments = Some(vec!["-Da=2".into()]);
    assert_eq!(
        defaults.effective(&restored.settings).jvm_arguments,
        defaults.jvm_arguments
    );
}
