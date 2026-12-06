use crate::file_work::FileWork;
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{collections::HashMap, path::PathBuf, sync::Arc};
use ylmcl_app::AppService;
#[cfg(windows)]
use ylmcl_contract::{ExportVersionLaunchScriptRequest, ExportVersionLaunchScriptResponse};
use ylmcl_contract::{ExportVersionZipRequest, ExportVersionZipResponse};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Choosing,
    Writing,
}

#[derive(Clone, Copy)]
enum Kind {
    Zip,
    #[cfg(windows)]
    Script,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            #[cfg(windows)]
            Self::Script => "cmd",
        }
    }
}

enum Receipt {
    Zip(ExportVersionZipResponse),
    #[cfg(windows)]
    Script(ExportVersionLaunchScriptResponse),
}

#[derive(Default)]
struct Exports {
    zip: Entry,
    #[cfg(windows)]
    script: Entry,
}

impl Exports {
    fn entry(&self, kind: Kind) -> &Entry {
        match kind {
            Kind::Zip => &self.zip,
            #[cfg(windows)]
            Kind::Script => &self.script,
        }
    }

    fn entry_mut(&mut self, kind: Kind) -> &mut Entry {
        match kind {
            Kind::Zip => &mut self.zip,
            #[cfg(windows)]
            Kind::Script => &mut self.script,
        }
    }
}

#[derive(Default)]
struct Entry {
    phase: Phase,
    receipt: Option<Receipt>,
    error: Option<String>,
}

// The launcher owns an in-session receipt per instance. Leaving a tab,
// navigating to another game or recreating a window does not own the writer.
pub(crate) struct Archives {
    service: Arc<AppService>,
    files: FileWork,
    directory: PathBuf,
    entries: HashMap<String, Exports>,
}

impl Archives {
    pub(crate) fn new(service: Arc<AppService>, files: FileWork, directory: PathBuf) -> Self {
        Self {
            service,
            files,
            directory,
            entries: HashMap::new(),
        }
    }

