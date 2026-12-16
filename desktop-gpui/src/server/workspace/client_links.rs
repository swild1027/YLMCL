use super::*;
use std::collections::HashMap;

pub(in crate::server) struct InstalledClient {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub source: String,
    pub island: usize,
}

struct Draft {
    baseline: Vec<String>,
    links: Vec<String>,
}

pub(in crate::server) struct ClientLinks {
    pub search: Entity<InputState>,
    pub installed: Option<Result<Vec<InstalledClient>, String>>,
    pub loading: bool,
    drafts: HashMap<String, Draft>,
    load: u64,
}

impl ClientLinks {
    pub(super) fn new(search: Entity<InputState>) -> Self {
        Self {
            search,
            installed: None,
            loading: false,
            drafts: HashMap::new(),
            load: 0,
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.load += 1;
        self.installed = None;
        self.loading = false;
    }

    pub(in crate::server) fn effective<'a>(
        &'a self,
        id: &str,
        saved: &'a [String],
    ) -> &'a [String] {
        self.drafts.get(id).map_or(saved, |d| d.links.as_slice())
    }

    pub(in crate::server) fn has_conflict(&self, id: &str, saved: &[String]) -> bool {
        self.drafts.get(id).is_some_and(|d| d.baseline != saved)
    }
}

impl Workspace {
    pub(crate) fn accepts_client_join(&self, target: &JoinTarget) -> bool {
        self.active
            && self.tab == Tab::Overview
            && self.selected.as_ref() == Some(&target.server)
            && self.status.as_ref().is_some_and(|s| {
                target.check_only
                    || (s.state == "running" && s.generation.as_ref() == Some(&target.generation))
            })
    }
    pub(in crate::server) fn maybe_load_clients(&mut self, cx: &mut Context<Self>) {
        if !self.active
            || self.client_links.installed.is_some()
            || self.client_links.loading
            || !self.selected_row().is_some_and(|r| r.provider.is_none())
        {
            return;
        }
        if self.tab == Tab::Preferences
            || (self.tab == Tab::Overview
                && self.details.as_ref().is_some_and(|i| !i.clients.is_empty()))
        {
            self.load_clients(cx);
        }
    }

