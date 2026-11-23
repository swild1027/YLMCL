use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
#[derive(Default)]
struct Output {
    lines: VecDeque<String>,
    ready: bool,
    seq: u64,
    bytes: usize,
    generation: u128,
}
#[derive(Default)]
pub struct Runtime {
    child: Option<Child>,
    output: Arc<Mutex<Output>>,
    failed: bool,
    stopping: bool,
    recorded: bool,
}
fn consume(r: impl Read + Send + 'static, output: Arc<Mutex<Output>>) {
    thread::spawn(move || {
        let mut r = BufReader::new(r);
        let mut line = Vec::new();
        loop {
            let buf = match r.fill_buf() {
                Ok(buf) if !buf.is_empty() => buf,
                _ => break,
            };
            let end = buf.iter().position(|b| *b == b'\n');
            let len = end.unwrap_or(buf.len());
            line.extend_from_slice(&buf[..len.min(8192 - line.len())]);
            r.consume(len + usize::from(end.is_some()));
            if end.is_some() {
                let text = String::from_utf8_lossy(&line).trim_end().to_owned();
                line.clear();
                if let Ok(mut out) = output.lock() {
                    if text.contains("Done (") && text.contains("For help") {
                        out.ready = true
                    }
                    while out.lines.len() >= 1000 || out.bytes + text.len() > 1024 * 1024 {
                        if let Some(removed) = out.lines.pop_front() {
                            out.bytes -= removed.len();
                        } else {
                            break;
                        }
                    }
                    out.bytes += text.len();
                    out.seq += 1;
                    out.lines.push_back(text);
                }
            }
        }
    });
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
        json!({"state":state,"pid":self.child.as_ref().map(Child::id)})
    }
    pub fn start(
        &mut self,
        root: &Path,
        java: &Path,
        jar: &str,
        memory_mib: u32,
    ) -> Result<Value, String> {
        if self.child.is_some() {
            return Err("实例已经运行".into());
        }
        if !super::inspect::filename(jar)
            || !jar.to_lowercase().ends_with(".jar")
            || !super::inspect::plain(&root.join(jar))?.is_file()
        {
            return Err("请选择服务端目录内的 JAR".into());
        }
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
        let mut cmd = Command::new(java);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut p = cmd
            .current_dir(root)
            .arg(format!("-Xmx{memory_mib}M"))
            .args(["-jar", jar, "nogui"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        self.output = Arc::new(Mutex::new(Output {
            generation: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            ..Default::default()
        }));
        consume(p.stdout.take().unwrap(), self.output.clone());
        consume(p.stderr.take().unwrap(), self.output.clone());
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
        let lines: Vec<_> = out
            .lines
            .iter()
            .skip((offset.unwrap_or(first) - first) as usize)
            .collect();
        Ok(
            json!({"cursor":{"generation":generation,"offset":out.seq},"lines":lines,"reset":offset.is_none()}),
        )
    }
    fn warnings(&self) -> Vec<String> {
        self.output
            .lock()
            .map(|o| {
                o.lines
                    .iter()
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
            .map(|o| json!(o.lines))
            .unwrap_or(json!([]))
    }
}
