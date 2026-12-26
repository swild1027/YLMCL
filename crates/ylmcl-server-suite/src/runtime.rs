use crate::{
    duty::{latest_launch, LAUNCH_EVIDENCE_FILE, START_ATTEMPT_FILE},
    performance::Performance,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
#[derive(Default)]
struct Output {
    lines: VecDeque<(String, &'static str)>,
    ready: bool,
    closed: bool,
    seq: u64,
    bytes: usize,
    generation: u128,
    log_paths: Option<[PathBuf; 2]>,
    capture_error: Option<String>,
    permission: Option<(String, crossbeam_channel::Sender<Value>)>,
    performance: Performance,
}
#[derive(Default)]
pub struct Runtime {
    pub capture_generation: Option<u128>,
    child: Option<Child>,
    output: Arc<Mutex<Output>>,
    exit: RunExit,
    stopping: bool,
    baseline: ReadyBaseline,
    join_identity: Value,
    local_port: Option<u16>,
}

/// The process is already gone when waiting for its final readiness evidence.
/// A pipe inherited by an unrelated descendant must not prevent retirement,
/// backup or another launch indefinitely.
#[derive(Default)]
enum RunExit {
    #[default]
    Stopped,
    AwaitingOutput(Instant),
    Failed,
}

const EXIT_OUTPUT_GRACE: Duration = Duration::from_millis(250);

/// Only returned once the child and its streams belong to the supervisor.
/// This is not a readiness observation or a persistence receipt.
struct SpawnedRun {
    pid: u32,
    started_at: u64,
    local_port: Option<u16>,
    properties_sha256: Option<String>,
}

#[derive(Default)]
enum ReadyBaseline {
    #[default]
    Pending,
    RetryAfter(Instant),
    Saved,
}
type LogRecord = (String, &'static str);
fn consume(
    r: impl Read + Send + 'static,
    mut file: Option<File>,
    output: Arc<Mutex<Output>>,
    records: crossbeam_channel::Sender<LogRecord>,
) {
    thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut line = Vec::new();
        let mut truncated = false;
        loop {
            let buf = match r.fill_buf() {
                Ok(buf) if !buf.is_empty() => buf,
                Ok(_) => break,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    if let Ok(mut out) = output.lock() {
                        out.capture_error = Some(format!("服务器日志管道读取失败：{error}"));
                    }
                    break;
                }
            };
            let end = buf.iter().position(|b| *b == b'\n');
            let len = end.unwrap_or(buf.len());
            let consumed = len + usize::from(end.is_some());
            if let Some(Err(error)) = file.as_mut().map(|f| f.write_all(&buf[..consumed])) {
                file = None;
                if let Ok(mut out) = output.lock() {
                    out.capture_error = Some(format!("原始日志写入失败：{error}"));
                }
            }
            truncated |= line.len() + len > 8192;
            line.extend_from_slice(&buf[..len.min(8192 - line.len())]);
            r.consume(consumed);
            if end.is_some() {
                if records.send(output_line(&line, truncated)).is_err() {
                    return;
                }
                line.clear();
                truncated = false;
            }
        }
        if !line.is_empty() {
            let _ = records.send(output_line(&line, truncated));
        }
    });
}

fn output_line(line: &[u8], truncated: bool) -> LogRecord {
    let mut text = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned();
    if truncated {
        text.push_str(" …［完整行见原始日志］");
    }
    let channel = classify(&text);
    (text, channel)
}

fn aggregate(output: Arc<Mutex<Output>>) -> crossbeam_channel::Sender<LogRecord> {
    aggregate_with(output, |path, at| crate::service::store(path, &json!(at)))
}

