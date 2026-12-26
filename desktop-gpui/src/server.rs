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
mod clients;
#[cfg(test)]
mod overview_tests;
mod duty;
mod intake;
pub(crate) mod launch_choice;
mod players;
mod remote;
mod terminal;
mod ui;
mod workshop;
use terminal::{Ink, Line};
pub mod workspace;
pub(crate) use clients::{ClientReview, JoinClient, JoinTarget};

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
const NO_SUITE:&str="尚未载入服主套件。请选择已签名的套件文件。";
pub fn fleet(data: &Path) -> Result<Vec<ServerRow>, String> {
    if !data
        .join("server-suite/program/current")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        return Err(NO_SUITE.into());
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
    pub client_source: Option<String>,
    #[serde(default)]
    pub mcdr_parent: bool,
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
    context_with(|op| {
        let mut message = json!({"op":op,"id":id});
        if op == "details" {
            message["includeOverview"] = json!(true);
        }
        request(data, message)
    })
}

// Older signed managers ignore includeOverview. Only an absent extension
// selects the original calls. Never turn a partial error into an empty card.
fn context_with(
    mut read: impl FnMut(&str) -> Result<Value, String>,
) -> Result<ContextInfo, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Overview {
        preferences: Prefs,
        lineage: Value,
        latest_backup: Result<Value, String>,
        pending: Result<u64, String>,
    }
    let mut facts = read("details")?;
    let extra = facts.as_object_mut().and_then(|obj| obj.remove("overview"));
    let details: Details = decode(facts, "details")?;
    let (prefs, batch) = if let Some(value) = extra {
        let Overview {
            preferences,
            lineage,
            latest_backup,
            pending,
        } = decode(value, "details.overview")?;
        (preferences, Some((lineage, latest_backup, pending)))
    } else {
        (decode(read("preferences")?, "preferences")?, None)
    };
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
    let (lineage, latest, pending) = if let Some(batch) = batch {
        batch
    } else {
        let latest = if prefs.show_backups {
            read("latestBackup")
        } else {
            Ok(Value::Null)
        };
        let pending = if prefs.show_maintenance {
            read("pendingSummary")
                .and_then(|v| decode::<Pending>(v, "pendingSummary"))
                .map(|p| p.count)
        } else {
            Ok(0)
        };
        (read("lineage")?, latest, pending)
    };
    let backup = latest
        .and_then(|v| decode::<Option<Latest>>(v, "latestBackup"))
        .map(|v| v.map(|b| b.created));
    let lineage = decode(lineage, "lineage")?;
    Ok(ContextInfo {
        order,
        details,
        java: prefs.java,
        jar,
        sections,
        backup,
        pending,
        lineage,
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
pub struct McdrStatus {
    pub owned: bool,
    pub connected: bool,
    pub message: Option<String>,
}
#[derive(Clone, Deserialize, PartialEq)]
pub struct Status {
    pub mcdr: Option<McdrStatus>,
    pub generation: Option<String>,
    pub state: String,
    pub telemetry: Option<Telemetry>,
    #[serde(rename = "localPort")]
    local_port: Option<u16>,
    #[serde(rename = "runIdentity")]
    run_identity: Option<RunIdentity>,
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

// The optional cursor is additive in protocol 1. Old suites ignore it.
// Keep status usable even if the journal alone fails or is malformed.
fn take_tail(reply: &mut Value) -> Option<Result<Tail, String>> {
    if let Some(error) = reply.get("logTailError") {
        return Some(Err(error.as_str().unwrap_or("日志读取失败").to_owned()));
    }
    reply.get_mut("logTail").map(|tail| decode(tail.take(), "status.logTail"))
}

fn decode_trial_status(mut reply: Value) -> Result<Status, String> {
    let evidence = reply.get_mut("trialEvidence").map(Value::take);
    let mut status: Status = decode(reply, "status")?;
    // A malformed evidence record must not hide the actual running state.
    status.trial_evidence =
        evidence.map(|value| decode(value, "status.trialEvidence").unwrap_or_else(Err));
    Ok(status)
}

#[derive(Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct RunIdentity {
    version: Option<String>,
    kind: String,
    client_source: Option<String>,
}
impl Status {
    fn join_port(&self, details: &Details) -> Option<u16> {
        self.local_port
            .or_else(|| (self.run_identity.is_none() && self.mcdr.is_none()).then_some(details.port))
            .filter(|p| *p != 0)
    }
    fn join_version<'a>(&'a self, details: &'a Details) -> Option<&'a str> {
        match self.run_identity.as_ref() {
            Some(run) => run.version.as_deref(),
            None => details.version.as_deref(),
        }
    }
    pub fn stopped(&self) -> bool {
        matches!(self.state.as_str(), "stopped" | "failed")
    }
    fn matches_trial_run(&self, run: &TrialRun) -> bool {
        // A restarted manager can retain evidence but no longer know the last
        // process generation. Only an offline status may show that history.
        self.generation
            .as_ref()
            .map_or_else(|| self.stopped(), |id| id == &run.generation)
    }
    pub fn label(&self) -> &str {
        match self.state.as_str() {
            "disconnected" if self.mcdr.as_ref().is_some_and(|m|m.owned) => "等待插件连接",
            "disconnected" => "等待连接",
            "stopped" if self.mcdr.is_some() => "游戏已停服",
            "running" => "运行中",
            "stopped" if self.generation.is_none() => "未由此处启动",
            "stopped" => "本次已停服",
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
    query: String,
    channel: Option<&'static str>,
    matches: Vec<usize>,
}
impl Journal {
    fn filtered(&self) -> bool {
        self.channel.is_some() || !self.query.is_empty()
    }

    fn matches(&self, line: &Line) -> bool {
        self.channel
            .is_none_or(|channel| line.channel.as_ref() == channel)
            && (self.query.is_empty() || line.text.to_lowercase().contains(&self.query))
    }

    fn set_filter(&mut self, text: &str, channel: Option<&'static str>) {
        let query = text.to_lowercase();
        if self.query == query && self.channel == channel {
            return;
        }
        self.channel = channel;
        self.query = query;
        self.matches = if self.filtered() {
            self.lines
                .iter()
                .enumerate()
                .filter_map(|(index, line)| self.matches(line).then_some(index))
                .collect()
        } else {
            Vec::new()
        };
    }

    fn visible_len(&self) -> usize {
        if self.filtered() {
            self.matches.len()
        } else {
            self.lines.len()
        }
    }

    fn visible_line(&self, index: usize) -> Option<(usize, &Line)> {
        let index = if self.filtered() {
            *self.matches.get(index)?
        } else {
            index
        };
        self.lines.get(index).map(|line| (index, line))
    }

    fn clear(&mut self) {
        *self = Self {
            query: std::mem::take(&mut self.query),
            channel: self.channel,
            ..Self::default()
        };
    }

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
            self.matches.clear();
            self.ink = Ink::default();
            self.bytes = 0
        }
        for (raw, channel) in tail.lines.into_iter().zip(tail.channels) {
            let line = Line::parse(&raw, channel, &mut self.ink);
            if self.filtered() && self.matches(&line) {
                self.matches.push(self.lines.len());
            }
            self.bytes += line.text.len();
            self.lines.push_back(line);
        }
        let mut retired = 0;
        while self.lines.len() > 1000 || self.bytes > 1024 * 1024 {
            if let Some(old) = self.lines.pop_front() {
                self.bytes -= old.text.len();
                retired += 1;
            } else {
                break;
            }
        }
        if retired != 0 && self.filtered() {
            self.matches
                .drain(..self.matches.partition_point(|index| *index < retired));
            for index in &mut self.matches {
                *index -= retired;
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
    generation: Option<String>,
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
        json!({"op":"stop","id":id,"requestId":intent,"generation":generation})
    };
    tokio::task::spawn_blocking(move || request(&data, msg).map(drop))
        .await
        .map_err(|e| e.to_string())?
}
fn display_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}
// Generated trials have an opaque directory name. Preserve explicit names
// and locations. Authorization, selection and RPCs always use the full id.
fn display_server_name(name:&str,root:&str)->String{
    let Some(token)=name.strip_prefix("试恢复-") else {return name.to_owned();};
    let mut segments=display_path(root).rsplit(['\\','/']).filter(|s|!s.is_empty());
    if token.len()==32 && token.bytes().all(|b|b.is_ascii_hexdigit()) && segments.next()==Some(name)
        && segments.next()==Some("trials") && segments.next()==Some("server-suite"){
        return format!("测试副本 · {}",token[..6].to_ascii_uppercase());
    }
    name.to_owned()
}

impl ServerRow {
    fn caption(&self)->String{
        if self.provider.is_some(){self.name.clone()} else {display_server_name(&self.name,&self.root)}
    }
}

// Full-v1 ids are minted from the same epoch duration as createdAt in
// server-suite/src/backup.rs. Preserve unfamiliar ids for the tooltip.
fn backup_time(id:&str)->Option<String>{
    let digits=id.strip_prefix("backup-")?;
    if digits.len()!=19 || !digits.bytes().all(|b|b.is_ascii_digit()){return None;}
    Some(crate::diagnostics::time(digits.parse::<u64>().ok()?/1_000_000))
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
    let labels:Vec<_>=rows.iter().map(ServerRow::caption).collect();
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let peers: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(j,_)| *j!=i && labels[*j]==labels[i])
                .map(|(j, _)| j)
                .collect();
            let label = if peers.is_empty() {
                labels[i].clone()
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
                format!("{} · {suffix}",labels[i])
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
    fn terminal_projection_preserves_the_original_filter_across_growth_and_reset() {
        let mut journal = Journal::default();
        let verify = |journal: &Journal, text: &str, channel: Option<&str>| {
            let query = text.to_lowercase();
            let legacy = journal
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| {
                    channel.is_none_or(|v| v == line.channel.as_ref())
                        && (query.is_empty() || line.text.to_lowercase().contains(&query))
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            assert_eq!(journal.visible_len(), legacy.len());
            assert_eq!(
                (0..journal.visible_len())
                    .map(|i| journal.visible_line(i).unwrap().0)
                    .collect::<Vec<_>>(),
                legacy
            );
            assert!(journal.visible_line(legacy.len()).is_none());
        };
        for generation in ["first", "second"] {
            for batch in 0..5 {
                let filter = if batch % 2 == 0 { "测 LOG" } else { "" };
                let channel = (batch % 3 != 1).then_some("warning");
                journal.set_filter(filter, channel);
                let batch_size = 290;
                let start = batch * batch_size;
                journal
                    .apply(Tail {
                        cursor: Cursor {
                            generation: generation.into(),
                            offset: ((batch + 1) * batch_size) as u64,
                        },
                        reset: batch == 0,
                        lines: (start..start + batch_size)
                            .map(|n| {
                                if n % 7 == 3 {
                                    format!("测 Log {n}")
                                } else {
                                    format!("消息 {n}")
                                }
                            })
                            .collect(),
                        channels: (start..start + batch_size)
                            .map(|n| if n % 5 == 0 { "warning" } else { "chat" }.into())
                            .collect(),
                        capture_error: None,
                        raw_logs: None,
                    })
                    .unwrap();
                verify(&journal, filter, channel);
            }
        }
        journal.clear();
        assert_eq!(journal.query, "测 log");
        assert_eq!(journal.channel, None);
        assert_eq!(journal.visible_len(), 0);
    }
    #[test]
    fn combined_tail_is_optional_and_its_errors_are_isolated() {
        let mut reply = json!({"state":"running"});
        assert!(take_tail(&mut reply).is_none());
        reply["logTail"] = json!({"lines":42});
        assert!(take_tail(&mut reply).unwrap().is_err());
        assert_eq!(decode_trial_status(reply).unwrap().state, "running");
        let mut reply = json!({"state":"stopped","logTail":{"lines":[], "channels":[],
            "reset":true,"cursor":{"generation":"0","offset":0}}});
        assert!(take_tail(&mut reply).unwrap().unwrap().reset);
        assert!(reply["logTail"].is_null());
    }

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
    fn shorten_only_generated_copy_names_and_recognize_only_full_snapshot_stamps(){
        let code="试恢复-a4b2c368212345678901234567890123";
        let path=format!(r"D:\profile\server-suite\trials\{code}");
        assert_eq!(display_server_name(code,&path),"测试副本 · A4B2C3");
        assert_eq!(display_server_name(code,&format!(r"D:\worlds\{code}")),code);
        assert_eq!(display_server_name("一号测试服",&path),"一号测试服");
        assert!(backup_time("backup-1797326459799637700").is_some());
        assert!(backup_time("backup-1797326459799637700-config").is_none());
        assert!(backup_time("external").is_none());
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
