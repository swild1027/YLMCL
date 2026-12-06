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
use ylmcl_contract::{ExportVersionZipRequest, ExportVersionZipResponse};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Choosing,
    Writing,
}

#[derive(Default)]
struct Entry {
    phase: Phase,
    receipt: Option<ExportVersionZipResponse>,
    error: Option<String>,
}

// The launcher owns an in-session receipt per instance. Leaving a tab,
// navigating to another game or recreating a window does not own the writer.
pub(crate) struct Archives {
    service: Arc<AppService>,
    files: FileWork,
    directory: PathBuf,
    entries: HashMap<String, Entry>,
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

    fn choose(&mut self, id: String, title: String, cx: &mut Context<Self>) {
        let state = self.entries.entry(id.clone()).or_default();
        if state.phase != Phase::Idle {
            return;
        }
        state.phase = Phase::Choosing;
        state.error = None;
        let name = suggested_name(&title);
        let picker = cx.prompt_for_new_path(&self.directory, Some(&name));
        let svc = self.service.clone();
        let files = self.files.clone();
        cx.spawn(async move |view, cx| {
            let selection = picker
                .await
                .map_err(|_| "保存文件选择器已关闭。".to_owned())
                .and_then(|result| result.map_err(|e| e.to_string()));
            let target = match selection {
                Ok(Some(path)) => archive_destination(path).map(Some),
                other => other,
            };
            let result = match target {
                Ok(Some(path)) => {
                    let publish_here = path.parent().map(ToOwned::to_owned);
                    let _ = view.update(cx, |s, cx| {
                        s.entries.get_mut(&id).expect("in-flight archive").phase = Phase::Writing;
                        if let Some(folder) = publish_here {
                            s.directory = folder;
                        }
                        cx.notify();
                    });
                    let req = ExportVersionZipRequest {
                        instance_id: id.clone(),
                        target_path: path,
                        overwrite: false,
                    };
                    files
                        .run(move || svc.export_version_zip(req))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.message))
                        .map(Some)
                }
                other => other.map(|_| None),
            };
            let _ = view.update(cx, |s, cx| {
                let state = s.entries.get_mut(&id).expect("in-flight archive");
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

fn suggested_name(title: &str) -> String {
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
        "YLMCL-{}.zip",
        if clean.trim().is_empty() {
            "游戏实例"
        } else {
            clean.trim()
        }
    )
}

fn archive_destination(mut path: PathBuf) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("请选择 ZIP 的绝对保存路径。".into());
    }
    match path.extension() {
        None => {
            path.set_extension("zip");
        }
        Some(ext) if ext.eq_ignore_ascii_case("zip") => {}
        _ => return Err("版本包需保存为 .zip 文件。".into()),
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
        }
    }

    pub(super) fn set_title(&mut self, title: String) {
        self.title = title;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let title = self.title.clone();
        self.manager
            .update(cx, |arch, cx| arch.choose(id, title, cx));
    }
}

impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let state = self.manager.read(cx).entries.get(&self.id);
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
                .disabled(phase!=Phase::Idle).on_click(cx.listener(|s,_,_,cx|s.start(cx)))))
            .when(phase==Phase::Writing,|d|d.child(div().id("zip-writing").role(Role::Status)
                .aria_label("正在写入 ZIP").child("正在写入 ZIP。可以离开此页，回来后仍可查看结果。")))
            .children(error.map(|e|div().id("zip-error").role(Role::Alert).aria_label(e.clone())
                .text_color(t.danger).child(e)));
        if let Some(v) = receipt {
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
        out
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
}
