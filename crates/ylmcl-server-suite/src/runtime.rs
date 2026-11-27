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
    performance: Performance,
}
#[derive(Default)]
pub struct Runtime {
    child: Option<Child>,
    output: Arc<Mutex<Output>>,
    failed: bool,
    stopping: bool,
    recorded: bool,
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
                if text.contains("Done (") && text.contains("For help") {
                    out.ready = true;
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
        if state == "running" {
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
        let args = crate::modpacks::arguments(root, jar)?;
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
        let generation = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = data.join("output");
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建原始日志目录：{e}"))?;
        let paths =
            ["stdout", "stderr"].map(|stream| dir.join(format!("{generation}-{stream}.log")));
        let open_log =
            |path: &Path| File::create_new(path).map_err(|e| format!("无法创建原始日志：{e}"));
        let stdout = open_log(&paths[0])?;
        let stderr = open_log(&paths[1])?;
        let mut cmd = Command::new(java);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut p = cmd
            .current_dir(root)
            .args(jvm_options)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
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
        self.failed = false;
        self.stopping = false;
        self.recorded = false;
        Ok(self.status())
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
        Ok(
            json!({"status":state,"workingSetBytes":working_set,"hasBaseline":previous.is_some(),"messages":changed}),
        )
    }
    pub fn logs(&self) -> Value {
        self.output
            .lock()
            .map(|o| json!(o.lines.iter().map(|(text, _)| text).collect::<Vec<_>>()))
            .unwrap_or(json!([]))
    }
}
