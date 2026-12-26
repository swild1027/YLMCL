//! Observation projects runtime facts; the signed manager still owns the
//! process and journal. A configuration screen need not drain its log stream.
use super::*;

struct Observation {
    detail: Option<Result<ContextInfo, String>>,
    status: Result<Status, String>,
    tail: Option<Result<Tail, String>>,
}

impl Workspace {
    pub(in crate::server) fn read(&mut self, full: bool, cx: &mut Context<Self>) {
        let ticket = self.next_read();
        if !self.active || self.writing || self.tab.is_global() {
            if std::mem::replace(&mut self.loading, false) {
                cx.notify();
            }
            return;
        }
        let Some(row) = self.selected_row().filter(|r| r.provider.is_none()) else {
            self.loading = false;
            cx.notify();
            return;
        };
        let id = row.id.clone();
        let data = self.data.clone();
        let read_tail = self.tab.reads_console();
        let overview = self.tab == Tab::Overview;
        let known_trial = self.details.as_ref().is_some_and(|i| i.lineage.is_some());
        let cursor = self.journal.cursor.clone();
        let loading = full && self.details.is_none();
        if self.loading != loading {
            self.loading = loading;
            cx.notify();
        }

        let task = self.run_read(move || {
            let detail = full.then(|| context(&data, &id));
            let trial = match &detail {
                Some(Ok(info)) => info.lineage.is_some(),
                Some(Err(_)) => false,
                None => known_trial,
            };
            let mut query = json!({"op":"status","id":id});
            if overview && trial {
                query["includeTrialEvidence"] = json!(true);
            }
            if read_tail {
                query["logCursor"] = json!(cursor);
            }
            let mut tail = None;
            let status = request(&data, query).and_then(|mut reply| {
                if read_tail {
                    tail = take_tail(&mut reply);
                }
                let mut status = decode_trial_status(reply)?;
                if overview && trial && status.trial_evidence.is_none() {
                    status.trial_evidence = Some(rpc(&data, &id, "runEvidence"));
                }
                if read_tail && tail.is_none() && status.state!="disconnected" {
                    tail = Some(log_since(&data, &id, cursor));
                }
                Ok(status)
            });
            Ok(Observation {
                detail,
                status,
                tail,
            })
        });
        cx.spawn(async move |view, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = view.update(cx, |s, cx| {
                if !s.active || s.ticket != ticket {
                    return;
                }
                let changed_loading = std::mem::replace(&mut s.loading, false);
                match result {
                    Ok(observation) => {
                        s.accept_observation(observation, ticket, changed_loading, cx)
                    }
                    Err(error) => {
                        let changed = s.read_error.as_ref() != Some(&error) || s.status.is_some();
                        s.read_error = Some(error);
                        s.status = None;
                        s.schedule(full, cx);
                        if changed || changed_loading {
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach()
    }

    fn accept_observation(
        &mut self,
        sample: Observation,
        ticket: u64,
        loading: bool,
        cx: &mut Context<Self>,
    ) {
        let mut error = None;
        let detailed = sample.detail.is_some();
        if let Some(info) = sample.detail {
            match info {
                Ok(info) => {
                    let choices = info
                        .details
                        .jars
                        .iter()
                        .map(|jar| Choice::new(jar, jar, ""))
                        .collect();
                    let selected = info.jar.clone();
                    self.details = Some(info);
                    self.load_shortcut_editor(cx);
                    self.with_window(cx, move |s, w, cx| {
                        if s.ticket == ticket {
                            picker::sync(&s.jar_picker, choices, selected.as_ref(), w, cx);
                        }
                    });
                }
                Err(e) => {
                    self.details = None;
                    error = Some(e);
                }
            }
        }
        let status = match sample.status {
            Ok(status) => Some(status),
            Err(e) => {
                error = Some(e);
                None
            }
        };
        let phase_changed = self
            .status
            .as_ref()
            .zip(status.as_ref())
            .is_some_and(|(old, new)| old.state != new.state || old.generation != new.generation);
        let recovered = self.status.is_none() && status.is_some() && self.read_error.is_some();
        let state_changed = self.status != status || self.read_error != error;
        self.status = status;
        self.read_error = error;
        self.maybe_load_clients(cx);

        // A journal failure is independent of power state. Keep the last
        // good lines visible and request a fresh cursor on the next log read.
        let mut log_changed = false;
        if let Some(tail) = sample.tail.filter(|_| self.tab.reads_console()) {
            match tail.and_then(|tail| self.journal.apply(tail)) {
                Ok(changed) => {
                    log_changed = changed;
                    if changed && self.follow && self.tab == Tab::Terminal {
                        self.scroll_to_tail();
                    }
                }
                Err(e) => {
                    let warning = format!("日志暂时不可读：{e}");
                    log_changed = self.journal.warning.as_ref() != Some(&warning);
                    self.journal.warning = Some(warning);
                    self.journal.cursor = None;
                }
            }
        }
        self.schedule(recovered || phase_changed || self.details.is_none(), cx);
        if loading || detailed || state_changed || log_changed {
            cx.notify();
        }
    }

    fn schedule(&mut self, full: bool, cx: &mut Context<Self>) {
        if !self.active || self.selected.is_none() || self.writing {
            return;
        }
        let delay = if self.read_error.is_some() {
            4000
        } else {
            match self.status.as_ref().map(|s| s.state.as_str()) {
                Some("starting" | "stopping") => 450,
                Some("disconnected") if self.status.as_ref().and_then(|s|s.mcdr.as_ref()).is_some_and(|m|m.owned) => 900,
                Some("running") => 1000,
                _ => 4000,
            }
        };
        let timer = cx.background_executor().timer(Duration::from_millis(delay));
        let ticket = self.ticket;
        self.timer = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |s, cx| {
                if s.active && s.ticket == ticket {
                    s.read(full, cx);
                }
            });
        }));
    }
}
