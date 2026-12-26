//! One authenticated plug-in owns one duplex session. No unsolicited
//! commands, queued traffic, or retries after an ambiguous disconnect.
use super::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::mpsc as reply, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    sync::mpsc,
};

const LOST: &str = "与 MCDR 的连接已中断。请查看原控制台确认结果，指令不会自动重发。";
const TIMEOUT: Duration = Duration::from_secs(4);
struct Request {
    message: Value,
    answer: reply::SyncSender<Value>,
}
pub struct Link {
    pub pid: u32,
    tx: mpsc::Sender<Request>,
}
pub struct Channel(mpsc::Receiver<Request>);

#[derive(Deserialize, Serialize)]
struct Observation {
    state: String,
    generation: String,
    pid: Option<u32>,
    #[serde(skip_serializing)]
    port: Option<u16>,
    #[serde(skip_serializing)]
    version: Option<String>,
    #[serde(rename = "logTail", skip_serializing_if = "Option::is_none")]
    tail: Option<Tail>,
}
#[derive(Deserialize, Serialize)]
struct Tail {
    cursor: Cursor,
    reset: bool,
    lines: Vec<String>,
    #[serde(skip_deserializing)]
    channels: Vec<&'static str>,
}
#[derive(Deserialize, Serialize)]
struct Cursor {
    generation: String,
    offset: u64,
}

impl Link {
    pub fn new(pid: u32) -> (Self, Channel) {
        let (tx, rx) = mpsc::channel(1);
        (Self { pid, tx }, Channel(rx))
    }
    pub fn connected(&self) -> bool {
        !self.tx.is_closed()
    }
    // Called under the existing per-server lock on a blocking worker.
    // The I/O loop does not need that lock to return a response.
    fn request(&self, message: Value) -> Result<Value> {
        let (answer, rx) = reply::sync_channel(1);
        self.tx
            .try_send(Request { message, answer })
            .map_err(|_| LOST)?;
        let v = rx
            .recv_timeout(TIMEOUT + Duration::from_millis(200))
            .map_err(|_| LOST)?;
        match v.get("error").and_then(Value::as_str) {
            Some("changed") => Err("服务器已重新启动或切换。请刷新状态再操作。".into()),
            Some("config") => Err("运行中的 MCDR 与刚核对的启动配置不同，请核对原管理器。".into()),
            Some(_) => Err("MCDR 没有确认这次操作，请检查原控制台。".into()),
            None => Ok(v),
        }
    }
    pub fn observe(&self, cursor: Option<&Value>) -> Result<Value> {
        let mut msg = json!({"op":"observe"});
        if let Some(c) = cursor {
            msg["cursor"] = c.clone();
        }
        let mut row: Observation = serde_json::from_value(self.request(msg)?).map_err(|_| LOST)?;
        if !matches!(
            row.state.as_str(),
            "stopped" | "starting" | "running" | "stopping"
        ) || (row.state == "stopped" && row.pid.is_some())
            || row.generation.len() != 32
            || !row.generation.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(LOST.into());
        }
        if let Some(tail) = row.tail.as_mut() {
            if tail.cursor.generation != row.generation
                || tail.lines.len() > 160
                || tail.lines.len() as u64 > tail.cursor.offset
                || tail.lines.iter().any(|s| s.len() > 4096)
            {
                return Err(LOST.into());
            }
            tail.channels = tail
                .lines
                .iter()
                .map(|l| crate::runtime::classify(l))
                .collect();
        }
        let mut result = serde_json::to_value(&row).map_err(|_| LOST)?;
        if row.state == "running" {
            if let Some(version) = row
                .version
                .filter(|s| !s.is_empty() && s.len() <= 96 && !s.chars().any(char::is_control))
            {
                result["runIdentity"] = json!({"kind":"MCDR","version":version});
            }
            // The game handler observed this port. The join request still
            // has to match this generation and verify the Windows listener.
            if let Some(port) = row.port.filter(|&p| p != 0 && row.pid.is_some()) {
                result["localPort"] = json!(port);
            }
        }
        Ok(result)
    }
    pub fn send(&self, message: Value) -> Result<Value> {
        let answer = self.request(message)?;
        if answer["accepted"] != true {
            return Err(LOST.into());
        }
        Ok(json!({"accepted":true}))
    }
}

impl Channel {
    pub async fn serve(self, reader: impl AsyncRead + Unpin, mut writer: impl AsyncWrite + Unpin) {
        let mut rx = self.0;
        let mut input = BufReader::new(reader);
        loop {
            let call = tokio::select! {
                // A plug-in may only reply to a request. A broken pipe must
                // also free the slot while the operator UI is not observing.
                _ = input.fill_buf()=>return,
                next=rx.recv()=>match next {Some(c)=>c,None=>return},
            };
            let transfer = async {
                let mut frame = serde_json::to_vec(&call.message).ok()?;
                frame.push(b'\n');
                if frame.len() > 32768 {
                    return None;
                }
                writer.write_all(&frame).await.ok()?;
                let mut line = Vec::new();
                (&mut input)
                    .take(1024 * 1024 + 1)
                    .read_until(b'\n', &mut line)
                    .await
                    .ok()?;
                if line.len() > 1024 * 1024 || !line.ends_with(b"\n") {
                    return None;
                }
                serde_json::from_slice::<Value>(&line).ok()
            };
            let Ok(Some(response)) = tokio::time::timeout(TIMEOUT, transfer).await else {
                return;
            };
            if call.answer.send(response).is_err() {
                return;
            }
        }
    }
}
