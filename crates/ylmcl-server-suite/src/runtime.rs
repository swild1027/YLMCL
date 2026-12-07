use crate::performance::Performance;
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
    failed: bool,
    stopping: bool,
    recorded: bool,
    local_port: Option<u16>,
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
                _ => break,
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
            let Ok(mut out) = output.lock() else { break };
            for (text, channel) in batch.drain(..) {
                let message = text.split_once("]: ").map_or(text.as_str(), |(_, msg)| msg);
                if !out.ready && message.starts_with("Done (") && message.contains(")! For help") {
                    out.ready = true;
                    if let Some(paths) = &out.log_paths {
                        let file =
                            paths[0].with_file_name(format!("{}-ready.json", out.generation));
                        if let Err(e) = crate::service::store(&file, &json!(crate::service::now()))
                        {
                            out.capture_error = Some(e);
                        }
                    }
                }
                if let Some((nonce, reply)) = &out.permission {
                    if let Some(value) = message
                        .strip_prefix("[YlmclPermissions] YLMCL_PERMISSION ")
                        .and_then(|s| serde_json::from_str::<Value>(s).ok())
                        .filter(|v| v["nonce"] == nonce.as_str())
                    {
                        let _ = reply.try_send(value);
                        out.permission = None;
                    }
                }
                out.performance.observe(&text, Instant::now());
                while out.lines.len() >= 1000 || out.bytes + text.len() > 1024 * 1024 {
                    if let Some(removed) = out.lines.pop_front() {
                        out.bytes -= removed.0.len();
                    } else {
                        break;
                    }
                }
                out.bytes += text.len();
                out.seq += 1;
                out.lines.push_back((text, channel));
            }
        }
    });
    send
}
fn classify(text: &str) -> &'static str {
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
        if let Some(p) = self.child.as_mut() {
            if let Ok(Some(status)) = p.try_wait() {
                self.failed = !status.success()
                    || (!self.stopping && !self.output.lock().is_ok_and(|o| o.ready));
                self.child = None;
                self.capture_generation = None;
                self.stopping = false
            }
        }
        let state = if self.child.is_none() {
            if self.failed {
                "failed"
            } else {
                "stopped"
            }
        } else if self.stopping {
            "stopping"
        } else if self.output.lock().is_ok_and(|o| o.ready) {
            "running"
        } else {
            "starting"
        };
        let mut result = json!({"state":state,"pid":self.child.as_ref().map(Child::id)});
        if let Ok(out) = self.output.lock() {
            if out.generation != 0 {
                result["generation"] = json!(out.generation.to_string());
            }
        }
        if state == "running" {
            result["localPort"] = json!(self.local_port);
            if let Ok(out) = self.output.lock() {
                result["telemetry"] = out.performance.snapshot(Instant::now());
            }
        }
        result
    }
    pub fn start(
        &mut self,
        root: &Path,
        java: &Path,
        jar: &str,
        jvm_options: &[String],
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
            "environment":{"核心入口":jar,"Java 选择":ylmcl_storage::sha1_hex(java.as_os_str().as_encoded_bytes()),"JVM 参数":ylmcl_storage::sha1_hex(&serde_json::to_vec(jvm_options).map_err(|e|e.to_string())?) }});
        let record = data.join("start-attempt.json");
        crate::service::store(&record, &attempt)?;
        let result =
            self.start_observed(root, java, jar, jvm_options, data, generation, &mut attempt);
        attempt["pid"] = json!(self.child.as_ref().map(Child::id));
        attempt["failed"] = json!(result.is_err());
        // The original failure remains authoritative even if writing diagnostic evidence fails.
        if let Err(e) = crate::service::store(&record, &attempt) {
            eprintln!("server start observation: {e}");
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn start_observed(
        &mut self,
        root: &Path,
        java: &Path,
        jar: &str,
        jvm_options: &[String],
        data: &Path,
        generation: u128,
        attempt: &mut Value,
    ) -> Result<Value, String> {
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
        let args = crate::modpacks::arguments(root, jar)?;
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
            cmd.creation_flags(0x08000000);
        }
        cmd.args(jvm_options);
        if jar != crate::modpacks::MANAGED_TARGET && !jar.to_ascii_lowercase().ends_with(".jar") {
            cmd.arg("@user_jvm_args.txt");
        }
        if let Some(session) = &capture {
            cmd.arg(session);
        }
        attempt["stage"] = json!("starting_process");
        let mut p = cmd
            .current_dir(root)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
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
        attempt["stage"] = json!("process_started");
        self.failed = false;
        self.stopping = false;
        self.recorded = false;
        crate::service::store(
            &data.join("launch-evidence.json"),
            &json!({"generation":generation.to_string(),"startedAt":crate::service::now(), "pid":self.child.as_ref().map(Child::id),"jar":jar,"java":java,"heap":crate::duty::heap(jvm_options),"propertiesSha256":config,"localPort":port}),
        )?;
        Ok(self.status())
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
                return if self.failed {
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
        let generation = out.generation.to_string();
        let first = out.seq - out.lines.len() as u64;
        let offset = cursor["offset"]
            .as_u64()
            .filter(|&n| cursor["generation"] == generation && n >= first && n <= out.seq);
        let (lines, channels): (Vec<&str>, Vec<&str>) = out
            .lines
            .iter()
            .skip((offset.unwrap_or(first) - first) as usize)
            .map(|(text, channel)| (text.as_str(), *channel))
            .unzip();
        let telemetry = self
            .child
            .as_ref()
            .and_then(|_| out.ready.then(|| out.performance.snapshot(Instant::now())));
        Ok(
            json!({"cursor":{"generation":generation,"offset":out.seq},"lines":lines,"reset":offset.is_none(),
            "channels":channels,"rawLogs":out.log_paths,"captureError":out.capture_error,"telemetry":telemetry}),
        )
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
    pub fn remember_run(&mut self, dir: &Path) -> Result<(), String> {
        if self.recorded
            || self.failed
            || self.child.is_some()
            || !self.output.lock().is_ok_and(|o| o.ready)
        {
            return Ok(());
        }
        super::service::store(&dir.join("last-ready.json"), &json!(self.warnings()))?;
        let attempt = crate::service::read_optional(&dir.join("start-attempt.json"))?;
        if !attempt.is_null()
            && self
                .output
                .lock()
                .is_ok_and(|o| attempt["generation"] == o.generation.to_string())
        {
            crate::service::store(&dir.join("last-ready-environment.json"), &attempt)?;
        }
        self.recorded = true;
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
        let attempt = crate::service::read_optional(&dir.join("start-attempt.json"))?;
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
