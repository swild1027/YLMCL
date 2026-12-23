use super::*;

#[derive(Default)]
pub(in crate::server) struct Import {
    pub open: bool,
    pub path: Option<PathBuf>,
    pub preview: Option<(PathBuf, Preview)>,
    pub issue: Option<String>,
    pub reading: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::server) struct Preview {
    pub name: String,
    pub kind: String,
    pub version: Option<String>,
    pub worlds: Vec<String>,
    pub scripts: Vec<String>,
    pub jars: Vec<String>,
    pub launch_jar: Option<String>,
    #[serde(default)]
    pub managed: bool,
    pub registration_proof: Option<String>,
    #[serde(default)]
    pub mcdr: bool,
    pub mcdr_child: Option<String>,
    #[serde(default)]
    pub mcdr_parent: bool,
    #[serde(default)]
    pub fabric_layout: bool,
}

impl Preview {
    // Never navigate to an arbitrary absolute or multi-component path sent
    // across IPC, even when an older manager produced the preview.
    pub(in crate::server) fn child_name(&self) -> Option<&str> {
        let name = self.mcdr_child.as_deref()?;
        (self.mcdr
            && !name.contains(['/', '\\', ':'])
            && matches!(
                std::path::Path::new(name).components().next(),
                Some(std::path::Component::Normal(_))
            ))
        .then_some(name)
    }
}

impl Workspace {
    pub(crate) fn drop_server(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if !self.active || self.import.reading || self.writing {
            self.notice = Some(Err("操作尚未完成，请稍后再拖入服务器目录。".into()));
            cx.notify();
            return;
        }
        self.goto(Tab::Library, cx);
        self.import.open = true;
        self.import.path = Some(path);
        self.import.preview = None;
        self.import.issue = None;
        self.inspect_import(cx);
    }

    pub(in crate::server) fn browse_import(&mut self, cx: &mut Context<Self>) {
        if self.import.reading || self.writing {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择本机服务器目录".into()),
        });
        self.import.reading = true;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let choice = prompt
                .await
                .map_err(|_| "文件选择器已关闭".to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            let _ = view.update(cx, |s, cx| {
                s.import.reading = false;
                match choice {
                    Ok(Some(mut paths)) => {
                        if let Some(path) = paths.pop() {
                            s.import.path = Some(path);
                            s.import.preview = None;
                            s.import.issue = None;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => s.import.issue = Some(e),
                }
                cx.notify()
            });
        })
        .detach();
    }

    pub(in crate::server) fn inspect_import(&mut self, cx: &mut Context<Self>) {
        if self.import.reading || self.writing {
            return;
        }
        let Some(path) = self.import.path.clone() else {
            return;
        };
        let data = self.data.clone();
        self.import.reading = true;
        self.import.preview = None;
        self.import.issue = None;
        let scan = self.runtime.spawn_blocking(move || {
            let facts = decode::<Preview>(
                request(&data, json!({"op":"inspect","root":path}))?,
                "inspect",
            )?;
            Ok((path, facts))
        });
        cx.spawn(async move |view, cx| {
            let result = scan.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.import.reading = false;
                match result {
                    Ok(preview) => s.import.preview = Some(preview),
                    Err(e) => s.import.issue = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::server) fn register_import(&mut self, cx: &mut Context<Self>) {
        let Some((path, preview)) = self.import.preview.as_ref() else {
            return;
        };
        if self.import.reading || preview.mcdr || self.import.path.as_ref() != Some(path) {
            return;
        }
        let mut request_body = json!({"op":"register","root":path});
        if let Some(proof) = &preview.registration_proof {
            request_body["registrationProof"] = json!(proof);
        }
        if !self.begin_write(cx) {
            return;
        }
        let data = self.data.clone();
        let scan = self
            .runtime
            .spawn_blocking(move || decode::<ServerRow>(request(&data, request_body)?, "register"));
        cx.spawn(async move |view, cx| {
            let result = scan.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                s.writing = false;
                match result {
                    Ok(row) => {
                        s.import = Import::default();
                        s.detached = None;
                        if s.active {
                            let wanted = if s.tab == Tab::Library {
                                s.tab = Tab::Overview;
                                Some(row.id)
                            } else {
                                s.selected.clone()
                            };
                            s.reload_fleet(wanted, cx);
                        }
                    }
                    Err(e) => s.import.issue = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
