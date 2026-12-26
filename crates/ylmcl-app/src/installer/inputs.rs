//! Prepare independent, authenticated installer inputs with the task's existing
//! transport, cancellation hierarchy, cache lock, rate cap and source policy.
use super::*;
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::collections::HashSet;
use tokio::sync::Semaphore;

struct Input<'a> {
    target: PathBuf,
    hash: &'a str,
    size: Option<u64>,
    origin: Origin<'a>,
    client: bool,
}
enum Origin<'a> {
    Remote(&'a str),
    Embedded(&'a str),
}
impl InstallerAcquisition<'_> {
    async fn get_input(
        &self,
        input: &Input<'_>,
        material: &InstallerMaterial,
        embedded: &Semaphore,
        stop: &CancelToken,
        meter: Option<&crate::job::Job>,
    ) -> Result<(), CommandError> {
        if !stop.ready().await {
            return Err(cancellation_error("before loading installer inputs"));
        }
        match input.origin {
            Origin::Remote(url) => {
                let Some(meter) = meter.filter(|_| input.client) else {
                    return self
                        .ensure_downloaded(url, input.hash, input.size, &input.target, stop, None)
                        .await;
                };
                // The base jar may be the long pole on a slow host. Observe
                // this file only; aggregate network bytes include other work.
                let (tx, mut progress) = ylmcl_download::download_progress_channel();
                let fetch = self.ensure_downloaded(
                    url,
                    input.hash,
                    input.size,
                    &input.target,
                    stop,
                    Some(tx),
                );
                tokio::pin!(fetch);
                loop {
                    tokio::select! {
                        biased;
                        result=&mut fetch=>break result,
                        Some(p)=progress.recv()=>meter.byte_progress("installer_client",p.downloaded,p.total.or(input.size)),
                    }
                }
            }
            Origin::Embedded(relative) => {
                // Never hold several expanded embedded libraries in memory.
                let _guard = embedded
                    .acquire()
                    .await
                    .expect("input semaphore lives with the batch");
                if !stop.ready().await {
                    return Err(cancellation_error("before unpacking installer inputs"));
                }
                let bytes = ylmcl_orchestrator::zip::read_zip_entry(
                    &material.bytes,
                    &format!("maven/{relative}"),
                    128 * 1024 * 1024,
                )
                .map_err(|e| {
                    CommandError::new(
                        ErrorCode::InstallFailed,
                        format!("cannot read embedded installer library {relative}: {e}"),
                    )
                })?;
                if !ylmcl_storage::sha1_hex(&bytes).eq_ignore_ascii_case(input.hash)
                    || input.size.is_some_and(|size| size != bytes.len() as u64)
                {
                    return Err(CommandError::new(
                        ErrorCode::InstallFailed,
                        format!(
                            "embedded installer library {relative} failed integrity verification"
                        ),
                    ));
                }
                if let Some(parent) = input.target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))?;
                }
                ylmcl_storage::write_atomic(&input.target, &bytes)
                    .await
                    .map_err(|e| CommandError::new(ErrorCode::InstallFailed, e.to_string()))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn prepare_inputs(
        &self,
        material: &InstallerMaterial,
        tools: &[ToolLibrary],
        libraries: &Path,
        client: Option<&(String, String, Option<u64>)>,
        base_jar: &Path,
        cancel: &CancelToken,
        progress: Option<&crate::job::Job>,
    ) -> Result<(), CommandError> {
        let mut inputs = Vec::with_capacity(tools.len() + 1);
        if let Some((url, hash, size)) = client {
            // First in line even when the user's window is one. The client
            // is often larger than all the Maven tools taken together.
            inputs.push(Input {
                origin: Origin::Remote(url),
                target: base_jar.to_owned(),
                hash,
                size: *size,
                client: true,
            });
        }
        let mut seen = HashSet::new();
        let mut independent = true;
        for tool in tools {
            let path = safe_relative(&tool.path)?;
            let url = tool.url.as_deref().filter(|url| !url.is_empty());
            if client.is_none() && url.is_some() {
                continue;
            }
            let hash=tool.sha1.as_deref().ok_or_else(||{
                let path=&tool.path;
                CommandError::new(ErrorCode::InstallFailed,
                    format!("installer tool library {path} declares no SHA-1; refusing an unverified installer input"))
            })?;
            ylmcl_storage::ExpectedSha1::new(hash, tool.size)
                .map_err(|e| CommandError::invalid_argument(e.to_string()))?;
            // Preserve the old declaration order if two paths could alias.
            // The base client uses a separate root and can never alias a tool.
            independent &= path.as_os_str().to_string_lossy().is_ascii()
                && !tool.path.contains(['~', ':'])
                && path
                    .components()
                    .all(|p| !p.as_os_str().to_string_lossy().ends_with([' ', '.']))
                && seen.insert(path.as_os_str().to_ascii_lowercase());
            inputs.push(Input {
                target: libraries.join(path),
                hash,
                size: tool.size,
                origin: url
                    .map(Origin::Remote)
                    .unwrap_or_else(|| Origin::Embedded(&tool.path)),
                client: false,
            });
        }
        let total = inputs.len() - usize::from(client.is_some());
        if let Some(job) = progress {
            if let Some((_, _, size)) = client {
                job.enter_stage("installer_client");
                job.byte_progress("installer_client", 0, *size);
            }
            if total > 0 {
                job.stage_count("installer_inputs", 0, total as u64, "files")
            }
        }
        let stop = cancel.child();
        let embedded = Semaphore::new(1);
        // This caps active file work, not sockets. DownloadManager also applies
        // the task window, adaptive origin limits and the aggregate byte budget.
        let width = if independent {
            self.download.work_window().clamp(1, 16)
        } else {
            1
        };
        let mut work = FuturesUnordered::new();
        let mut queue = inputs.iter();
        let mut ready = 0;
        let mut failure = None;
        loop {
            while work.len() < width && !stop.is_cancelled() {
                let Some(input) = queue.next() else { break };
                let task = self.get_input(input, material, &embedded, &stop, progress);
                work.push(async move { (input.client, task.await) });
            }
            let Some((client, result)) = work.next().await else {
                break;
            };
            match result {
                Err(e) if failure.is_none() => {
                    // Stop admitting work, then drain every admitted sibling
                    // before the caller can remove the private staging tree.
                    failure = Some(e);
                    stop.cancel();
                }
                Ok(()) if client => {
                    if let Some(job) = progress {
                        // A verified hit and an actual network transfer are
                        // both ready, but only the latter consumed bandwidth.
                        let size = std::fs::metadata(base_jar).ok().map(|m| m.len());
                        if let Some(n) = size {
                            job.byte_progress("installer_client", n, Some(n));
                        }
                        job.finish_stage("installer_client");
                    }
                }
                Ok(()) => {
                    ready += 1;
                    if let Some(job) = progress {
                        job.stage_count("installer_inputs", ready, total as u64, "files")
                    }
                }
                Err(_) => {}
            }
        }
        if cancel.is_cancelled() {
            return Err(cancellation_error("while preparing installer inputs"));
        }
        failure.map_or(Ok(()), Err)
    }
}
