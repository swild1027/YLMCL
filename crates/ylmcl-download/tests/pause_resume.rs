use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use ylmcl_download::{
    download_progress_channel, CancelToken, DownloadConfig, DownloadManager, DownloadOptions,
    DownloadSpec,
};

#[tokio::test]
async fn pause_drops_the_connection_and_resumes_its_verified_prefix_without_using_a_retry() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    let bytes = vec![6_u8; 32 * 1024];
    let body = bytes.clone();
    let resumed = Arc::new(Mutex::new(None));
    let observed = resumed.clone();
    let server = tokio::spawn(async move {
        for index in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut buffer = [0; 1024];
                let n = socket.read(&mut buffer).await.unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buffer[..n]);
                if request.windows(4).any(|x| x == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8(request).unwrap();
            let range = request.lines().find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("range: ")
                    .map(str::to_owned)
            });
            if index == 0 {
                assert!(range.is_none());
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"stable\"\r\nConnection: close\r\n\r\n",body.len()).as_bytes()).await.unwrap();
                socket.write_all(&body[..8192]).await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
                // A CDN is allowed to close an idle connection during a long pause.
            } else {
                *observed.lock().unwrap() = range;
                let start = 8192;
                socket.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nETag: \"stable\"\r\nConnection: close\r\n\r\n",body.len()-start,start,body.len()-1,body.len()).as_bytes()).await.unwrap();
                socket.write_all(&body[start..]).await.unwrap();
            }
        }
    });
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("file.jar");
    let staging = directory.path().join("private.staged");
    let token = CancelToken::default();
    let worker_token = token.clone();
    let target = destination.clone();
    let staged_target = staging.clone();
    let sha1 = ylmcl_storage::sha1_hex(&bytes);
    let (tx, mut rx) = download_progress_channel();
    let job = tokio::spawn(async move {
        DownloadManager::new(DownloadConfig {
            max_attempts: 1,
            idle_timeout: Duration::from_millis(150),
            ..Default::default()
        })
        .unwrap()
        .download_to_stage(
            &DownloadSpec::new([url], sha1, Some(32768)),
            &staged_target,
            &target,
            DownloadOptions {
                cancel: Some(worker_token),
                progress_observer: Some(tx),
                ..Default::default()
            },
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        while rx.recv().await.unwrap().downloaded < 8192 {}
    })
    .await
    .unwrap();
    assert!(!ylmcl_download::part_path(&destination).exists());
    assert!(!ylmcl_download::part_meta_path(&destination).exists());
    assert!(!destination.exists());
    token.set_paused(true);
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert!(
        !job.is_finished(),
        "pause was reported as a timeout or failed attempt"
    );
    assert_eq!(
        std::fs::metadata(directory.path().join("file.jar.part"))
            .unwrap()
            .len(),
        8192
    );
    token.set_paused(false);
    let result = tokio::time::timeout(Duration::from_secs(3), job)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(result.attempts, 1);
    assert_eq!(result.resumed_from, 8192);
    assert_eq!(resumed.lock().unwrap().as_deref(), Some("bytes=8192-"));
    assert!(!ylmcl_download::part_path(&destination).exists());
    assert!(!ylmcl_download::part_meta_path(&destination).exists());
    assert!(!destination.exists());
    assert_eq!(std::fs::read(staging).unwrap(), bytes);
    server.await.unwrap();
}
