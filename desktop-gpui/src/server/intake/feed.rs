use super::*;
use ylmcl_contract::{PageInfo, ResourceProject, ResourceQueryResult, ResourceSource};

pub(super) const SOURCES: [ResourceSource; 2] =
    [ResourceSource::Modrinth, ResourceSource::CurseForge];

pub(super) fn source_name(source: ResourceSource) -> &'static str {
    match source {
        ResourceSource::Modrinth => "Modrinth",
        ResourceSource::CurseForge => "CurseForge",
    }
}

#[derive(Default)]
pub(super) struct Lane {
    pub rows: Vec<ResourceProject>,
    pub page: Option<PageInfo>,
    pub issue: Option<(u32, String)>,
    pending: Option<AbortHandle>,
}

impl Lane {
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
}

#[derive(Default)]
pub(super) struct Feed {
    pub lanes: [Lane; 2],
    generation: u64,
}

impl Feed {
    pub fn suspend(&mut self) {
        self.generation += 1;
        for lane in &mut self.lanes {
            if let Some(task) = lane.pending.take() {
                task.abort();
            }
        }
    }

    pub fn clear(&mut self) {
        self.suspend();
        self.lanes = Default::default();
    }

    pub fn begin(
        &mut self,
        i: usize,
        offset: u32,
        query: impl Future<Output = Result<ResourceQueryResult, String>> + Send + 'static,
        runtime: &Handle,
        accept: impl FnOnce(
            &mut Intake,
            &mut Context<Intake>,
            u64,
            usize,
            u32,
            Result<ResourceQueryResult, String>,
        ) + 'static,
        cx: &mut Context<Intake>,
    ) {
        let lane = &mut self.lanes[i];
        if lane.pending() {
            return;
        }
        lane.issue = None;
        let generation = self.generation;
        let work = runtime.spawn(query);
        lane.pending = Some(work.abort_handle());
        cx.spawn(async move |entity, cx| {
            let result = work.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = entity.update(cx, |s, cx| accept(s, cx, generation, i, offset, result));
        })
        .detach();
        cx.notify();
    }

    /// Returns false for results of an obsolete query or inactive view.
    pub fn receive(
        &mut self,
        generation: u64,
        i: usize,
        offset: u32,
        result: Result<ResourceQueryResult, String>,
    ) -> bool {
        if self.generation != generation {
            return false;
        }
        let lane = &mut self.lanes[i];
        lane.pending = None;
        match result {
            Ok(page) => {
                if page.page.offset != offset {
                    lane.issue = Some((offset, "来源返回的页码与请求不一致。".into()));
                    return true;
                }
                for row in page.items {
                    if !lane.rows.iter().any(|v| v.project_id == row.project_id) {
                        lane.rows.push(row);
                    }
                }
                lane.page = Some(page.page);
            }
            Err(e) => lane.issue = Some((offset, e)),
        }
        true
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.suspend();
    }
}