    pub(in crate::server) fn load_clients(&mut self, cx: &mut Context<Self>) {
        if self.client_links.loading {
            return;
        }
        self.client_links.loading = true;
        self.client_links.load += 1;
        let seq = self.client_links.load;
        let app = self.service.clone();
        let work = self.runtime.spawn(async move {
            app.open_instances()
                .await
                .map_err(|e| e.message)
                .map(|list| {
                    let variants =
                        crate::art::landmarks(list.instances.iter().map(|i| i.id.as_str()));
                    let names = crate::player::namesakes(
                        list.instances
                            .iter()
                            .map(|i| (i.name.as_str(), i.id.as_str())),
                    );
                    list.instances
                        .into_iter()
                        .zip(variants)
                        .zip(names)
                        .filter(|((i, _), _)| i.installed)
                        .map(|((i, island), number)| {
                            let version = i.game_version().map(str::to_owned);
                            InstalledClient {
                                island,
                                id: i.id,
                                name: crate::player::display_name(&i.name, number),
                                source: i.source.id,
                                version,
                            }
                        })
                        .collect::<Vec<_>>()
                })
        });
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|v| v);
            let _ = view.update(cx, |s, cx| {
                if s.client_links.load == seq {
                    s.client_links.loading = false;
                    s.client_links.installed = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::server) fn change_client_link(
        &mut self,
        server: &str,
        client: &str,
        add: bool,
        cx: &mut Context<Self>,
    ) {
        if self.tab != Tab::Preferences || self.selected.as_deref() != Some(server) || self.writing
        {
            return;
        }
        let Some(info) = &self.details else { return };
        if add
            && !self.client_links.installed.as_ref().is_some_and(|r| {
                r.as_ref()
                    .is_ok_and(|rows| rows.iter().any(|row| row.id == client))
            })
        {
            return;
        }
        let d = self
            .client_links
            .drafts
            .entry(server.into())
            .or_insert_with(|| Draft {
                baseline: info.clients.clone(),
                links: info.clients.clone(),
            });
        if add {
            if !d.links.iter().any(|id| id == client) {
                d.links.push(client.into());
            }
        } else {
            d.links.retain(|id| id != client);
        }
        if d.links == d.baseline {
            self.client_links.drafts.remove(server);
        }
        cx.notify();
    }

    pub(in crate::server) fn discard_client_links(&mut self, server: &str, cx: &mut Context<Self>) {
        if !self.writing && self.selected.as_deref() == Some(server) {
            self.client_links.drafts.remove(server);
            cx.notify();
        }
    }

    pub(in crate::server) fn save_client_links(&mut self, server: &str, cx: &mut Context<Self>) {
        if self.selected.as_deref() != Some(server) || self.tab != Tab::Preferences {
            return;
        }
        let Some(draft) = self.client_links.drafts.get(server) else {
            return;
        };
        let baseline = draft.baseline.clone();
        let linked = draft.links.clone();
        if !self.begin_write(cx) {
            return;
        }
        let id = server.to_owned();
        let data = self.data.clone();
        let app = self.service.clone();
        let work = self.runtime.spawn_blocking(move || {
            let mut added = linked.iter().filter(|i| !baseline.contains(i)).peekable();
            if added.peek().is_some() {
                let visible = app.list_instances().map_err(|e| e.message)?;
                if added.any(|id| !visible.instances.iter().any(|i| i.installed && &i.id == id)) {
                    return Err("有客户端已移除、隐藏或尚未安装完，请刷新实例清单。".into());
                }
            }
            let mut prefs: Value = rpc(&data, &id, "preferences")?;
            let current: Vec<String> = decode(prefs["clients"].clone(), "preferences.clients")?;
            if current != baseline { return Err("关联的客户端已在别处更改，请核对已保存的关联。".into()); }
            prefs["clients"] = json!(linked);
            request(&data, json!({"op":"savePreferences","id":id,"preferences":prefs,"expectedClients":baseline})).map(drop)
        });
        let server = server.to_owned();
        cx.spawn(async move |view, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if result.is_ok() {
                    s.client_links.drafts.remove(&server);
                }
                s.finish(result, "本机客户端关联已保存。", true, cx);
            });
        })
        .detach();
    }

    pub(in crate::server) fn connect_client(
        &mut self,
        server: &str,
        instance: &str,
        check_only: bool,
        cx: &mut Context<Self>,
    ) {
        if self.tab != Tab::Overview
            || self.writing
            || !self.active
            || self.selected.as_deref() != Some(server)
        {
            return;
        }
        let Some(row) = self.selected_row().filter(|r| r.provider.is_none()) else {
            return;
        };
        let (Some(info), Some(status)) = (&self.details, &self.status) else {
            return;
        };
        let generation = status
            .generation
            .clone()
            .filter(|_| status.state == "running")
            .unwrap_or_default();
        let port = status.join_port(&info.details).unwrap_or_default();
        if (!check_only && (generation.is_empty() || port == 0))
            || !info.clients.iter().any(|id| id == instance)
        {
            return;
        }
        cx.emit(JoinClient {
            instance: instance.to_owned(),
            target: JoinTarget {
                data: self.data.clone(),
                server: row.id.clone(),
                caption: if check_only && info.lineage.is_some() && port != 0 {
                    format!("{} · 端口 {}", row.name, port)
                } else {
                    row.name.clone()
                },
                generation,
                check_only,
                reviewed: None,
                version: status.join_version(&info.details).map(str::to_owned),
                trial: info.lineage.is_some(),
                port,
            },
        });
    }
}