fn aggregate_with(
    output: Arc<Mutex<Output>>,
    persist_ready: impl Fn(&Path, u64) -> Result<(), String> + Send + 'static,
) -> crossbeam_channel::Sender<LogRecord> {
    let (send, recv) = crossbeam_channel::bounded(256);
    thread::spawn(move || {
        let mut batch = Vec::<LogRecord>::with_capacity(128);
        while let Ok(first) = recv.recv() {
            batch.push(first);
            let deadline = Instant::now() + Duration::from_millis(33);
            while batch.len() < 128 {
                match recv.recv_deadline(deadline) {
                    Ok(record) => batch.push(record),
                    Err(_) => break,
                }
            }
            let pending_ready = {
                let Ok(mut out) = output.lock() else { break };
                let mut pending_ready = None;
                for record in batch.drain(..) {
                    pending_ready = out.ingest(record).or(pending_ready);
                }
                pending_ready
            };
            // Live readiness and its log cursor are published under the
            // lock; performing the durable write is not part of that update.
            if let Some((file, at)) = pending_ready {
                if let Err(error) = persist_ready(&file, at) {
                    if let Ok(mut out) = output.lock() {
                        out.capture_error = Some(format!("服务器就绪证据保存失败：{error}"));
                    }
                }
            }
        }
        if let Ok(mut out) = output.lock() {
            out.closed = true;
        }
    });
    send
}

impl Output {
    fn ingest(&mut self, (text, channel): LogRecord) -> Option<(PathBuf, u64)> {
        let message = text.split_once("]: ").map_or(text.as_str(), |(_, msg)| msg);
        let pending_ready =
            if !self.ready && message.starts_with("Done (") && message.contains(")! For help") {
                self.ready = true;
                self.log_paths.as_ref().map(|paths| {
                    (
                        paths[0].with_file_name(format!("{}-ready.json", self.generation)),
                        crate::service::now(),
                    )
                })
            } else {
                None
            };
        if let Some((nonce, reply)) = &self.permission {
            if let Some(value) = message
                .strip_prefix("[YlmclPermissions] YLMCL_PERMISSION ")
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .filter(|v| v["nonce"] == nonce.as_str())
            {
                let _ = reply.try_send(value);
                self.permission = None;
            }
        }
        self.performance.observe(&text, Instant::now());
        while self.lines.len() >= 1000 || self.bytes + text.len() > 1024 * 1024 {
            if let Some(removed) = self.lines.pop_front() {
                self.bytes -= removed.0.len();
            } else {
                break;
            }
        }
        self.bytes += text.len();
        self.seq += 1;
        self.lines.push_back((text, channel));
        pending_ready
    }
}
pub(crate) fn classify(text: &str) -> &'static str {
    use regex::Regex;
    use std::sync::LazyLock;
    static ANSI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").unwrap());
    static CHAT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^<[A-Za-z0-9_]{1,16}>\s").unwrap());
    static WARNING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\[(?:[^\]\r\n]+/)?(?:WARN|ERROR|FATAL)\]|^(?:WARN|ERROR|FATAL)\b|Exception in thread",
        )
        .unwrap()
    });
    let line = ANSI.replace_all(text, "");
    let message = line.split_once("]: ").map_or(line.as_ref(), |(_, m)| m);
    if CHAT.is_match(message) {
        "chat"
    } else if WARNING.is_match(&line) {
        "warning"
    } else {
        "log"
    }
}
impl Runtime {
    pub fn status(&mut self) -> Value {
        self.observe(None)
    }

