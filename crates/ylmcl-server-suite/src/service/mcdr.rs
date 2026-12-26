//! The existing registered server owns pairing, lifetime and activity.
//! A successful control request is not a readiness or stop observation.
use super::{
    field, json, read_optional, registry, stopped, with_receipt, FileLease, Op, Path, Server,
    Service, Value,
};
use crate::mcdr::{
    pairing::{self, Site},
    wire::Channel,
};

const CHANGED: &str = "MCDR 或服务器状态已变化，请刷新后重新确认。";
const CONTROLLED: &str = "此服已选择 MCDR。请通过 MCDR 开服，或先解除配对再使用独立 Java 启动。";

fn generation<'a>(req: &Value, status: &'a Value) -> Result<&'a str, String> {
    let generation = status["generation"].as_str().ok_or(CHANGED)?;
    if req["generation"] != generation {
        return Err(CHANGED.into());
    }
    Ok(generation)
}

impl Service {
    pub(crate) fn attach_mcdr(&self, hello: &Value, peer_pid: u32) -> Result<Channel, String> {
        if hello["pid"].as_u64() != Some(peer_pid.into()) {
            return Err(CHANGED.into());
        }
        let id = field(hello, "id")?;
        let root = self.routes.resolve(id)?;
        let dir = self.data.join("servers").join(id);
        let entry = self
            .servers
            .lock()
            .map_err(|e| e.to_string())?
            .entry(id.to_owned())
            .or_default()
            .clone();
        let mut server = entry.lock().map_err(|e| e.to_string())?;
        self.routes.recheck(id, &root)?;
        let _pin = registry::guard(&self.data, id, &root)?;
        if !stopped(&server.runtime.status()) {
            return Err(CHANGED.into());
        }
        Site::open(&root)?.authorize(&dir, id, field(hello, "token")?)?;
        server.mcdr.attach(peer_pid, hello["launch"].as_str())
    }

    pub(super) fn control_mcdr(
        &self,
        server: &mut Server,
        id: &str,
        root: &Path,
        dir: &Path,
        op: Op,
        req: &Value,
    ) -> Result<Value, String> {
        let _registration = FileLease::try_acquire(&dir.join("registration.lease"), true)
            .map_err(|e| e.to_string())?
            .ok_or("这台服正在解除管理")?;
        self.routes.recheck(id, root)?;
        let python = req["python"].as_str().map(Path::new);
        if op == Op::McdrReview {
            let mut info = match Site::open(root).and_then(|site| site.review(dir, id, python)) {
                Ok(info) => info,
                Err(problem) if pairing::paired(dir)? => {
                    json!({"paired":true,"conflict":problem,"root":root,"outer":root.parent()})
                }
                Err(e) => return Err(e),
            };
            if pairing::paired(dir)? {
                info["pairing"] = json!(pairing::stamp(dir)?);
                let live = server.mcdr.observe(None);
                info["live"] = live;
            }
            return Ok(info);
        }
        with_receipt(dir, req, || {
            if req["confirmed"] != true || !stopped(&server.runtime.status()) {
                return Err("请先停下直接启动的服务器，并核对 MCDR 操作。".into());
            }
            if op == Op::McdrUnpair {
                if server.mcdr.owns_environment() {
                    return Err("请先关闭由 YLMCL 打开的 MCDR。".into());
                }
                let removed = pairing::revoke(dir, id, root, field(req, "pairing")?)?;
                // The authority is gone even if the external process has
                // disappeared. A live plugin also stops reconnecting now.
                let _ = server.mcdr.send(json!({"op":"revoke"}));
                server.mcdr.invalidate();
                server.lease = None;
                return Ok(json!({"unpaired":true,"removed":removed}));
            }
            if op == Op::McdrExit {
                let live = server.mcdr.observe(None);
                if !server.mcdr.owns_environment() || live["state"] != "stopped" {
                    return Err("只能关闭由此处打开、且已确认游戏停服的 MCDR。".into());
                }
                return server
                    .mcdr
                    .send(json!({"op":"exit","generation":generation(req,&live)?}));
            }
            let site = Site::open(root)?;
            let _executable = if op == Op::McdrLaunch {
                Some(pairing::pin_python(
                    python.ok_or("请先选择 Python 环境。")?,
                )?)
            } else {
                None
            };
            let review = site.review(dir, id, python)?;
            if let Some(problem) = review["conflict"].as_str() {
                return Err(problem.into());
            }
            if field(req, "proof")? != review["proof"] {
                return Err(CHANGED.into());
            }
            if dir.join("clone.json").is_file()
                || read_optional(&dir.join("schedule.json"))?["state"] == "waiting"
            {
                return Err("测试副本请保持独立。正式服请先取消等待中的自动维护计划。".into());
            }
            if op == Op::McdrPair && review["paired"] == false {
                site.install(&self.data, dir, id)?;
                server.mcdr.invalidate();
                return Ok(json!({"paired":true}));
            }
            if review["paired"] != true {
                return Err(CHANGED.into());
            }
            let lease = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
                .map_err(|e| e.to_string())?
                .ok_or("这台服务器正在执行其他操作。")?;
            {
                let _guards = super::world_locks(root)?;
                crate::rollback::recover(root, dir)?;
            }
            match op {
                Op::McdrLaunch => server
                    .mcdr
                    .launch(python.ok_or("请先选择 Python 环境。")?, root),
                Op::McdrStart => {
                    if site.missing {
                        return Err(
                            "实际服务端目录中缺少 MCDR 指定的启动脚本。请先补齐运行文件。".into(),
                        );
                    }
                    let live = server.mcdr.observe(None);
                    if live["state"] != "stopped" {
                        return Err(CHANGED.into());
                    }
                    let accepted=server.mcdr.send(json!({"op":"start","generation":generation(req,&live)?,"commandHash":site.command_hash}))?;
                    server.lease = Some(lease);
                    Ok(accepted)
                }
                _ => Err(CHANGED.into()),
            }
        })
    }
}

impl Server {
    pub(super) fn route_mcdr(
        &mut self,
        dir: &Path,
        op: Op,
        req: &Value,
        report: &mut Value,
    ) -> Result<Option<Value>, String> {
        let reply = match op {
            Op::Start | Op::Maintain | Op::Schedule => return Err(CONTROLLED.into()),
            Op::Diagnose => json!({"status":report,"workingSetBytes":null,
                "hasBaseline":false,"messages":["当前由 MCDR 管理。请在终端查看游戏输出，在原管理器查看插件日志。"]}),
            Op::Detach => return Err("请先在 MCDR 连接中解除配对，再移出服务器。".into()),
            Op::Command => {
                let line = field(req, "line")?;
                if line.contains(['\n', '\r', '\0']) || line.len() > 4096 || line.trim().is_empty()
                {
                    return Err("请输入单条有效指令".into());
                }
                if report["state"] != "running" {
                    return Err(CHANGED.into());
                }
                let run = generation(req, report)?;
                self.mcdr
                    .send(json!({"op":"command","generation":run,"line":line}))?
            }
            Op::Stop => with_receipt(dir, req, || {
                if !matches!(report["state"].as_str(), Some("starting" | "running")) {
                    return Err(CHANGED.into());
                }
                self.mcdr
                    .send(json!({"op":"stop","generation":generation(req,report)?}))
            })?,
            Op::LogTail | Op::Logs => {
                let tail = report.get_mut("logTail").ok_or("尚未连接 MCDR 控制台。")?;
                if op == Op::Logs {
                    tail["lines"].take()
                } else {
                    tail.take()
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(reply))
    }
}
