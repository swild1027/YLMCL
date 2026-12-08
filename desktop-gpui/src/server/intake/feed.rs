use super::*;
use crate::catalog_feed::Ticket;
pub(super) use crate::catalog_feed::{Feed, Viewport, ViewportProbe};
use ylmcl_contract::{PageRequest, ResourceQueryResult, ResourceSource};

pub(super) fn source_name(source: ResourceSource) -> &'static str {
    match source {
        ResourceSource::Modrinth => "Modrinth",
        ResourceSource::CurseForge => "CurseForge",
    }
}

impl Feed {
    pub(super) fn begin(
        &mut self,
        i: usize,
        page: PageRequest,
        query: impl Future<Output = Result<ResourceQueryResult, String>> + Send + 'static,
        runtime: &Handle,
        accept: fn(&mut Intake, &mut Context<Intake>, Ticket, Result<ResourceQueryResult, String>),
        cx: &mut Context<Intake>,
    ) {
        let work = runtime.spawn(query);
        let ticket = self.start(i, page, work.abort_handle());
        cx.spawn(async move |entity, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = entity.update(cx, |s, cx| accept(s, cx, ticket, result));
        })
        .detach();
        cx.notify();
    }
}