    // Keep readiness, telemetry and the requested log cursor on one side
    // of a single output batch. Null asks for the full bounded tail.
    pub fn observe(&mut self, cursor: Option<&Value>) -> Value {
        if let Some(p) = self.child.as_mut() {
            if let Ok(Some(status)) = p.try_wait() {
                self.exit = if !status.success() {
                    RunExit::Failed
                } else if self.stopping {
                    RunExit::Stopped
                } else {
                    RunExit::AwaitingOutput(Instant::now() + EXIT_OUTPUT_GRACE)
                };
                self.child = None;
                self.capture_generation = None;
                self.stopping = false
            }
        }
        let output = self.output.lock().ok();
        let ready = output.as_ref().is_some_and(|out| out.ready);
        if let RunExit::AwaitingOutput(until) = self.exit {
            if ready {
                self.exit = RunExit::Stopped;
            } else if output.as_ref().is_none_or(|out| out.closed) || Instant::now() >= until {
                self.exit = RunExit::Failed;
            }
        }
        let state = if self.child.is_none() {
            match self.exit {
                RunExit::Stopped => "stopped",
                RunExit::AwaitingOutput(_) => "stopping",
                RunExit::Failed => "failed",
            }
        } else if self.stopping {
            "stopping"
        } else if ready {
            "running"
        } else {
            "starting"
        };
        let mut result = json!({"state":state,"pid":self.child.as_ref().map(Child::id)});
        if let Some(out) = output {
            if out.generation != 0 {
                result["generation"] = json!(out.generation.to_string());
            }
            if state == "running" {
                result["localPort"] = json!(self.local_port);
                result["runIdentity"] = self.join_identity.clone();
                result["telemetry"] = out.performance.snapshot(Instant::now());
            }
            if let Some(cursor) = cursor {
                result["logTail"] = Self::project_tail(&out, cursor);
            }
        } else if cursor.is_some() {
            result["logTailError"] = json!("日志暂时不可读");
        }
        result
    }
    pub fn start(
        &mut self,
        root: &Path,
        java: &Path,
        jar: &str,
        preferences: &crate::preferences::Preferences,
        data: &Path,
    ) -> Result<Value, String> {
        if self.child.is_some() {
            return Err("实例已经运行".into());
        }
        let generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mut attempt = json!({"generation":generation.to_string(),"stage":"validating_instance","startedAt":crate::service::now(),
            "environment":{"核心入口":jar,"Java 选择":ylmcl_storage::sha1_hex(java.as_os_str().as_encoded_bytes()) }});
        // Keep the most recent established launch across a new attempt that
        // fails before spawning, including one previously stored only here.
        match latest_launch(data) {
            Ok(last) if !last.is_null() => attempt["lastLaunch"] = last,
            Ok(_) => {}
            Err(error) => ylmcl_storage::diagnostic!("previous server launch evidence: {error}"),
        }
        let record = data.join(START_ATTEMPT_FILE);
        crate::service::store(&record, &attempt)?;
        let result =
            self.start_observed(root, java, jar, preferences, data, generation, &mut attempt);
        match &result {
            Ok(run) => {
                attempt["stage"] = json!("process_started");
                attempt["pid"] = json!(run.pid);
                attempt["failed"] = json!(false);
                attempt["lastLaunch"] = json!({
                    "generation": generation.to_string(), "startedAt": run.started_at,
                    "pid": run.pid, "jar": jar, "java": java.to_string_lossy(),
                    "heap": attempt["plannedHeap"], "jvmPolicy": preferences.jvm_policy, "tuning":attempt["tuning"],
                    "propertiesSha256": run.properties_sha256, "localPort": run.local_port, "runIdentity":self.join_identity
                });
                // Keep the older on-disk reader working, but this projection
                // cannot turn a supervised child into a failed start.
                if let Err(error) =
                    crate::service::store(&data.join(LAUNCH_EVIDENCE_FILE), &attempt["lastLaunch"])
                {
                    ylmcl_storage::diagnostic!("server launch evidence projection: {error}");
                    attempt["launchProjectionError"] = json!(error);
                }
            }
            Err(_) => {
                attempt["pid"] = Value::Null;
                attempt["failed"] = json!(true);
            }
        }
        if let Err(error) = crate::service::store(&record, &attempt) {
            ylmcl_storage::diagnostic!("server start observation: {error}");
        }
        result.map(|_| self.status())
    }

