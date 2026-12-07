//! Typed projections of the signed manager protocol. The native UI never
//! opens server files to infer running state, choose a core or construct logs.
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
};
use ylmcl_app::AppService;
use ylmcl_desktop_host::suite::request;
mod duty;
mod clients;
mod intake;
mod players;
mod remote;
mod terminal;
mod ui;
mod workshop;
use terminal::{Ink, Line};
pub mod workspace;
pub(crate) use clients::{JoinClient, JoinTarget};

fn rpc<T: DeserializeOwned>(data: &Path, id: &str, op: &str) -> Result<T, String> {
    decode(request(data, json!({"op":op,"id":id}))?, op)
}
fn decode<T: DeserializeOwned>(v: Value, op: &str) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("管理器 {op} 回执无效：{e}"))
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ServerRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub root: String,
    pub provider: Option<String>,
    #[serde(flatten)]
    panel: remote::Binding,
}
pub fn fleet(data: &Path) -> Result<Vec<ServerRow>, String> {
    if !data
        .join("server-suite/program/current")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err("尚未载入服主套件。请选择已签名的套件文件。".into());
    }
    decode(request(data, json!({"op":"list"}))?, "list")
}
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub kind: String,
    pub version: Option<String>,
    pub port: u16,
    pub worlds: Vec<String>,
    pub jars: Vec<String>,
    pub launch_jar: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prefs {
    java: Option<PathBuf>,
    jar: String,
    show_worlds: bool,
    show_backups: bool,
    show_maintenance: bool,
    order: Vec<String>,
    #[serde(default)]
    clients: Vec<String>,
    #[serde(default = "default_shortcuts")]
    commands: Vec<String>,
}
fn default_shortcuts() -> Vec<String> {
    vec!["list".into(), "save-all".into()]
}
pub struct ContextInfo {
    pub order: Vec<String>,
    pub details: Details,
    pub java: Option<PathBuf>,
    pub jar: Option<String>,
    pub sections: Vec<String>,
    pub backup: Result<Option<i64>, String>,
    pub pending: Result<u64, String>,
    pub lineage: Option<Value>,
    clients: Vec<String>,
    commands: Vec<String>,
}
pub fn context(data: &Path, id: &str) -> Result<ContextInfo, String> {
    let details: Details = rpc(data, id, "details")?;
    let prefs: Prefs = rpc(data, id, "preferences")?;
    let jar = if prefs.jar.is_empty() {
        details.launch_jar.clone()
    } else {
        Some(prefs.jar)
    };
    #[derive(Deserialize)]
    struct Latest {
        #[serde(rename = "createdAt")]
        created: i64,
    }
    #[derive(Deserialize)]
    struct Pending {
        count: u64,
    }
    let order = prefs.order.clone();
    let sections = prefs
        .order
        .into_iter()
        .filter(|key| match key.as_str() {
            "showWorlds" => prefs.show_worlds,
            "showBackups" => prefs.show_backups,
            "showMaintenance" => prefs.show_maintenance,
            _ => false,
        })
        .collect();
    let backup = if prefs.show_backups {
        rpc::<Option<Latest>>(data, id, "latestBackup").map(|v| v.map(|b| b.created))
    } else {
        Ok(None)
    };
    let pending = if prefs.show_maintenance {
        rpc::<Pending>(data, id, "pendingSummary").map(|p| p.count)
    } else {
        Ok(0)
    };
    Ok(ContextInfo {
        order,
        details,
        java: prefs.java,
        jar,
        sections,
        backup,
        pending,
        lineage: rpc(data, id, "lineage")?,
        clients: prefs.clients,
        commands: prefs.commands,
    })
}
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    pub online_players: Option<u64>,
    pub tps: Option<f64>,
    pub heap_percent: Option<f64>,
}
#[derive(Clone, Deserialize, PartialEq)]
pub struct Status {
    pub generation: Option<String>,
    pub state: String,
    pub telemetry: Option<Telemetry>,
    #[serde(rename = "localPort")]
    local_port: Option<u16>,
    #[serde(skip)]
    trial_evidence: Option<Result<Option<TrialRun>, String>>,
}
#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct TrialRun {
    generation: String,
    started_at: u64,
    ready_at: Option<u64>,
    checked_in_game: Option<WorldCheck>,
}
#[derive(Clone, Deserialize, PartialEq)]
struct WorldCheck {
    time: u64,
    note: String,
}

fn observe_status(data: &Path, id: &str, include_trial: bool) -> Result<Status, String> {
    if !include_trial {
        return rpc(data, id, "status");
    }
    let mut status = decode_trial_status(request(data, json!({
        "op":"status", "id":id, "includeTrialEvidence":true
    }))?)?;
    if status.trial_evidence.is_none() {
        // Installed older suites still expose the standalone evidence read.
        status.trial_evidence = Some(rpc(data, id, "runEvidence"));
    }
    Ok(status)
}

