//! Translation between the editable strings (which may briefly be invalid)
//! and the typed engine policy. Hidden branches never contribute mutations.
use std::{collections::BTreeMap, path::PathBuf};
use ylmcl_app::AppService;
use ylmcl_contract::*;
mod instance;
pub(super) use instance::*;
pub(super) type Values = BTreeMap<&'static str, String>;
#[derive(Clone, PartialEq)]
pub(super) enum Kind {
    Game,
    Isolation,
    Downloads,
    Instance(String),
}
#[derive(Clone, PartialEq)]
pub(super) enum Record {
    Game(LaunchDefaults),
    Isolation(IsolationPolicy),
    Downloads(LauncherSettings),
    Instance(Box<InstanceLaunch>),
}
pub(super) const MEMORY: &str = "默认内存策略";
pub(super) const MB: &str = "固定内存（MiB）";
pub(super) const JAVA: &str = "游戏 Java";
pub(super) const MIN: &str = "最低 Java 版本";
pub(super) const MAX: &str = "最高 Java 版本";
pub(super) const EXE: &str = "Java 可执行文件";
pub(super) const WINDOW: &str = "游戏窗口模式";
pub(super) const W: &str = "窗口宽度";
pub(super) const H: &str = "窗口高度";
pub(super) const TITLE: &str = "窗口标题";
pub(super) const SMART: &str = "YLMCL 智能调优参数";
pub(super) const PRIORITY: &str = "游戏进程优先级";
pub(super) const LOCAL_SMART: &str = "本实例智能调优参数";
pub(super) const LOCAL_PRIORITY: &str = "本实例进程优先级";
fn priority_key(p: ProcessPriority) -> &'static str {
    match p {
        ProcessPriority::Normal => "normal",
        ProcessPriority::BelowNormal => "below",
        ProcessPriority::AboveNormal => "above",
    }
}
fn priority_value(key: &str) -> Option<ProcessPriority> {
    match key {
        "normal" => Some(ProcessPriority::Normal),
        "below" => Some(ProcessPriority::BelowNormal),
        "above" => Some(ProcessPriority::AboveNormal),
        _ => None,
    }
}
pub(super) const GC: &str = "垃圾收集策略";
pub(super) const JVM: &str = "Java 虚拟机参数";
pub(super) const ARGS: &str = "游戏参数";
pub(super) const PRE: &str = "全局启动前命令";
pub(super) const WAIT: &str = "执行顺序";
pub(super) const ISO: &str = "默认隔离策略";
pub(super) const FILE: &str = "文件下载来源";
pub(super) const LIST: &str = "版本列表来源";
pub(super) const CON: &str = "并发策略";
pub(super) const LEVEL: &str = "固定并发数";
pub(super) const SPEED: &str = "传输限速";
pub(super) const RATE: &str = "限速（字节/秒）";
pub(super) const TARGET: &str = "独立安装目录";
pub(super) const CACHE: &str = "缓存目录";
pub(super) fn options_for(key: &str) -> &'static [(&'static str, &'static str)] {
    match key {
        MEMORY => &[
            ("default", "默认策略"),
            ("auto", "自动估算"),
            ("fixed", "固定额度"),
        ],
        JAVA => &[
            ("auto", "自动匹配"),
            ("game_default", "仅用游戏推荐版本"),
            ("range", "指定版本范围"),
            ("path", "指定可执行文件"),
        ],
        WINDOW => &[
            ("default", "游戏默认"),
            ("launcher", "与启动器同尺寸"),
            ("fullscreen", "全屏"),
            ("max", "最大化"),
            ("sized", "指定大小"),
        ],
        SMART => &[("off", "关闭"), ("on", "开启 · 平衡")],
        LOCAL_SMART => &[
            ("inherit", "跟随全局"),
            ("off", "关闭"),
            ("on", "开启 · 平衡"),
        ],
        PRIORITY => &[
            ("below", "低于正常"),
            ("normal", "正常"),
            ("above", "高于正常"),
        ],
        LOCAL_PRIORITY => &[
            ("inherit", "跟随全局"),
            ("below", "低于正常"),
            ("normal", "正常"),
            ("above", "高于正常"),
        ],
        GC => &[
            ("default", "跟随游戏推荐 · 通用首选"),
            ("g1", "G1 · 通用，Java 8 起"),
            ("zgc", "分代 ZGC · 低停顿，Java 21 起"),
            ("unspecified", "交由 JVM 或自定义参数"),
        ],
        WAIT => &[("yes", "等待命令完成"), ("no", "无需等待")],
        ISO => &[
            ("off", "共享游戏目录"),
            ("mod_capable", "隔离可加载模组的版本"),
            ("non_release", "隔离非正式版"),
            ("mod_capable_or_non_release", "隔离模组版本和非正式版"),
            ("all", "全部隔离"),
        ],
        FILE | LIST => &[
            ("official_first", "官方优先"),
            ("mirror_first", "镜像优先"),
            ("official_only", "仅官方"),
        ],
        CON => &[("guarded", "守护"), ("auto", "自动"), ("fixed", "固定")],
        SPEED => &[("unlimited", "不限速"), ("limited", "设置限速")],
        _ => instance_options(key),
    }
}
impl Kind {
    pub(super) fn read(&self, svc: &AppService) -> Result<Record, String> {
        Ok(match self {
            Self::Instance(id) => Record::Instance(Box::new(InstanceLaunch::read(id, svc)?)),
            Self::Game => Record::Game(svc.launch_defaults().map_err(|e| e.message)?),
            Self::Isolation => Record::Isolation(
                svc.launcher_state()
                    .map_err(|e| e.message)?
                    .isolation_policy,
            ),
            Self::Downloads => {
                Record::Downloads(svc.launcher_state().map_err(|e| e.message)?.settings)
            }
        })
    }
}
impl Record {
    pub(super) fn fields(&self) -> Values {
        let mut f = Values::new();
        match self {
            Self::Instance(doc) => return doc.fields(),
            Self::Isolation(i) => {
                f.insert(ISO, i.as_str().into());
            }
            Self::Downloads(s) => {
                let d = &s.download;
                for (k, v) in [
                    (FILE, s.sources.file_downloads.as_str()),
                    (LIST, s.sources.version_list.as_str()),
                    (
                        CON,
                        match d.concurrency {
                            ConcurrencyLimit::Auto => "auto",
                            ConcurrencyLimit::Guarded => "guarded",
                            _ => "fixed",
                        },
                    ),
                    (
                        SPEED,
                        if matches!(d.speed_limit, SpeedLimit::Unlimited) {
                            "unlimited"
                        } else {
                            "limited"
                        },
                    ),
                ] {
                    f.insert(k, v.into());
                }
                f.insert(
                    LEVEL,
                    (if let ConcurrencyLimit::Fixed { level } = d.concurrency {
                        level
                    } else {
                        8
                    })
                    .to_string(),
                );
                f.insert(
                    RATE,
                    (if let SpeedLimit::BytesPerSecond { bytes_per_second } = d.speed_limit {
                        bytes_per_second
                    } else {
                        1048576
                    })
                    .to_string(),
                );
                for (k, p) in [(TARGET, &d.target_dir), (CACHE, &d.cache_dir)] {
                    f.insert(
                        k,
                        p.as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    );
                }
            }
            Self::Game(g) => {
                let (m, mb) = match g.memory {
                    Some(MemorySetting::Fixed { megabytes }) => ("fixed", megabytes),
                    Some(MemorySetting::Auto) => ("auto", 4096),
                    _ => ("default", 4096),
                };
                let (java, min, max, path) = match &g.java {
                    JavaSelection::Range { min, max } => ("range", *min, *max, String::new()),
                    JavaSelection::Path { path } => {
                        ("path", 8, 21, path.to_string_lossy().into_owned())
                    }
                    j => (
                        if *j == JavaSelection::GameDefault {
                            "game_default"
                        } else {
                            "auto"
                        },
                        8,
                        21,
                        String::new(),
                    ),
                };
                let (wm, w, h) = match g.window {
                    GameWindow::Sized { width, height } => ("sized", width, height),
                    v => (
                        match v {
                            GameWindow::Fullscreen => "fullscreen",
                            GameWindow::Maximized => "max",
                            GameWindow::LauncherSize => "launcher",
                            _ => "default",
                        },
                        1280,
                        720,
                    ),
                };
                for (k, v) in [
                    (SMART, if g.jvm_policy.smart { "on" } else { "off" }),
                    (PRIORITY, priority_key(g.jvm_policy.priority)),
                    (MEMORY, m),
                    (JAVA, java),
                    (WINDOW, wm),
                    (
                        GC,
                        match g.gc {
                            Some(GcSetting::GenerationalZgc) => "zgc",
                            Some(GcSetting::StandardG1) => "g1",
                            Some(GcSetting::Unspecified) => "unspecified",
                            _ => "default",
                        },
                    ),
                    (
                        WAIT,
                        if g.pre_launch_wait == Some(false) {
                            "no"
                        } else {
                            "yes"
                        },
                    ),
                ] {
                    f.insert(k, v.into());
                }
                for (k, v) in [(MB, mb), (MIN, min), (MAX, max), (W, w), (H, h)] {
                    f.insert(k, v.to_string());
                }
                f.insert(EXE, path);
                f.insert(TITLE, g.window_title.clone().unwrap_or_default());
                f.insert(PRE, g.pre_launch_command.clone().unwrap_or_default());
                f.insert(
                    ARGS,
                    g.game_arguments
                        .as_ref()
                        .map(|v| v.join("\n"))
                        .unwrap_or_default(),
                );
                f.insert(
                    JVM,
                    g.jvm_arguments
                        .as_ref()
                        .map(|v| v.join("\n"))
                        .unwrap_or_default(),
                );
            }
        }
        f
    }
    pub(super) fn draft(&self, v: &Values) -> Result<Self, String> {
        if let Self::Instance(doc) = self {
            return doc.draft(v).map(|doc| Self::Instance(Box::new(doc)));
        }
        let base = self.fields();
        let changed = |keys: &[&str]| keys.iter().any(|k| base[*k] != v[*k]);
        let number = |k: &str| {
            v[k].trim()
                .parse::<i32>()
                .map_err(|_| format!("{k}需要填写整数。"))
        };
        let nonempty = |k: &str| (!v[k].is_empty()).then(|| v[k].clone());
        Ok(match self {
            Self::Instance(_) => unreachable!("handled by the instance editor"),
            Self::Isolation(_) => Self::Isolation(match v[ISO].as_str() {
                "all" => IsolationPolicy::All,
                "mod_capable" => IsolationPolicy::ModCapable,
                "non_release" => IsolationPolicy::NonRelease,
                "mod_capable_or_non_release" => IsolationPolicy::ModCapableOrNonRelease,
                _ => IsolationPolicy::Off,
            }),
            Self::Downloads(s) => {
                let mut n = s.clone();
                let src = |k: &str| match v[k].as_str() {
                    "official_only" => SourcePreference::OfficialOnly,
                    "mirror_first" => SourcePreference::MirrorFirst,
                    _ => SourcePreference::OfficialFirst,
                };
                n.sources.file_downloads = src(FILE);
                n.sources.version_list = src(LIST);
                n.download.concurrency = match v[CON].as_str() {
                    "auto" => ConcurrencyLimit::Auto,
                    "fixed" => ConcurrencyLimit::Fixed {
                        level: v[LEVEL]
                            .trim()
                            .parse()
                            .map_err(|_| "固定并发数需要填写 1 至 256 的整数。")?,
                    },
                    _ => ConcurrencyLimit::Guarded,
                };
                n.download.speed_limit = if v[SPEED] == "limited" {
                    SpeedLimit::BytesPerSecond {
                        bytes_per_second: v[RATE]
                            .trim()
                            .parse()
                            .map_err(|_| "限速需要填写正整数。")?,
                    }
                } else {
                    SpeedLimit::Unlimited
                };
                for (k, dest) in [
                    (TARGET, &mut n.download.target_dir),
                    (CACHE, &mut n.download.cache_dir),
                ] {
                    if changed(&[k]) {
                        *dest = nonempty(k).map(PathBuf::from);
                        if dest.as_ref().is_some_and(|p| !p.is_absolute()) {
                            return Err(format!("{k}需要绝对路径。"));
                        }
                    }
                }
                n.validate().map_err(|e| e.message)?;
                Self::Downloads(n)
            }
            Self::Game(g) => {
                let mut n = g.clone();
                if changed(&[MEMORY]) || v[MEMORY] == "fixed" && changed(&[MB]) {
                    n.memory = match v[MEMORY].as_str() {
                        "fixed" => Some(MemorySetting::Fixed {
                            megabytes: number(MB)?,
                        }),
                        "auto" => Some(MemorySetting::Auto),
                        "default" => None,
                        _ => return Err("未知默认内存策略。".into()),
                    };
                }
                if changed(&[JAVA])
                    || v[JAVA] == "range" && changed(&[MIN, MAX])
                    || v[JAVA] == "path" && changed(&[EXE])
                {
                    n.java = match v[JAVA].as_str() {
                        "game_default" => JavaSelection::GameDefault,
                        "range" => JavaSelection::Range {
                            min: number(MIN)?,
                            max: number(MAX)?,
                        },
                        "path" => JavaSelection::Path {
                            path: nonempty(EXE).ok_or("请选择 Java 可执行文件。")?.into(),
                        },
                        _ => JavaSelection::Auto,
                    };
                }
                if changed(&[WINDOW]) || v[WINDOW] == "sized" && changed(&[W, H]) {
                    n.window = draft_window(v)?;
                }
                if changed(&[TITLE]) {
                    n.window_title = nonempty(TITLE);
                }
                if changed(&[SMART]) {
                    n.jvm_policy.smart = v[SMART] == "on";
                }
                if changed(&[PRIORITY]) {
                    n.jvm_policy.priority =
                        priority_value(&v[PRIORITY]).ok_or("请选择进程优先级")?;
                }
                if changed(&[GC]) {
                    n.gc = match v[GC].as_str() {
                        "zgc" => Some(GcSetting::GenerationalZgc),
                        "g1" => Some(GcSetting::StandardG1),
                        "unspecified" => Some(GcSetting::Unspecified),
                        _ => None,
                    };
                }
                for (k, dest) in [(JVM, &mut n.jvm_arguments), (ARGS, &mut n.game_arguments)] {
                    if changed(&[k]) {
                        *dest = argument_lines(&v[k]);
                    }
                }
                if changed(&[PRE]) {
                    n.pre_launch_command = nonempty(PRE);
                    if n.pre_launch_command.is_none() {
                        n.pre_launch_wait = None
                    }
                }
                if n.pre_launch_command.is_some() && changed(&[WAIT]) {
                    n.pre_launch_wait = Some(v[WAIT] == "yes");
                }
                n.validate().map_err(|e| e.message)?;
                Self::Game(n)
            }
        })
    }
    pub(super) fn save(self, old: &Self, svc: &AppService) -> Result<Self, String> {
        if let (Self::Instance(next), Self::Instance(before)) = (&self, old) {
            return next
                .save(before, svc)
                .map(|doc| Self::Instance(Box::new(doc)));
        }
        match (&self, old) {
            (Self::Game(n), Self::Game(o)) => svc.save_launch_defaults(n.clone(), o.clone()),
            (Self::Isolation(n), Self::Isolation(o)) => svc.save_isolation_policy(*n, *o),
            (Self::Downloads(n), Self::Downloads(o)) => {
                for (k, new, old) in [
                    (TARGET, &n.download.target_dir, &o.download.target_dir),
                    (CACHE, &n.download.cache_dir, &o.download.cache_dir),
                ] {
                    if new != old && new.as_ref().is_some_and(|p| !p.is_dir()) {
                        return Err(format!("{k}不存在，请重新选择。"));
                    }
                }
                svc.set_launcher_settings_if_unchanged(
                    SetLauncherSettingsRequest {
                        settings: n.clone(),
                    },
                    Some(o),
                )
                .map(|_| ())
            }
            _ => unreachable!("same editor kind"),
        }
        .map_err(|e| e.message)?;
        Ok(self)
    }
}

fn argument_lines(text: &str) -> Option<Vec<String>> {
    let lines: Vec<_> = text
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .collect();
    (!lines.is_empty()).then_some(lines)
}

fn draft_window(v: &Values) -> Result<GameWindow, String> {
    let dim = |k| {
        v[k].trim()
            .parse::<i32>()
            .map_err(|_| format!("{k}需要填写整数。"))
    };
    Ok(match v[WINDOW].as_str() {
        "launcher" => GameWindow::LauncherSize,
        "max" => GameWindow::Maximized,
        "fullscreen" => GameWindow::Fullscreen,
        "sized" => GameWindow::Sized {
            width: dim(W)?,
            height: dim(H)?,
        },
        _ => GameWindow::Default,
    })
}

#[test]
fn global_memory_distinguishes_default_from_explicit_auto() {
    let base = Record::Game(LaunchDefaults::default());
    let mut v = base.fields();
    assert_eq!(v[MEMORY], "default");
    v.insert(MEMORY, "auto".into());
    let auto = base.draft(&v).unwrap();
    assert!(matches!(&auto,Record::Game(g) if g.memory==Some(MemorySetting::Auto)));
    v.insert(MEMORY, "default".into());
    assert!(auto.draft(&v).unwrap() == base);
}