    #[allow(clippy::too_many_arguments)]
    fn start_observed(
        &mut self,
        root: &Path,
        java: &Path,
        jar: &str,
        preferences: &crate::preferences::Preferences,
        data: &Path,
        generation: u128,
        attempt: &mut Value,
    ) -> Result<SpawnedRun, String> {
        let lineage = crate::service::read_optional(&data.join("clone.json"))?;
        if !lineage.is_null() {
            let values = crate::properties::select(
                &crate::inspect::properties(root)?,
                &["server-ip", "server-port", "enable-rcon", "enable-query"],
            )?;
            let port = values
                .get("server-port")
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|n| *n > 0);
            if values.get("server-ip").map(String::as_str) != Some("127.0.0.1")
                || port.is_none()
                || lineage["port"]
                    .as_u64()
                    .is_some_and(|p| Some(p) != port.map(u64::from))
                || ["enable-rcon", "enable-query"].iter().any(|key| {
                    values
                        .get(*key)
                        .is_none_or(|v| !v.eq_ignore_ascii_case("false"))
                })
            {
                return Err("副本本机端口或绑定配置已改变，请先恢复独立端口与回环地址，并关闭 RCON 和 Query".into());
            }
        }
        attempt["stage"] = json!("resolving_target");
        let mut plan = crate::jvm::plan(root, jar, preferences)?;
        attempt["plannedHeap"] = json!(crate::duty::heap(&plan.options));
        let config = crate::maintenance::optional_hash(&root.join("server.properties"))?;
        // Observational metadata must not add a new startup failure path.
        let port = crate::inspect::configured_port(root).ok();
        attempt["environment"]["服务器配置"] = json!(config);
        attempt["stage"] = json!("selecting_java");
        if !java.is_absolute()
            || !java.is_file()
            || !matches!(
                java.file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_ascii_lowercase)
                    .as_deref(),
                Some("java" | "java.exe")
            )
        {
            return Err("请选择有效的 Java 可执行文件".into());
        }
        attempt["stage"] = json!("preparing_logs");
        let dir = data.join("output");
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建原始日志目录：{e}"))?;
        let paths =
            ["stdout", "stderr"].map(|stream| dir.join(format!("{generation}-{stream}.log")));
        let open_log =
            |path: &Path| File::create_new(path).map_err(|e| format!("无法创建原始日志：{e}"));
        let stdout = open_log(&paths[0])?;
        let stderr = open_log(&paths[1])?;
        let mut cmd = Command::new(java);
        let capture = crate::worldpoints::online::for_launch(data, root, jar, generation)?;
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000 | preferences.jvm_policy.priority.creation_flag());
        }
        if preferences.jvm_policy.smart {
            let outcome = plan.tune(java);
            attempt["tuning"] = json!(outcome.description());
        }
        attempt["environment"]["JVM 参数"] = json!(ylmcl_storage::sha1_hex(
            &serde_json::to_vec(&plan.options).map_err(|e| e.to_string())?
        ));
        plan.append_options(&mut cmd);
        if let Some(session) = &capture {
            cmd.arg(session);
        }
        attempt["stage"] = json!("starting_process");
        let mut p = cmd
            .current_dir(root)
            .args(plan.target)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let run = SpawnedRun {
            pid: p.id(),
            started_at: crate::service::now(),
            local_port: port,
            properties_sha256: config,
        };
        self.capture_generation = capture.map(|_| generation);
        self.output = Arc::new(Mutex::new(Output {
            generation,
            log_paths: Some(paths),
            ..Default::default()
        }));
        let records = aggregate(self.output.clone());
        consume(
            p.stdout.take().unwrap(),
            Some(stdout),
            self.output.clone(),
            records.clone(),
        );
        consume(
            p.stderr.take().unwrap(),
            Some(stderr),
            self.output.clone(),
            records,
        );
        self.child = Some(p);
        self.local_port = port;
        self.join_identity = plan.identity;
        self.exit = RunExit::Stopped;
        self.stopping = false;
        self.baseline = ReadyBaseline::Pending;
        Ok(run)
    }
    pub(crate) fn permission_query(
        &mut self,
        root: &Path,
        req: &Value,
        status: &Value,
    ) -> Result<PermissionProbe, String> {
        let player = crate::service::field(req, "player")?;
        let world = crate::service::field(req, "world")?;
        let permission = crate::service::field(req, "permission")?;
        if !(player.len() <= 16
            && player
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || player.len() == 36
                && player.bytes().enumerate().all(|(i, b)| {
                    if [8, 13, 18, 23].contains(&i) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                }))
            || !crate::inspect::filename(world)
            || world.len() > 240
            || permission.len() > 160
            || !permission
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.*:-".contains(&b))
        {
            return Err("请填写玩家名或完整 UUID、世界名和单项权限".into());
        }
        let mut evidence = json!({"player":player,"world":world,"permission":permission,"generation":status["generation"],"observedAt":crate::service::now()});
        let mut receiver = None;
        if status["state"] != "running" {
            evidence["reason"] = json!("not_running");
        } else {
            let plugins = crate::plugins::list(root)?;
            let present = |name: &str| {
                plugins.as_array().unwrap().iter().any(|p| {
                    p["name"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(name))
                })
            };
            if !present("LuckPerms") {
                evidence["reason"] = json!("missing_plugin");
            } else if !present("YlmclPermissions") {
                evidence["reason"] = json!("missing_bridge");
            } else {
                let nonce = format!(
                    "{:032x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                );
                let (tx, rx) = crossbeam_channel::bounded(1);
                {
                    let mut out = self.output.lock().map_err(|e| e.to_string())?;
                    if out.permission.is_some() {
                        return Err("已有权限查询在等待回执".into());
                    }
                    out.permission = Some((nonce.clone(), tx));
                }
                if let Err(e) = self.command(&format!(
                    "ylmclpermissions:ylmclpermission {nonce} {player} {} {permission}",
                    hex::encode(world)
                )) {
                    self.output.lock().map_err(|e| e.to_string())?.permission = None;
                    return Err(e);
                }
                receiver = Some((rx, self.output.clone(), nonce));
            }
        }
        Ok(PermissionProbe { evidence, receiver })
    }
    pub fn command(&mut self, line: &str) -> Result<Value, String> {
        if line.contains(['\n', '\r', '\0']) || line.trim().is_empty() || line.len() > 4096 {
            return Err("请输入单条有效指令".into());
        }
        let stdin = self
            .child
            .as_mut()
            .and_then(|p| p.stdin.as_mut())
            .ok_or("服务器未运行")?;
        writeln!(stdin, "{line}")
            .and_then(|_| stdin.flush())
            .map_err(|e| e.to_string())?;
        Ok(Value::Null)
    }
    pub fn stop(&mut self) -> Result<Value, String> {
        self.command("stop")?;
        self.stopping = true;
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.status();
            if self.child.is_none() {
                return if matches!(self.exit, RunExit::Failed) {
                    Err("停服时进程异常退出".into())
                } else {
                    Ok(status)
                };
            }
            if Instant::now() >= until {
                return Err("等待正常停服超时，请查看日志".into());
            }
            thread::sleep(Duration::from_millis(100))
        }
    }
    pub fn await_ready(&mut self) -> Result<Value, String> {
        let end = Instant::now() + Duration::from_secs(180);
        loop {
            let s = self.status();
            match s["state"].as_str() {
                Some("running") => return Ok(s),
                Some("failed" | "stopped") => {
                    return Err("维护后核心未就绪便退出，请查看控制台日志与本次备份".into())
                }
                _ => (),
            }
            if Instant::now() >= end {
                return Err("服务端仍未报告就绪，请查看控制台".into());
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    pub fn tail(&self, cursor: &Value) -> Result<Value, String> {
        let out = self.output.lock().map_err(|e| e.to_string())?;
        let mut reply = Self::project_tail(&out, cursor);
        // Older clients also consume telemetry through standalone logTail.
        reply["telemetry"] = if self.child.is_some() && out.ready {
            out.performance.snapshot(Instant::now())
        } else {
            Value::Null
        };
        Ok(reply)
    }

    fn project_tail(out: &Output, cursor: &Value) -> Value {
        let generation = out.generation.to_string();
        let first = out.seq - out.lines.len() as u64;
        let offset = cursor["offset"]
            .as_u64()
            .filter(|&n| cursor["generation"] == generation && n >= first && n <= out.seq);
        let (lines, channels) = out
            .lines
            .iter()
            .skip((offset.unwrap_or(first) - first) as usize)
            .map(|(text, channel)| (Value::String(text.clone()), Value::from(*channel)))
            .unzip();
        let mut tail = json!({"cursor":{"generation":generation,"offset":out.seq},"reset":offset.is_none(),
            "rawLogs":out.log_paths,"captureError":out.capture_error});
        tail["lines"] = Value::Array(lines);
        tail["channels"] = Value::Array(channels);
        tail
    }
    fn warnings(&self) -> Vec<String> {
        self.output
            .lock()
            .map(|o| {
                o.lines
                    .iter()
                    .map(|(text, _)| text)
                    .filter(|s| {
                        s.contains("WARN") || s.contains("ERROR") || s.contains("Exception")
                    })
                    .rev()
                    .take(40)
                    .map(|s| {
                        s.split_once("]: ")
                            .map_or(s.as_str(), |(_, v)| v)
                            .to_owned()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn remember_run(&mut self, dir: &Path) {
        match self.baseline {
            ReadyBaseline::Saved => return,
            ReadyBaseline::RetryAfter(when) if Instant::now() < when => return,
            _ => {}
        }
        if !matches!(self.exit, RunExit::Stopped)
            || self.child.is_some()
            || !self.output.lock().is_ok_and(|o| o.ready)
        {
            return;
        }
        self.baseline = match self.save_ready_baseline(dir) {
            Ok(()) => ReadyBaseline::Saved,
            Err(error) => {
                ylmcl_storage::diagnostic!("server ready baseline not saved: {error}");
                ReadyBaseline::RetryAfter(Instant::now() + Duration::from_secs(5))
            }
        };
    }
    fn save_ready_baseline(&self, dir: &Path) -> Result<(), String> {
        let mut attempt = crate::service::read_optional(&dir.join(START_ATTEMPT_FILE))?;
        crate::service::store(&dir.join("last-ready.json"), &json!(self.warnings()))?;
        if !attempt.is_null()
            && self
                .output
                .lock()
                .is_ok_and(|o| attempt["generation"] == o.generation.to_string())
        {
            // The environment baseline need not keep a second full launch
            // record, which has its own durable owner.
            if let Some(attempt) = attempt.as_object_mut() {
                attempt.remove("lastLaunch");
            }
            crate::service::store(&dir.join("last-ready-environment.json"), &attempt)?;
        }
        Ok(())
    }
    pub fn diagnose(&mut self, dir: &Path) -> Result<Value, String> {
        let state = self.status();
        let warnings = self.warnings();
        let previous = match std::fs::read(dir.join("last-ready.json")) {
            Ok(b) => Some(serde_json::from_slice::<Vec<String>>(&b).map_err(|e| e.to_string())?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        let changed: Vec<_> = warnings
            .iter()
            .filter(|s| previous.as_ref().is_none_or(|p| !p.contains(s)))
            .collect();
        #[cfg(windows)]
        let working_set = if let Some(child) = &self.child {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::ProcessStatus::{
                K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
            };
            let mut mem: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
            mem.cb = std::mem::size_of_val(&mem) as u32;
            if unsafe { K32GetProcessMemoryInfo(child.as_raw_handle(), &mut mem, mem.cb) } == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Some(mem.WorkingSetSize)
        } else {
            None
        };
        #[cfg(not(windows))]
        let working_set: Option<usize> = None;
        let attempt = crate::service::read_optional(&dir.join(START_ATTEMPT_FILE))?;
        let baseline = crate::service::read_optional(&dir.join("last-ready-environment.json"))?;
        let changed_keys: Vec<_> = attempt["environment"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                baseline["environment"]
                    .get(k)
                    .filter(|old| *old != v)
                    .map(|_| k)
            })
            .collect();
        Ok(
            json!({"status":state,"workingSetBytes":working_set,"hasBaseline":previous.is_some(),"messages":changed,
                "attempt":(!attempt.is_null()).then(||json!({"generation":attempt["generation"],"stage":attempt["stage"],"failed":attempt["failed"],"pid":attempt["pid"],"changed":changed_keys}))}),
        )
    }
    pub fn logs(&self) -> Value {
        self.output
            .lock()
            .map(|o| json!(o.lines.iter().map(|(text, _)| text).collect::<Vec<_>>()))
            .unwrap_or(json!([]))
    }
}

type PendingPermission = (
    crossbeam_channel::Receiver<Value>,
    Arc<Mutex<Output>>,
    String,
);
pub(crate) struct PermissionProbe {
    evidence: Value,
    receiver: Option<PendingPermission>,
}
impl PermissionProbe {
    pub(crate) fn finish(mut self, id: &str) -> Value {
        if let Some((rx, output, nonce)) = self.receiver {
            match rx.recv_timeout(Duration::from_secs(8)) {
                Ok(reply)
                    if ["player", "world", "permission"]
                        .iter()
                        .all(|k| reply[k] == self.evidence[k]) =>
                {
                    let generation = self.evidence["generation"].clone();
                    self.evidence = reply;
                    self.evidence["generation"] = generation;
                }
                _ => self.evidence["reason"] = json!("timeout"),
            }
            if let Ok(mut out) = output.lock() {
                if out.permission.as_ref().is_some_and(|(n, _)| n == &nonce) {
                    out.permission = None;
                }
            }
        }
        self.evidence["serverId"] = json!(id);
        self.evidence
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DONE: &str = "[Server/INFO]: Done (0.01s)! For help, type help";

    #[test]
    fn readiness_disk_write_does_not_hold_the_live_output_lock() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = Runtime {
            output: Arc::new(Mutex::new(Output {
                log_paths: Some([dir.path().join("out.log"), dir.path().join("err.log")]),
                generation: 125,
                ..Output::default()
            })),
            ..Runtime::default()
        };
        let (entered, started) = crossbeam_channel::bounded(0);
        let (unblock, blocked) = crossbeam_channel::bounded::<()>(0);
        let records = aggregate_with(runtime.output.clone(), move |path, _| {
            assert_eq!(path.file_name().unwrap(), "125-ready.json");
            entered.send(()).unwrap();
            blocked.recv().unwrap();
            Err("injected readiness write error".into())
        });
        records.send(output_line(DONE.as_bytes(), false)).unwrap();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        let available = runtime
            .output
            .try_lock()
            .map(|output| (output.ready, output.lines.len()))
            .ok();
        let tail = available.map(|_| runtime.tail(&Value::Null));
        unblock.send(()).unwrap();
        drop(records);
        assert_eq!(available, Some((true, 1)));
        assert_eq!(tail.unwrap().unwrap()["lines"], json!([DONE]));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            {
                let output = runtime.output.lock().unwrap();
                if output.closed {
                    assert!(output.ready);
                    assert!(output
                        .capture_error
                        .as_deref()
                        .unwrap()
                        .contains("injected"));
                    break;
                }
            }
            assert!(Instant::now() < until, "log aggregator did not complete");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn combined_observation_preserves_legacy_cursors_without_duplicate_telemetry() {
        let mut runtime = Runtime::default();
        {
            let mut out = runtime.output.lock().unwrap();
            out.generation = 42;
            out.ingest(("first".into(), "log"));
        }
        assert!(runtime.status().get("logTail").is_none());
        let mut old = runtime.tail(&Value::Null).unwrap();
        old.as_object_mut().unwrap().remove("telemetry");
        let first = runtime.observe(Some(&Value::Null));
        assert_eq!(first["logTail"], old);
        let cursor = &first["logTail"]["cursor"];
        let quiet = runtime.observe(Some(cursor));
        assert_eq!(quiet["logTail"]["reset"], false);
        assert_eq!(quiet["logTail"]["lines"], json!([]));
        runtime
            .output
            .lock()
            .unwrap()
            .ingest(("second".into(), "warning"));
        let next = runtime.observe(Some(cursor));
        assert_eq!(next["logTail"]["lines"], json!(["second"]));
        assert_eq!(next["logTail"]["channels"], json!(["warning"]));
        assert_eq!(next["logTail"]["cursor"]["offset"], 2);
        assert_eq!(
            runtime.observe(Some(&json!({"generation":"41","offset":2})))["logTail"]["reset"],
            true
        );
    }

    fn reaped_fixture() -> Runtime {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
        Runtime {
            child: Some(child),
            ..Runtime::default()
        }
    }

    #[test]
    fn a_clean_exit_can_still_have_readiness_waiting_in_the_log_pipeline() {
        let mut runtime = reaped_fixture();
        let initial = runtime.status();
        assert!(initial["pid"].is_null());
        assert_eq!(initial["state"], "stopping");
        let records = aggregate(runtime.output.clone());
        records.send(output_line(DONE.as_bytes(), false)).unwrap();
        drop(records);
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let state = runtime.status();
            if state["state"] != "stopping" || Instant::now() >= until {
                assert_eq!(state["state"], "stopped");
                assert!(state["pid"].is_null());
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn draining_without_readiness_or_reaching_the_deadline_settles_failed() {
        let mut closed = reaped_fixture();
        closed.output.lock().unwrap().closed = true;
        assert_eq!(closed.status()["state"], "failed");

        let mut lingering = reaped_fixture();
        assert_eq!(lingering.status()["state"], "stopping");
        // Simulate the deadline expiring without needing a real pipe holder.
        lingering.exit = RunExit::AwaitingOutput(Instant::now());
        let final_status = lingering.status();
        assert!(final_status["pid"].is_null());
        assert_eq!(final_status["state"], "failed");
    }

    #[test]
    fn a_requested_clean_stop_does_not_wait_for_readiness_or_pipe_eof() {
        let mut runtime = reaped_fixture();
        runtime.stopping = true;
        let status = runtime.status();
        assert_eq!(status["state"], "stopped");
        assert!(status["pid"].is_null());
    }

    #[test]
    fn an_interrupted_pipe_read_does_not_close_the_observation() {
        struct InterruptOnce(Option<&'static [u8]>);
        impl Read for InterruptOnce {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let Some(input) = self.0.as_mut() else {
                    self.0 = Some(DONE.as_bytes());
                    return Err(std::io::ErrorKind::Interrupted.into());
                };
                input.read(buf)
            }
        }
        let output = Arc::new(Mutex::new(Output::default()));
        let (records, received) = crossbeam_channel::bounded(1);
        consume(InterruptOnce(None), None, output.clone(), records);
        assert_eq!(
            received.recv_timeout(Duration::from_secs(5)).unwrap().0,
            DONE
        );
        assert!(output.lock().unwrap().capture_error.is_none());
    }

    #[test]
    fn a_failed_ready_baseline_is_retryable_without_changing_the_stopped_state() {
        let dir = tempfile::tempdir().unwrap();
        let warnings = dir.path().join("last-ready.json");
        fs::create_dir(&warnings).unwrap();
        let mut runtime = Runtime {
            output: Arc::new(Mutex::new(Output {
                ready: true,
                generation: 100,
                ..Output::default()
            })),
            ..Runtime::default()
        };

        runtime.remember_run(dir.path());
        assert_eq!(runtime.status()["state"], "stopped");
        assert!(matches!(runtime.baseline, ReadyBaseline::RetryAfter(at) if at > Instant::now()));
        fs::remove_dir(&warnings).unwrap();
        runtime.remember_run(dir.path());
        assert!(
            !warnings.exists(),
            "do not retry a broken destination on every poll"
        );

        runtime.baseline = ReadyBaseline::RetryAfter(Instant::now());
        runtime.remember_run(dir.path());
        assert!(matches!(runtime.baseline, ReadyBaseline::Saved));
        assert_eq!(crate::service::read_optional(&warnings).unwrap(), json!([]));
    }
}