    fn choose(&mut self, kind: Kind, id: String, title: String, cx: &mut Context<Self>) {
        let state = self.entries.entry(id.clone()).or_default().entry_mut(kind);
        if state.phase != Phase::Idle {
            return;
        }
        state.phase = Phase::Choosing;
        state.error = None;
        let name = suggested_name(&title, kind);
        let picker = cx.prompt_for_new_path(&self.directory, Some(&name));
        let svc = self.service.clone();
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let selection = picker
                .await
                .map_err(|_| "保存文件选择器已关闭。".to_owned())
                .and_then(|result| result.map_err(|e| e.to_string()));
            let target = match selection {
                Ok(Some(path)) => export_destination(path, kind).map(Some),
                other => other,
            };
            let result = match target {
                Ok(Some(path)) => {
                    let publish_here = path.parent().map(ToOwned::to_owned);
                    let _ = view.update(cx, |s, cx| {
                        s.entries
                            .get_mut(&id)
                            .expect("in-flight export")
                            .entry_mut(kind)
                            .phase = Phase::Writing;
                        if let Some(folder) = publish_here {
                            s.directory = folder;
                        }
                        cx.notify();
                    });
                    let target = id.clone();
                    files
                        .run(move || match kind {
                            Kind::Zip => svc
                                .export_version_zip(ExportVersionZipRequest {
                                    instance_id: target,
                                    target_path: path,
                                    overwrite: false,
                                })
                                .map(Receipt::Zip),
                            #[cfg(windows)]
                            Kind::Script => svc
                                .export_version_launch_script(ExportVersionLaunchScriptRequest {
                                    instance_id: target,
                                    target_path: path,
                                    overwrite: false,
                                })
                                .map(Receipt::Script),
                        })
                        .await
                        .and_then(|r| r.map_err(|e| e.message))
                        .map(Some)
                }
                other => other.map(|_| None),
            };
            let _ = view.update(cx, |s, cx| {
                let state = s
                    .entries
                    .get_mut(&id)
                    .expect("in-flight export")
                    .entry_mut(kind);
                state.phase = Phase::Idle;
                match result {
                    Ok(Some(receipt)) => state.receipt = Some(receipt),
                    Ok(None) => {}
                    Err(error) => state.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

fn suggested_name(title: &str, kind: Kind) -> String {
    let clean: String = title
        .chars()
        .map(|ch| {
            if ch.is_control() || r#"<>:"/\|?*"#.contains(ch) {
                '_'
            } else {
                ch
            }
        })
        .take(72)
        .collect();
    format!(
        "YLMCL-{}.{}",
        if clean.trim().is_empty() {
            "游戏实例"
        } else {
            clean.trim()
        },
        kind.extension(),
    )
}

fn export_destination(mut path: PathBuf, kind: Kind) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("请选择绝对保存路径。".into());
    }
    match path.extension() {
        None => {
            path.set_extension(kind.extension());
        }
        Some(ext) if ext.eq_ignore_ascii_case(kind.extension()) => {}
        _ => return Err(format!("请保存为 .{} 文件。", kind.extension())),
    }
    Ok(path)
}

pub(super) struct Panel {
    manager: Entity<Archives>,
    id: String,
    title: String,
    _archive: Subscription,
    skipped: crate::disclosure::Disclosure,
    copied: Option<PathBuf>,
    #[cfg(windows)]
    script_installed: bool,
}

impl Panel {
    pub(super) fn new(
        manager: Entity<Archives>,
        id: String,
        title: String,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&manager, |_: &mut Self, _, cx| cx.notify());
        Self {
            manager,
            id,
            title,
            _archive: subscription,
            skipped: Default::default(),
            copied: None,
            #[cfg(windows)]
            script_installed: false,
        }
    }

    pub(super) fn set_title(&mut self, title: String) {
        self.title = title;
    }

    #[cfg(windows)]
    pub(super) fn set_script_installed(&mut self, installed: bool) {
        self.script_installed = installed;
    }

    fn start(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let title = self.title.clone();
        self.manager
            .update(cx, |arch, cx| arch.choose(kind, id, title, cx));
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let state = self
            .manager
            .read(cx)
            .entries
            .get(&self.id)
            .map(|v| v.entry(Kind::Zip));
        let phase = state.map(|p| p.phase).unwrap_or_default();
        let receipt = state.and_then(|v| v.receipt.as_ref());
        let error = state.and_then(|v| v.error.clone());
        let mut out=div().w_full().min_w_0().flex().flex_col().gap_3().p_4()
            .rounded(t.radius).border_1().border_color(t.border).bg(t.secondary)
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("导出版本"))
            .child(div().text_sm().text_color(t.muted_foreground)
                .child("将游戏与加载器清单、已启用的 Mod 和配置打包为 ZIP。这不是存档备份，分享前请核对包里的配置。"))
            .child(div().flex().child(Button::new("export-instance-zip").primary()
                .label(match phase {Phase::Choosing=>"选择保存位置…",Phase::Writing=>"正在导出…",Phase::Idle=>"开始导出"})
                .disabled(phase!=Phase::Idle).on_click(cx.listener(|s,_,_,cx|s.start(Kind::Zip, cx)))))
            .when(phase==Phase::Writing,|d|d.child(div().id("zip-writing").role(Role::Status)
                .aria_label("正在写入 ZIP").child("正在写入 ZIP。可以离开此页，回来后仍可查看结果。")))
            .children(error.map(|e|div().id("zip-error").role(Role::Alert).aria_label(e.clone())
                .text_color(t.danger).child(e)));
        if let Some(Receipt::Zip(v)) = receipt {
            let path = v.path.clone();
            let target = path.clone();
            let headline = format!(
                "最近一次导出 · {} 项 · {}",
                v.entries,
                crate::transfers::bytes(v.bytes)
            );
            out = out.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .pt_3()
                    .border_t_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .id("zip-receipt")
                            .role(Role::Status)
                            .aria_label(headline.clone())
                            .test_support()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(headline),
                    )
                    .child(div().min_w_0().text_sm().child(path.display().to_string()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("zip-reveal")
                                    .outline()
                                    .label("定位文件")
                                    .on_click(move |_, _, cx| cx.reveal_path(&target)),
                            )
                            .child(
                                Button::new("zip-copy")
                                    .ghost()
                                    .label(if self.copied.as_ref() == Some(&path) {
                                        "已复制路径"
                                    } else {
                                        "复制文件路径"
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            path.display().to_string(),
                                        ));
                                        s.copied = Some(path.clone());
                                        cx.notify();
                                    })),
                            ),
                    )
                    .when(!v.skipped.is_empty(), |d| {
                        let mark = self.skipped.open();
                        d.child(
                            div().flex().child(
                                Button::new("zip-skipped")
                                    .ghost()
                                    .aria_expanded(mark)
                                    .accessibility_label("未收录的项目")
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(self.skipped.arrow(w, cx))
                                            .child(format!("未收录的项目（{}）", v.skipped.len())),
                                    )
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.skipped.toggle(cx.reduce_motion());
                                        cx.notify();
                                    })),
                            ),
                        )
                        .when(mark, |d| {
                            d.children(v.skipped.iter().map(|v| div().text_sm().child(v.clone())))
                        })
                    }),
            );
        }
        let page = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(out);
        #[cfg(windows)]
        let page = page.child(self.script_card(cx));
        page
    }
}