fn decode_trial_status(mut reply: Value) -> Result<Status, String> {
    let evidence = reply.get_mut("trialEvidence").map(Value::take);
    let mut status: Status = decode(reply, "status")?;
    // A malformed evidence record must not hide the actual running state.
    status.trial_evidence = evidence.map(|value| {
        decode(value, "status.trialEvidence").unwrap_or_else(Err)
    });
    Ok(status)
}

impl Status {
    pub fn stopped(&self) -> bool {
        matches!(self.state.as_str(), "stopped" | "failed")
    }
    fn matches_trial_run(&self, run: &TrialRun) -> bool {
        // A restarted manager can retain evidence but no longer know the last
        // process generation. Only an offline status may show that history.
        self.generation.as_ref().map_or_else(|| self.stopped(), |id| id == &run.generation)
    }
    pub fn label(&self) -> &str {
        match self.state.as_str() {
            "running" => "运行中",
            "stopped" => "离线",
            "starting" => "启动中",
            "stopping" => "停止中",
            "failed" => "异常退出",
            other => other,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    generation: String,
    offset: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tail {
    cursor: Cursor,
    reset: bool,
    lines: Vec<String>,
    channels: Vec<String>,
    capture_error: Option<String>,
    raw_logs: Option<Vec<String>>,
}
fn log_since(data: &Path, id: &str, cursor: Option<Cursor>) -> Result<Tail, String> {
    decode(
        request(data, json!({"op":"logTail","id":id,"cursor":cursor}))?,
        "logTail",
    )
}
#[derive(Default)]
struct Journal {
    pub cursor: Option<Cursor>,
    pub lines: VecDeque<Line>,
    pub warning: Option<String>,
    pub paths: Vec<String>,
    bytes: usize,
    ink: Ink,
}
impl Journal {
    pub fn apply(&mut self, tail: Tail) -> Result<bool, String> {
        let count = tail.lines.len() as u64;
        if tail.lines.len() != tail.channels.len() || tail.cursor.offset < count {
            return Err("终端日志行与游标不一致".into());
        }
        if !tail.reset
            && !self.cursor.as_ref().is_some_and(|c| {
                c.generation == tail.cursor.generation && c.offset == tail.cursor.offset - count
            })
        {
            return Err("终端日志批次不连续".into());
        }
        let paths = tail.raw_logs.unwrap_or_default();
        let changed =
            tail.reset || count != 0 || self.warning != tail.capture_error || self.paths != paths;
        if tail.reset {
            self.lines.clear();
            self.ink = Ink::default();
            self.bytes = 0
        }
        for (raw, channel) in tail.lines.into_iter().zip(tail.channels) {
            let line = Line::parse(&raw, channel, &mut self.ink);
            self.bytes += line.text.len();
            self.lines.push_back(line);
        }
        while self.lines.len() > 1000 || self.bytes > 1024 * 1024 {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.text.len()
            } else {
                break;
            }
        }
        self.cursor = Some(tail.cursor);
        self.warning = tail.capture_error;
        self.paths = paths;
        Ok(changed)
    }
}
pub struct StartOptions {
    pub java: Option<PathBuf>,
    pub version: Option<String>,
    pub jar: String,
    pub reviewed: bool,
}
pub async fn power(
    service: Arc<AppService>,
    data: PathBuf,
    id: String,
    start: Option<StartOptions>,
    intent: String,
) -> Result<(), String> {
    let msg = if let Some(StartOptions {
        java,
        version,
        jar,
        reviewed,
    }) = start
    {
        let java = match java {
            Some(path) => path,
            None => service
                .server_java(&version.ok_or("请先指定 Java")?)
                .await
                .map_err(|e| e.message)?,
        };
        json!({"op":"start","id":id,"jar":jar,"java":java,"reviewedExternal":reviewed,"requestId":intent})
    } else {
        json!({"op":"stop","id":id,"requestId":intent})
    };
    tokio::task::spawn_blocking(move || request(&data, msg).map(drop))
        .await
        .map_err(|e| e.to_string())?
}
fn display_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}
fn fleet_choices(rows: &[ServerRow]) -> Vec<crate::picker::Choice> {
    // For duplicate labels show the shortest distinguishing parent path in
    // the trigger, not a truncated common prefix. Keep the full path in the menu.
    let dirs: Vec<_> = rows
        .iter()
        .map(|r| {
            let mut bits: Vec<_> = display_path(&r.root)
                .split(['\\', '/'])
                .filter(|v| !v.is_empty())
                .collect();
            if bits.last().is_some_and(|v| v.eq_ignore_ascii_case(&r.name)) {
                bits.pop();
            }
            bits
        })
        .collect();
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let peers: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(j, v)| *j != i && v.name == r.name)
                .map(|(j, _)| j)
                .collect();
            let label = if peers.is_empty() {
                r.name.clone()
            } else {
                let suffix = (1..=dirs[i].len())
                    .find_map(|len| {
                        let path = dirs[i][dirs[i].len() - len..].join("/");
                        peers
                            .iter()
                            .all(|&j| {
                                !dirs[j][dirs[j].len().saturating_sub(len)..]
                                    .join("/")
                                    .eq_ignore_ascii_case(&path)
                            })
                            .then_some(path)
                    })
                    .unwrap_or_else(|| r.id.clone());
                format!("{} · {suffix}", r.name)
            };
            crate::picker::Choice::new(
                &r.id,
                label,
                format!(
                    "{}　{}",
                    if r.kind == "Unknown" {
                        "核心待确认"
                    } else {
                        &r.kind
                    },
                    display_path(&r.root)
                ),
            )
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trial_evidence_decode_keeps_process_state_if_the_note_is_malformed() {
        let status = decode_trial_status(json!({
            "state":"running", "generation":"124", "trialEvidence":{"Ok":{
                "generation":"124", "startedAt":1, "readyAt":2, "checkedInGame":{"time":3,"note":false}
            }}
        })).unwrap();
        assert_eq!(status.state, "running");
        assert!(matches!(status.trial_evidence, Some(Err(_))));
        let old = decode_trial_status(json!({"state":"stopped"})).unwrap();
        assert!(old.trial_evidence.is_none());
    }
    #[test]
    fn steady_log_batches_do_not_invalidate_but_metadata_changes_do() {
        let sample = |reset, warning: Option<&str>, paths: &[&str]| Tail {
            cursor: Cursor {
                generation: "run".into(),
                offset: 0,
            },
            reset,
            lines: Vec::new(),
            channels: Vec::new(),
            capture_error: warning.map(str::to_owned),
            raw_logs: Some(paths.iter().map(|path| (*path).to_owned()).collect()),
        };
        let mut journal = Journal::default();
        assert!(journal.apply(sample(true, None, &[])).unwrap());
        assert!(!journal.apply(sample(false, None, &[])).unwrap());
        assert!(
            journal
                .apply(sample(false, Some("capture warning"), &[]))
                .unwrap()
        );
        assert!(
            !journal
                .apply(sample(false, Some("capture warning"), &[]))
                .unwrap()
        );
        assert!(journal.apply(sample(false, None, &["latest.log"])).unwrap());
    }

