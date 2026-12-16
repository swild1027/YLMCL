use super::*;
#[derive(Deserialize)]
pub(super) struct Material {
    id: String,
    label: String,
    state: String,
    filename: Option<String>,
    source: Option<String>,
    revision: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Proof {
    observed_at: u64,
    checked_files: u64,
    read_bytes: u64,
    held_external: u64,
    issue_count: u64,
    issues: Vec<Issue>,
}
#[derive(Deserialize)]
struct Issue {
    path: String,
    reason: String,
}
const STATES: [(&str, &str); 4] = [
    ("held", "已留存文件"),
    ("source", "只有来源"),
    ("missing", "还缺文件"),
    ("unknown", "待核对"),
];
fn state(k: &str) -> &str {
    STATES.iter().find(|a| a.0 == k).map_or(k, |a| a.1)
}
pub(super) struct Materials {
    proof: Disclosure,
    external: Disclosure,
    export: Disclosure,
    status: Picker,
    kind: String,
    name: Entity<InputState>,
    source: Entity<InputState>,
    file: Entity<InputState>,
    dest: Entity<InputState>,
    _sub: Subscription,
}
impl Materials {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Archive>) -> Self {
        let status = picker::new(w, cx);
        let sub = cx.subscribe(&status, |s: &mut Archive, _, Confirm(k): &Confirm, cx| {
            s.materials.kind = k.clone();
            cx.notify()
        });
        let mut s = Self {
            proof: Default::default(),
            external: Default::default(),
            export: Default::default(),
            status,
            kind: "held".into(),
            name: cx.new(|cx| InputState::new(w, cx).placeholder("例如：外部数据库导出")),
            file: cx.new(|cx| InputState::new(w, cx).placeholder("选择已导出的文件")),
            source: cx
                .new(|cx| InputState::new(w, cx).placeholder("记录如何取回，不填写密码或令牌")),
            dest: cx.new(|cx| InputState::new(w, cx).placeholder("尚不存在的新目录")),
            _sub: sub,
        };
        s.reset(w, cx);
        s
    }
    pub(super) fn reset(&mut self, w: &mut Window, cx: &mut App) {
        self.kind = "held".into();
        picker::sync(
            &self.status,
            STATES.map(|(k, l)| Choice::new(k, l, "")).to_vec(),
            Some(&self.kind),
            w,
            cx,
        );
        for field in [&self.name, &self.file, &self.source, &self.dest] {
            field.update(cx, |v, cx| v.set_value("", w, cx));
        }
    }
}
impl Archive {
    fn check_files(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.writing = true;
        self.notice = Some(Ok("正在逐文件读取并核对指纹…".into()));
        let b = self.b.clone();
        let win = w.window_handle();
        cx.spawn(async move |v, cx| {
            let r = b.get::<Proof>("verifyBackup", json!({"backupId":id})).await;
            let _ = win.update(cx, |_, w, cx| {
                v.update(cx, |s, cx| {
                    s.writing = false;
                    s.notice = Some(r.and_then(|p| {
                        if p.issue_count == 0 {
                            Ok(format!("已实读 {} 个文件，文件指纹一致。", p.checked_files))
                        } else {
                            Err(format!(
                                "核对发现 {} 处问题，请查看备份材料。",
                                p.issue_count
                            ))
                        }
                    }));
                    s.files(0, w, cx);
                    cx.notify()
                })
            });
        })
        .detach();
        cx.notify()
    }
    pub(in crate::server::workshop) fn receive_material(
        &mut self,
        path: &std::path::Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.materials.external.open()
            || self.selected.is_none()
            || self.inventory.is_none()
            || self.materials.kind != "held"
        {
            return false;
        }
        if self.loading || self.writing || !self.materials.file.read(cx).value().trim().is_empty() {
            self.notice = Some(Err(
                "请先完成当前操作或清空原材料路径，再拖入新文件。".into()
            ));
        } else {
            self.materials
                .file
                .update(cx, |v, cx| v.set_value(path.display().to_string(), w, cx));
            if self.materials.name.read(cx).value().trim().is_empty() {
                let label = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.materials
                    .name
                    .update(cx, |v, cx| v.set_value(label, w, cx));
            }
            self.notice = Some(Ok("已选本地文件。确认「记入这份备份」后才会保存。".into()));
        }
        cx.notify();
        true
    }