#[cfg(windows)]
impl Panel {
    fn script_card(&self, cx: &Context<Self>) -> Div {
        let t = cx.theme();
        let entry = self
            .manager
            .read(cx)
            .entries
            .get(&self.id)
            .map(|s| s.entry(Kind::Script));
        let phase = entry.map(|s| s.phase).unwrap_or_default();
        let receipt = entry.and_then(|s| s.receipt.as_ref());
        let mut card = div().w_full().min_w_0().flex().flex_col().gap_3().p_4()
            .rounded(t.radius).border_1().border_color(t.border).bg(t.secondary)
            .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Windows 启动脚本"))
            .child(div().text_sm().text_color(t.muted_foreground).child(
                "生成 .cmd 直接启动这个实例，不改首页选择，也不打包游戏。脚本引用当前启动器和资料目录；移动后请重新导出。"
            ))
            .when(!self.script_installed, |d| d.child(div().text_sm().text_color(t.muted_foreground)
                .child("请先安装此实例，再导出启动脚本。")))
            .child(div().child(Button::new("export-instance-launch-script").outline()
                .label(match phase { Phase::Choosing => "选择保存位置…", Phase::Writing => "正在写入…", Phase::Idle => "导出启动脚本…" })
                .disabled(!self.script_installed || phase != Phase::Idle)
                .on_click(cx.listener(|s, _, _, cx| s.start(Kind::Script, cx)))))
            .children(entry.and_then(|s| s.error.as_ref()).map(|e| div().id("launch-script-error")
                .role(Role::Alert).aria_label(e.clone()).test_support().text_color(t.danger).child(e.clone())));
        if let Some(Receipt::Script(result)) = receipt {
            let path = result.target_path.clone();
            let text = path.display().to_string();
            let reveal = path.clone();
            card = card.child(
                div()
                    .id("launch-script-receipt")
                    .test_support()
                    .role(Role::Status)
                    .aria_label(format!("脚本已保存：{text}"))
                    .border_t_1()
                    .border_color(t.border)
                    .pt_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("脚本已保存"))
                    .child(div().min_w_0().text_sm().child(text.clone()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("launch-script-reveal")
                                    .ghost()
                                    .label("定位文件")
                                    .on_click(move |_, _, cx| cx.reveal_path(&reveal)),
                            )
                            .child(
                                Button::new("launch-script-copy")
                                    .ghost()
                                    .label(if self.copied.as_ref() == Some(&path) {
                                        "已复制路径"
                                    } else {
                                        "复制文件路径"
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            text.clone(),
                                        ));
                                        s.copied = Some(path.clone());
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        }
        card
    }
}

#[cfg(all(test, feature = "headless-ui"))]
mod tests {
    use super::{Archives, FileWork, Panel};
    use gpui_kit::{
        AppContext as _, TestAppContext,
        component::Root,
        px, size,
        test::{TestAppContextExt, TestWindowExt},
    };
    use std::{fs, sync::Arc, time::Duration};
    use ylmcl_app::{AppConfig, AppService};
    use ylmcl_contract::{CreateInstanceRequest, EXPORT_MANIFEST_ENTRY};

    #[gpui_kit::test]
    async fn instance_zip_writes_manifest_and_config_and_retains_receipt(cx: &mut TestAppContext) {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let service = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(data.clone()),
                ..AppConfig::default()
            })
            .unwrap(),
        );
        let instance = service
            .create_instance(CreateInstanceRequest {
                name: "隔离实例".into(),
                version: "1.20.1".into(),
                components: vec![],
                source: None,
                java: None,
                player_name: None,
                memory_mb: None,
            })
            .unwrap();
        let writable = service
            .instance_directories(&instance.id)
            .unwrap()
            .writable_dir;
        fs::create_dir_all(writable.join("config")).unwrap();
        fs::create_dir_all(writable.join("saves/local")).unwrap();
        fs::write(writable.join("config/shared-mode.cfg"), b"shared-setting").unwrap();
        fs::write(
            writable.join("saves/local/world.dat"),
            b"private-fixture-save",
        )
        .unwrap();
        cx.update(gpui_kit::init);
        let manager = cx.update(|cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            cx.new(|_| Archives::new(service, files, data))
        });
        let id = instance.id.clone();
        let window = cx.open_window(size(px(760.), px(630.)), |w, cx| {
            let panel =
                cx.new(|cx| Panel::new(manager.clone(), id.clone(), instance.name.clone(), cx));
            Root::new(panel, w, cx)
        });
        cx.update_window(window.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("export-instance-zip", cx);
        })
        .unwrap();
        let target = temp.path().join("isolated-export.zip");
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        cx.wait_for(window.into(), Duration::from_secs(4), |w, _| {
            w.try_find("zip-receipt").is_some()
        })
        .await;
        let bytes = fs::read(&target).unwrap();
        assert!(bytes.starts_with(b"PK"));
        let has = |value: &[u8]| bytes.windows(value.len()).any(|chunk| chunk == value);
        assert!(has(EXPORT_MANIFEST_ENTRY.as_bytes()));
        assert!(has(b"config/shared-mode.cfg"));
        assert!(has(b"shared-setting"));
        assert!(!has(b"private-fixture-save"));
        assert!(!has(b"saves/local/world.dat"));
        let reopened = cx.open_window(size(px(760.), px(630.)), |w, cx| {
            let panel = cx.new(|cx| Panel::new(manager, id, instance.name, cx));
            Root::new(panel, w, cx)
        });
        cx.update_window(reopened.into(), |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("zip-receipt").visible());
        })
        .unwrap();
    }

    #[cfg(windows)]
    #[gpui_kit::test]
    async fn launch_script_picker_preserves_existing_files_and_keeps_a_receipt(
        cx: &mut TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("启动资料!");
        let app = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(data.clone()),
                ..AppConfig::default()
            })
            .unwrap(),
        );
        let row = app
            .create_instance(CreateInstanceRequest::new("中文实例", "1.20.1"))
            .unwrap();
        cx.update(gpui_kit::init);
        let manager = cx.update(|cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            cx.new(|_| Archives::new(app, files, data))
        });
        let id = row.id.clone();
        let window = cx.open_window(size(px(820.), px(730.)), |w, cx| {
            let panel = cx.new(|cx| {
                let mut panel = Panel::new(manager.clone(), id.clone(), row.name.clone(), cx);
                panel.set_script_installed(true);
                panel
            });
            Root::new(panel, w, cx)
        });
        let start = |cx: &mut TestAppContext| {
            cx.update_window(window.into(), |_, w, cx| {
                w.click("export-instance-launch-script", cx)
            })
            .unwrap()
        };
        start(cx);
        let destination = root.path().join("游戏");
        cx.simulate_new_path_selection(|_| Some(destination.clone()));
        let wait = Duration::from_secs(4);
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("launch-script-receipt").is_some()
        })
        .await;
        let path = destination.with_extension("cmd");
        let script = fs::read_to_string(&path).unwrap();
        assert!(script.contains(&format!("--launch-instance={id}")));
        assert!(script.contains("启动资料!"));
        assert!(script.contains("exit /b %ERRORLEVEL%"));

        fs::write(&path, b"existing user data").unwrap();
        start(cx);
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.wait_for(window.into(), wait, |w, _| {
            w.try_find("launch-script-error").is_some()
        })
        .await;
        assert_eq!(fs::read(&path).unwrap(), b"existing user data");
        cx.update_window(window.into(), |_, w, _| {
            assert!(w.find("launch-script-receipt").visible());
        })
        .unwrap();
    }
}
