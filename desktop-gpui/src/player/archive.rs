mod selection;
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
    GameData,
    #[cfg(windows)]
    Script,
}

impl Kind {
    fn extension(self) -> &'static str {
        match self {
            Self::Zip | Self::GameData => "zip",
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
    game_data: Entry,
    #[cfg(windows)]
    script: Entry,
}

impl Exports {
    fn entry(&self, kind: Kind) -> &Entry {
        match kind {
            Kind::Zip => &self.zip,
            Kind::GameData => &self.game_data,
            #[cfg(windows)]
            Kind::Script => &self.script,
        }
    }

    fn entry_mut(&mut self, kind: Kind) -> &mut Entry {
        match kind {
            Kind::Zip => &mut self.zip,
            Kind::GameData => &mut self.game_data,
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
    editors: HashMap<String, Entity<selection::Editor>>,
}

impl Archives {
    pub(crate) fn new(service: Arc<AppService>, files: FileWork, directory: PathBuf) -> Self {
        Self {
            service,
            files,
            directory,
            entries: HashMap::new(),
            editors: HashMap::new(),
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
                            Kind::GameData => {
                                svc.export_game_data(&target, &path).map(Receipt::Zip)
                            }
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
        "YLMCL-{}{}.{}",
        if clean.trim().is_empty() {
            "游戏实例"
        } else {
            clean.trim()
        },
        if matches!(kind, Kind::GameData) {
            "-玩家资料"
        } else {
            ""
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
    editor: Option<Entity<selection::Editor>>,
    more: bool,
    skipped: crate::disclosure::Disclosure,
    migration_skipped: crate::disclosure::Disclosure,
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
            editor: None,
            more: false,
            skipped: Default::default(),
            migration_skipped: Default::default(),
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
        let page = div().w_full().min_w_0().flex().flex_col().gap_3();
        if let Some(editor) = &self.editor {
            return page.child(self.selection_bar(cx)).child(editor.clone());
        }
        let current = self.manager.read(cx).entries.get(&self.id);
        let has = |kind| {
            current.is_some_and(|e| {
                let s = e.entry(kind);
                s.phase != Phase::Idle || s.receipt.is_some() || s.error.is_some()
            })
        };
        let active_data = has(Kind::GameData);
        let active_zip = has(Kind::Zip);
        #[cfg(windows)]
        let active_script = has(Kind::Script);
        let mut page = page;
        if !self.more {
            page = page.child(self.selection_bar(cx));
        }
        let page = page.child(
            crate::ui::settings_row(
                "other-exports",
                "更多工具",
                "快速备份、旧版 ZIP 和启动脚本",
                assets::IconName::Archive,
                self.more,
                cx,
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.more = !s.more;
                cx.notify()
            })),
        );
        let mut page = page;
        if self.more || active_data {
            page = page.child(self.zip_card(Kind::GameData, w, cx));
        }
        if self.more || active_zip {
            page = page.child(self.zip_card(Kind::Zip, w, cx));
        }
        #[cfg(windows)]
        if self.more || active_script {
            page = page.child(self.script_card(cx));
        }
        page
    }
}

impl Panel {
    fn omitted(&mut self, kind: Kind) -> &mut crate::disclosure::Disclosure {
        if matches!(kind, Kind::GameData) {
            &mut self.migration_skipped
        } else {
            &mut self.skipped
        }
    }

    fn zip_card(&mut self, kind: Kind, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let migration = matches!(kind, Kind::GameData);
        let (start_id, writing_id, error_id, receipt_id, reveal_id, copy_id, skipped_id) =
            if migration {
                (
                    "export-game-data",
                    "game-data-writing",
                    "game-data-error",
                    "game-data-receipt",
                    "game-data-reveal",
                    "game-data-copy",
                    "game-data-skipped",
                )
            } else {
                (
                    "export-instance-zip",
                    "zip-writing",
                    "zip-error",
                    "zip-receipt",
                    "zip-reveal",
                    "zip-copy",
                    "zip-skipped",
                )
            };
        let t = cx.theme();
        let state = self
            .manager
            .read(cx)
            .entries
            .get(&self.id)
            .map(|v| v.entry(kind));
        let phase = state.map(|p| p.phase).unwrap_or_default();
        let receipt = state.and_then(|v| v.receipt.as_ref());
        let error = state.and_then(|v| v.error.clone());
        let mut out=crate::ui::panel(cx).gap_2()
            .child(crate::ui::row()
                .child(crate::ui::icon(if migration{assets::IconName::Archive}else{assets::IconName::Box}).text_color(t.primary))
                .child(crate::ui::section(if migration {"备份我的游戏资料"} else {"只带走模组与配置"}))
                .child(crate::ui::tag(if migration{"私人迁移"}else{"旧版 ZIP"},t.muted_foreground)))
            .child(crate::ui::note(if migration {
                "包含存档、设置、模组和常见资料。请先退出游戏。游戏程序、Java、账号和未列出的目录不在包内。文件可能含私有地址和配置，请勿直接分享。"
            }else{
                "沿用旧版 ZIP 格式，仅包含已启用的模组和配置。分享前请先核对隐私和文件许可。"
            },cx))
            .child(div().flex().child(Button::new(start_id).outline()
                .label(match phase {Phase::Choosing=>"选择保存位置…",Phase::Writing=>"正在导出…",Phase::Idle if migration=>"备份为 ZIP…",Phase::Idle=>"导出旧版 ZIP…"})
                .disabled(phase!=Phase::Idle).on_click(cx.listener(move |s,_,_,cx|s.start(kind, cx)))))
            .when(phase==Phase::Writing,|d|d.child(div().id(writing_id).role(Role::Status)
                .aria_label("正在写入 ZIP").child("正在写入 ZIP。可以离开此页，回来后仍可查看结果。")))
            .children(error.map(|e|div().id(error_id).role(Role::Alert).aria_label(e.clone())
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
                            .id(receipt_id)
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
                                Button::new(reveal_id)
                                    .outline()
                                    .label("定位文件")
                                    .on_click(move |_, _, cx| cx.reveal_path(&target)),
                            )
                            .child(
                                Button::new(copy_id)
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
                        let disclosure = self.omitted(kind);
                        let mark = disclosure.open();
                        d.child(
                            div().flex().child(
                                Button::new(skipped_id)
                                    .ghost()
                                    .aria_expanded(mark)
                                    .accessibility_label("未收录的项目")
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(disclosure.arrow(w, cx))
                                            .child(format!("未收录的项目（{}）", v.skipped.len())),
                                    )
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.omitted(kind).toggle(cx.reduce_motion());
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
        out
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
        let mut card = crate::ui::panel(cx).gap_2()
            .child(crate::ui::row().child(crate::ui::icon(assets::IconName::Terminal).text_color(t.primary))
                .child(crate::ui::section("Windows 启动脚本")))
            .child(div().text_sm().text_color(t.muted_foreground).child(
                "生成 .cmd 直接启动这个实例，不改首页选择，也不打包游戏。脚本引用当前启动器和资料目录；移动后请重新导出。"
            ))
            .when(!self.script_installed, |d| d.child(div().text_sm().text_color(t.muted_foreground)
                .child("请先安装此实例，再导出启动脚本。")))
            .child(div().flex().child(Button::new("export-instance-launch-script").outline()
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
            w.click("other-exports", cx);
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

    #[gpui_kit::test]
    async fn game_data_picker_writes_a_separate_personal_archive(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("profile");
        let service = Arc::new(
            AppService::new(AppConfig {
                data_dir: Some(data.clone()),
                ..AppConfig::default()
            })
            .unwrap(),
        );
        let row = service
            .create_instance(CreateInstanceRequest::new("迁出测试", "1.21.1"))
            .unwrap();
        let game = service.instance_directories(&row.id).unwrap().writable_dir;
        fs::create_dir_all(game.join("saves/local")).unwrap();
        fs::write(game.join("saves/local/level.dat"), b"personal world").unwrap();
        cx.update(gpui_kit::init);
        let manager = cx.update(|cx| {
            let files = FileWork::Headless(cx.background_executor().clone());
            cx.new(|_| Archives::new(service, files, data))
        });
        let window = cx.open_window(size(px(760.), px(680.)), |w, cx| {
            let panel = cx.new(|cx| Panel::new(manager, row.id, row.name, cx));
            Root::new(panel, w, cx)
        });
        cx.update_window(window.into(), |_, w, cx| {
            w.click("other-exports", cx);
            w.render_frame(cx);
            w.click("export-game-data", cx)
        })
        .unwrap();
        let zip = root.path().join("player.zip");
        cx.simulate_new_path_selection(|_| Some(zip.clone()));
        cx.wait_for(window.into(), Duration::from_secs(5), |w, _| {
            w.try_find("game-data-receipt").is_some()
        })
        .await;
        let bytes = fs::read(zip).unwrap();
        for witness in [b"YLMCL-MIGRATION.json".as_slice(), b"personal world"] {
            assert!(bytes.windows(witness.len()).any(|block| block == witness));
        }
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
        cx.update_window(window.into(), |_, w, cx| w.click("other-exports", cx))
            .unwrap();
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
