//! Windows-local MCDR sessions. Minecraft is always MCDR's child. The
//! optional Python process is distinct from an already-running external one.
pub(crate) mod pairing;
pub(crate) mod wire;

use serde_json::{json, Value};
use std::{
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
};
use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

type Result<T> = std::result::Result<T, String>;

#[derive(Default)]
pub struct Connection {
    paired: Option<bool>,
    link: Option<wire::Link>,
    owner: Option<Child>,
    launch: Option<String>,
    plugin_pid: Option<u32>,
    last_exit: Option<String>,
}
impl Connection {
    pub fn paired(&mut self, dir: &Path) -> Result<bool> {
        if let Some(v) = self.paired {
            return Ok(v);
        }
        let v = pairing::paired(dir)?;
        self.paired = Some(v);
        Ok(v)
    }
    pub fn invalidate(&mut self) {
        self.paired = None;
        self.link = None;
        self.last_exit = None;
    }
    pub fn owns_environment(&mut self) -> bool {
        if let Some(child) = self.owner.as_mut() {
            if let Ok(Some(exit)) = child.try_wait() {
                self.last_exit = (!exit.success()).then(|| {
                    format!("MCDR 已退出（{exit}）。请检查所选 Python 环境和 MCDR 日志。")
                });
                self.owner = None;
                self.launch = None;
                self.plugin_pid = None;
            }
        }
        self.owner.is_some()
    }
    fn channel(&self) -> Option<&wire::Link> {
        self.link.as_ref().filter(|s| s.connected())
    }
    pub fn attach(&mut self, pid: u32, launch: Option<&str>) -> Result<wire::Channel> {
        self.owns_environment();
        // Windows virtual environments can use a python.exe redirector.
        // Bind the final plugin process using a single-use launch token.
        if self.channel().is_some()
            || (self.owner.is_some()
                && self.plugin_pid != Some(pid)
                && self.launch.as_deref().is_none_or(|t| Some(t) != launch))
        {
            return Err("已有另一个 MCDR 连接。".into());
        }
        if self.owner.is_some() {
            self.plugin_pid = Some(pid);
            self.launch = None;
        }
        let (link, rx) = wire::Link::new(pid);
        self.link = Some(link);
        self.paired = Some(true);
        self.last_exit = None;
        Ok(rx)
    }
    pub fn observe(&mut self, cursor: Option<&Value>) -> Value {
        let owned = self.owns_environment();
        let link = self.channel();
        let mut s = match link.map(|l| l.observe(cursor)) {
            Some(Ok(report)) => report,
            Some(Err(e)) => json!({"state":"disconnected","message":e}),
            None => json!({"state":"disconnected","message":self.last_exit}),
        };
        s["mcdr"] = json!({"owned":owned,"connected":s["state"]!="disconnected",
            "pid":link.map(|l|l.pid).or_else(||self.owner.as_ref().map(Child::id)),
            "message":s.get("message")});
        s
    }
    pub fn send(&self, message: Value) -> Result<Value> {
        self.channel()
            .ok_or("尚未连接 MCDR，请确认原管理器已加载连接插件。")?
            .send(message)
    }

    pub fn launch(&mut self, python: &Path, root: &Path) -> Result<Value> {
        if self.owns_environment() || self.channel().is_some() {
            return Err("已有 MCDR 进程或连接，未再次启动。".into());
        }
        // An interactive console remains available even if a third-party
        // plug-in prevents the bridge from loading. Never run a wrapper batch
        // file or an arbitrary command passed by the caller.
        let mut token = [0u8; 32];
        getrandom::fill(&mut token).map_err(|e| e.to_string())?;
        let launch = hex::encode(token);
        let child = Command::new(python)
            .env("YLMCL_MCDR_LAUNCH", &launch)
            .args([
                "-I",
                "-X",
                "utf8",
                "-m",
                "mcdreforged",
                "start",
                "--no-server-start",
            ])
            .current_dir(root.parent().ok_or("缺少 MCDR 工作区")?)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .map_err(|e| format!("无法打开 MCDR：{e}"))?;
        let pid = child.id();
        self.owner = Some(child);
        self.launch = Some(launch);
        self.last_exit = None;
        Ok(json!({"environmentStarted":true,"pid":pid}))
    }
}
