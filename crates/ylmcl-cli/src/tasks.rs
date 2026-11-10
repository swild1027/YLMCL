//! Task commands use the same durable recipes and snapshots as the desktop.
use std::path::PathBuf;

pub const USAGE: &str = "ylmcl-cli tasks list|show|continue|discard --data-dir <DIR> [--id <TASK>] [--json]\nStandalone install history: --data-dir <GAME_DIR>/.ylmcl";

pub struct Args {
    pub action: String,
    pub data_dir: PathBuf,
    pub id: Option<String>,
    pub json: bool,
}
pub fn parse(raw: &[String]) -> Result<Args, String> {
    let action = raw
        .first()
        .filter(|s| matches!(s.as_str(), "list" | "show" | "continue" | "discard"))
        .ok_or_else(|| USAGE.to_string())?
        .clone();
    let mut data_dir = None;
    let mut id = None;
    let mut json = false;
    let mut iter = raw[1..].iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--data-dir" => {
                data_dir = Some(PathBuf::from(
                    iter.next().ok_or("missing --data-dir value")?,
                ))
            }
            "--id" => id = Some(iter.next().ok_or("missing --id value")?.clone()),
            "--json" => json = true,
            _ => return Err(format!("unknown task option: {flag}")),
        }
    }
    if action != "list" && id.as_ref().is_none_or(|id| id.is_empty()) {
        return Err("--id is required".into());
    }
    Ok(Args {
        action,
        data_dir: data_dir.ok_or("--data-dir is required")?,
        id,
        json,
    })
}
