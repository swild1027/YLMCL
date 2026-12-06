use super::*;
use crate::server::remote::{Connect, Session};

impl Workspace {
    pub(in crate::server) fn connect_panel(
        &mut self,
        renewal: Option<ServerRow>,
        cx: &mut Context<Self>,
    ) {
        if !self.active || !self.installed || self.writing {
            return;
        }
        self.goto(Tab::Connect, cx);
        let gateway = self.panel_gateway.clone();
        let owner = cx.weak_entity();
        self.with_window(cx, move |s, w, cx| {
            if s.active && s.tab == Tab::Connect {
                s.connection = Some(cx.new(|cx| Connect::new(gateway, owner, renewal, w, cx)));
                cx.notify();
            }
        });
    }

    pub(in crate::server) fn dismiss_panel(&mut self, renewal: bool, cx: &mut Context<Self>) {
        if self.tab != Tab::Connect {
            return;
        }
        self.goto(if renewal { Tab::Overview } else { Tab::Library }, cx);
    }

    pub(in crate::server) fn panel_connected(
        &mut self,
        form: EntityId,
        id: String,
        cx: &mut Context<Self>,
    ) {
        if self.tab == Tab::Connect
            && self
                .connection
                .as_ref()
                .is_some_and(|f| f.entity_id() == form)
        {
            self.connection = None;
            // Even a key-only renewal may change remote permissions. The
            // public fleet row can remain identical, so discard old denials.
            if let Some(restored)=self.remote.take(){restored.update(cx,|s,cx|s.show(false,cx));}
            self.open_server(id, cx);
        } else if self.active && !self.writing {
            self.reload_fleet(self.selected.clone(), cx);
        }
    }

    pub(in crate::server) fn panel_forgotten(&mut self, id: &str, cx: &mut Context<Self>) {
        let current = self.selected.as_deref() == Some(id);
        if current && !self.tab.is_global() {
            self.goto(Tab::Library, cx);
        }
        if self.active && !self.writing {
            self.reload_fleet(self.selected.clone().filter(|id0| id0 != id), cx);
        }
    }

    pub(in crate::server) fn sync_remote(&mut self, cx: &mut Context<Self>) {
        let shown = self.active && !self.tab.is_global();
        let binding = self
            .selected_row()
            .filter(|row| row.provider.is_some())
            .cloned();
        if let Some(session) = &self.remote {
            if binding
                .as_ref()
                .is_some_and(|row| session.read(cx).matches(row))
            {
                session.update(cx, |s, cx| s.show(shown, cx));
                return;
            }
            session.update(cx, |s, cx| s.show(false, cx));
            self.remote = None;
        }
        if let Some(row) = binding.filter(|_| shown) {
            let owner = cx.weak_entity();
            let pipe = self.panel_gateway.clone();
            let session = cx.new(|_| Session::new(row, pipe, owner));
            session.update(cx, |s, cx| s.show(true, cx));
            self.remote = Some(session);
        }
    }
}