    fn pick_material(
        &mut self,
        existing: Option<(String, u64, String)>,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要留存的外部材料".into()),
        });
        let win = w.window_handle();
        cx.spawn(async move|v,cx|{let r=prompt.await.map_err(|e|e.to_string()).and_then(|r|r.map_err(|e|e.to_string()));let _=win.update(cx,|_,w,cx|v.update(cx,|s,cx|{if s.selected.as_ref()!=Some(&id){return}match r{Ok(Some(ps))=>if let Some(path)=ps.first(){if let Some((key,rev,label))=existing{s.mutate("saveMaterial",json!({"backupId":id,"materialId":key,"revision":rev,"label":label,"state":"held","path":path,"requestId":intent()}),"已将这份材料补入所选备份。",w,cx)}else{s.materials.file.update(cx,|v,cx|v.set_value(path.display().to_string(),w,cx))}},Ok(None)=>{},Err(e)=>s.notice=Some(Err(e))}cx.notify()}));}).detach()
    }
    pub(super) fn materials_view(&self, w: &Window, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let mut d = div().flex().flex_col().gap_2().child(
            m.proof
                .button("check-materials", "核对备份材料", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.materials.proof.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        let Some(inv) = &self.inventory else { return d };
        let Some(id) = self.selected.clone() else {
            return d;
        };
        let locked = self.loading || self.writing;
        if m.proof.open() {
            d = d.child(quiet(
                if inv.external.is_empty() {
                    "尚未登记外部材料。插件另用数据库时，请单独留存导出文件。".into()
                } else {
                    STATES
                        .map(|(k, label)| {
                            format!(
                                "{label} {}",
                                inv.external.iter().filter(|e| e.state == k).count()
                            )
                        })
                        .join(" · ")
                },
                cx,
            ));
            if let Some(p) = &inv.checked {
                d = d
                    .child(format!(
                        "{} · 实读 {} 个文件（{}）· 留存外部材料 {} 份",
                        moment(p.observed_at),
                        p.checked_files,
                        crate::transfers::bytes(p.read_bytes),
                        p.held_external
                    ))
                    .child(if p.issue_count == 0 {
                        "文件指纹一致。".into()
                    } else {
                        format!("发现 {} 处问题。", p.issue_count)
                    });
                for issue in &p.issues {
                    d = d.child(quiet(
                        format!(
                            "{} · {}",
                            issue.path,
                            match issue.reason.as_str() {
                                "changed" => "内容改变",
                                "unlisted" => "清单外文件",
                                "missing" => "缺少",
                                "external_changed" => "外部材料缺失或改变",
                                "unreadable" => "无法读取",
                                k => k,
                            }
                        ),
                        cx,
                    ));
                }
            } else {
                d = d.child(quiet("备份已完成；可重新读取磁盘确认文件仍然完整。", cx))
            }
            d = d.child(
                row().child(
                    Button::new("verify-backup")
                        .outline()
                        .label("逐文件校验")
                        .disabled(locked)
                        .on_click(cx.listener(|s, _, w, cx| s.check_files(w, cx))),
                ),
            )
        }
        d = d.child(
            m.external
                .button("external-materials", "管理外部材料", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.materials.external.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if m.external.open() {
            for (ix, item) in inv.external.iter().enumerate() {
                let args = (item.id.clone(), item.revision, item.label.clone());
                let mut line = row().child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(item.label.clone())
                        .child(quiet(
                            format!(
                                "{} · {}",
                                state(&item.state),
                                item.filename
                                    .as_deref()
                                    .or(item.source.as_deref())
                                    .unwrap_or("未记录")
                            ),
                            cx,
                        )),
                );
                if item.state != "held" {
                    line = line.child(
                        Button::new(("supply-material", ix))
                            .outline()
                            .label("补齐这份材料")
                            .disabled(locked)
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.pick_material(Some(args.clone()), w, cx)
                            })),
                    )
                }
                d = d.child(line)
            }
            d = d
                .child(quiet(
                    "数据库导出和私有依赖可在此留一份；地图与数据库保存时间需由服主核对。",
                    cx,
                ))
                .child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .child("材料名称")
                                .child(Input::new(&m.name).aria_label("材料名称")),
                        )
                        .child(
                            div().w(px(170.)).child("手头有什么").child(
                                div()
                                    .h(px(34.))
                                    .child(Field::new(&m.status).accessibility_label("手头有什么")),
                            ),
                        ),
                );
            if m.kind == "held" {
                d = d.child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&m.file).aria_label("已导出的文件")),
                        )
                        .child(
                            Button::new("choose-material")
                                .outline()
                                .label("选择材料文件")
                                .disabled(locked)
                                .on_click(cx.listener(|s, _, w, cx| s.pick_material(None, w, cx))),
                        ),
                )
            } else if m.kind == "source" {
                d = d.child(Input::new(&m.source).aria_label("来源说明"))
            }
            let backup = id.clone();
            d=d.child(row().child(Button::new("save-material").primary().label("记入这份备份").disabled(locked).on_click(cx.listener(move|s,_,w,cx|{let m=&s.materials;let mut args=json!({"backupId":backup,"requestId":intent(),"label":m.name.read(cx).value().trim(),"state":m.kind});if m.kind=="held"{args["path"]=json!(m.file.read(cx).value().trim())}else if m.kind=="source"{args["source"]=json!(m.source.read(cx).value().trim())}s.mutate("saveMaterial",args,"材料已登记。",w,cx)}))));
        }
        d = d.child(
            m.export
                .button("handover-copy", "导出可移交的副本", w, cx)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.materials.export.toggle(cx.reduce_motion());
                    cx.notify()
                })),
        );
        if m.export.open() {
            d=d.child(quiet("新目录将包含可写服务端、文件指纹、已留存外部材料和恢复说明。",cx)).child(Input::new(&m.dest).aria_label("可移交副本的新目录")).child(row().child(Button::new("export-materials").outline().label("导出到新目录").disabled(locked).on_click(cx.listener(move|s,_,w,cx|{let dest=s.materials.dest.read(cx).value();if dest.trim().is_empty(){s.notice=Some(Err("请填写尚不存在的新目录。".into()));cx.notify();return}s.mutate("exportMaterials",json!({"backupId":id,"destination":dest.trim(),"requestId":intent()}),"可移交副本已导出。",w,cx)}))))
        }
        d
    }
}