    #[test]
    fn duplicate_names_use_distinct_nearby_folders_and_keep_ids() {
        let row = |id: &str, root: &str| ServerRow {
            id: id.into(),
            root: root.into(),
            name: "工作服".into(),
            kind: "Vanilla".into(),
            provider: None,
            panel: Default::default(),
        };
        let rows = [
            row("a", r"D:\servers\正式\zone\工作服"),
            row("b", r"D:\servers\验证\zone\工作服"),
        ];
        let options = fleet_choices(&rows);
        assert_eq!(options[0].label, "工作服 · 正式/zone");
        assert_eq!(options[1].value, "b");
    }
    #[test]
    fn missing_module_is_read_only() {
        let root = tempfile::tempdir().unwrap();
        assert!(fleet(root.path()).is_err());
        assert!(!root.path().join("server-suite").exists())
    }
    #[test]
    fn generations_and_dropped_batches_replace_old_logs() {
        let mut journal = Journal::default();
        let batch = |generation: &str, offset: u64, reset: bool, lines: Vec<&str>| Tail {
            cursor: Cursor {
                generation: generation.into(),
                offset,
            },
            reset,
            channels: vec!["stdout".into(); lines.len()],
            lines: lines.into_iter().map(str::to_owned).collect(),
            capture_error: None,
            raw_logs: None,
        };
        journal.apply(batch("1", 1, true, vec!["one"])).unwrap();
        assert!(journal.apply(batch("2", 2, false, vec!["two"])).is_err());
        assert_eq!(&*journal.lines[0].text, "one");
        journal
            .apply(batch("2", 12, true, vec!["\x1b[33mnew\x1b[0m"]))
            .unwrap();
        assert_eq!(journal.lines.len(), 1);
        assert_eq!(&*journal.lines[0].text, "new");
        assert!(!journal.apply(batch("2", 12, false, vec![])).unwrap());
    }
}
