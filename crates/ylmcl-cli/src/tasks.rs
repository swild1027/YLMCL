//! Task commands use the same durable recipes and snapshots as the desktop.
use std::path::PathBuf;
use ylmcl_contract::UrlDownloadRequest;

pub const USAGE: &str = "ylmcl-cli tasks list|show|continue|discard --data-dir <DIR> [--id <TASK>] [--json]\nylmcl-cli tasks save-url --url <HTTP(S)_URL> --directory <DIR> --data-dir <DIR> [--sha1 <DIGEST>] [--json]\nStandalone install history: --data-dir <GAME_DIR>/.ylmcl";

pub struct Args {
    pub action: String,
    pub data_dir: PathBuf,
    pub id: Option<String>,
    pub link: Option<UrlDownloadRequest>,
    pub json: bool,
}
pub fn parse(raw: &[String]) -> Result<Args, String> {
    let action = raw
        .first()
        .filter(|s| {
            matches!(
                s.as_str(),
                "list" | "show" | "continue" | "discard" | "save-url"
            )
        })
        .ok_or_else(|| USAGE.to_string())?
        .clone();
    let mut data_dir = None;
    let mut id = None;
    let mut json = false;
    let (mut url, mut directory, mut sha1) = (None, None, None);
    let mut iter = raw[1..].iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--data-dir" => {
                data_dir = Some(PathBuf::from(
                    iter.next().ok_or("missing --data-dir value")?,
                ))
            }
            "--id" => id = Some(iter.next().ok_or("missing --id value")?.clone()),
            "--url" if action == "save-url" => {
                url = Some(iter.next().ok_or("missing --url value")?.clone())
            }
            "--directory" if action == "save-url" => {
                directory = Some(PathBuf::from(
                    iter.next().ok_or("missing --directory value")?,
                ))
            }
            "--sha1" if action == "save-url" => {
                sha1 = Some(iter.next().ok_or("missing --sha1 value")?.clone())
            }
            "--json" => json = true,
            _ => return Err(format!("unknown task option: {flag}")),
        }
    }
    if matches!(action.as_str(), "show" | "continue" | "discard")
        && id.as_ref().is_none_or(|id| id.is_empty())
    {
        return Err("--id is required".into());
    }
    let link = if action == "save-url" {
        Some(UrlDownloadRequest {
            url: Some(url.ok_or("--url is required")?),
            directory: directory.ok_or("--directory is required")?,
            sha1,
        })
    } else {
        None
    };
    Ok(Args {
        action,
        data_dir: data_dir.ok_or("--data-dir is required")?,
        id,
        link,
        json,
    })
}
