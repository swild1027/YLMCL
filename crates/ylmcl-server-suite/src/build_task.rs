use std::{
    future::Future,
    path::Path,
    time::{Duration, Instant},
};
use ylmcl_download::{CancelToken, DownloadConfig, DownloadManager, DownloadOptions, DownloadSpec};
use ylmcl_suite_ipc::creation::{Phase, Run};

#[derive(Clone)]
pub struct Build {
    run: Option<Run>,
    manager: DownloadManager,
    control: CancelToken,
}
impl Build {
    pub fn new(run: Option<Run>, control: CancelToken) -> Result<Self, String> {
        let manager = DownloadManager::new(DownloadConfig {
            user_agent: "YLMCL-server-suite/0.2 (https://github.com/Swild1029/YLMCL)".into(),
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
        if let Some(r) = &run {
            manager.schedule_cache_gc(r.cache(), Default::default(), Default::default());
        }
        Ok(Self {
            run,
            manager,
            control,
        })
    }
    pub fn cache(&self) -> Option<std::path::PathBuf> {
        self.run.as_ref().map(Run::cache)
    }
    pub fn id(&self) -> Option<&str> {
        self.run.as_ref().map(Run::id)
    }
    pub async fn phase(&self, phase: Phase) -> Result<(), String> {
        if let Some(run) = &self.run {
            run.enter(phase).await?;
        }
        Ok(())
    }
    // Only wrap read-only HTTP requests, never interrupt a directory write/installer.
    pub async fn reading<T>(
        &self,
        f: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        tokio::select! {biased; _=self.control.wait()=>Err("已停止读取来源".into()), r=f=>r}
    }
    pub async fn installer(
        &self,
        command: &mut tokio::process::Command,
    ) -> Result<std::process::ExitStatus, String> {
        self.phase(Phase::Installer).await?;
        // Never race a write-capable child against cancellation or tempdir cleanup.
        let status = tokio::time::timeout(Duration::from_secs(600), command.status())
            .await
            .map_err(|_| "加载器安装超过十分钟，请检查网络后重试")?
            .map_err(|e| e.to_string())?;
        if status.success() {
            self.phase(Phase::Extract).await?;
        }
        Ok(status)
    }
    pub fn control(&self) -> &CancelToken {
        &self.control
    }

    pub async fn fetch(
        &self,
        spec: &DownloadSpec,
        path: &Path,
        maximum: u64,
        mut options: DownloadOptions,
    ) -> Result<(), ylmcl_download::DownloadError> {
        options.max_bytes = Some(maximum);
        if let Some(run) = &self.run {
            self.manager
                .copy_cached(
                    &run.cache(),
                    spec,
                    path,
                    options,
                    Duration::from_secs(90),
                    true,
                )
                .await
        } else {
            self.manager
                .download_bounded(spec, path, options, maximum)
                .await
                .map(drop)
        }
    }

    pub async fn file(
        &self,
        spec: &DownloadSpec,
        path: &Path,
        maximum: u64,
        report: bool,
    ) -> Result<(), String> {
        let mut options = DownloadOptions {
            cancel: Some(self.control.clone()),
            ..Default::default()
        };
        let Some(run) = self.run.as_ref().filter(|_| report) else {
            return self
                .fetch(spec, path, maximum, options)
                .await
                .map_err(|error| error.to_string());
        };
        let (tx, mut rx) = ylmcl_download::download_progress_channel();
        options.progress_observer = Some(tx);
        let work = self.fetch(spec, path, maximum, options);
        tokio::pin!(work);
        let mut published = None::<Instant>;
        loop {
            tokio::select! {
                r=&mut work=>return r.map_err(|e|e.to_string()),
                Some(p)=rx.recv()=>{
                    if published.is_none_or(|at|at.elapsed()>=Duration::from_secs(1)) || p.total==Some(p.downloaded) {
                        run.progress(p.downloaded,p.total)?;published=Some(Instant::now());
                    }
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;
    use ylmcl_suite_ipc::creation::{Journal, Status};

    #[tokio::test]
    async fn a_build_observes_bytes_without_marking_a_partial_artifact_done() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let tmp = tempfile::tempdir().unwrap();
        let journal = Journal::new(tmp.path());
        let id = "0fedcba9876543210fedcba987654321";
        let (host, _host_lease, _) = journal
            .start(id, Some(serde_json::json!({})), None)
            .unwrap();
        host.enter(Phase::Handoff).await.unwrap();
        let (run, _manager_lease) = journal.attach(id, 1).unwrap();
        let build = Build::new(Some(run.clone()), CancelToken::default()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/artifact", listener.local_addr().unwrap());
        let (release, withheld) = tokio::sync::oneshot::channel();
        let origin = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nda")
                .await
                .unwrap();
            withheld.await.unwrap();
            stream.write_all(b"ta").await.unwrap();
        });
        let path = tmp.path().join("verified.bin");
        let target = path.clone();
        let task = tokio::spawn(async move {
            let spec = DownloadSpec::new([url], ylmcl_storage::sha1_hex(b"data"), Some(4));
            build.file(&spec, &target, 4, true).await
        });
        let observed = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let row = journal.list().unwrap().remove(0);
                if row.bytes.is_some() {
                    break row;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(observed.status, Status::Running);
        let (bytes, total) = observed.bytes.unwrap();
        assert!(bytes <= 2);
        assert_eq!(total, Some(4));
        assert!(!path.exists());
        release.send(()).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .is_ok());
        origin.await.unwrap();
        assert_eq!(fs::read(path).unwrap(), b"data");
        run.finish(&Ok(serde_json::Value::Null)).unwrap();
        assert_eq!(journal.list().unwrap()[0].status, Status::Done);
    }

    #[tokio::test]
    async fn stop_waits_for_installer_to_finish_its_write() {
        let dir = tempfile::tempdir().unwrap();
        let id = "1234567890abcdef1234567890abcdef";
        let j = Journal::new(dir.path());
        let (host, _lease, _) = j.start(id, Some(serde_json::json!({})), None).unwrap();
        host.enter(Phase::Handoff).await.unwrap();
        let (run, _manager) = j.attach(id, 1).unwrap();
        let monitor = run.monitor();
        let build = Build::new(Some(run.clone()), monitor.token.clone()).unwrap();
        let mut child = tokio::process::Command::new("powershell.exe");
        child.current_dir(dir.path()).creation_flags(0x08000000).kill_on_drop(true)
            .args(["-NoProfile","-NonInteractive","-Command", "[IO.File]::WriteAllText('writing','1'); while (!(Test-Path -LiteralPath 'finish')) {Start-Sleep -Milliseconds 20}; [IO.File]::WriteAllText('finished','1')"]);
        let executing = tokio::spawn(async move { build.installer(&mut child).await });
        tokio::time::timeout(Duration::from_secs(10), async {
            while !dir.path().join("writing").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(j.command(id, 1, "stop").unwrap().status, Status::Stopping);
        assert!(!executing.is_finished());
        fs::write(dir.path().join("finish"), "1").unwrap();
        let result = executing.await.unwrap();
        assert_eq!(fs::read(dir.path().join("finished")).unwrap(), b"1");
        assert!(result.is_err());
        run.finish(&result.map(|_| serde_json::Value::Null))
            .unwrap();
        assert_eq!(j.list().unwrap()[0].status, Status::Stopped);
    }
}
