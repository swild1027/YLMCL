use std::time::{Duration, Instant};
use ylmcl_download::{download_progress_channel, DownloadProgress, DownloadProgressObserver};

fn sample(downloaded: u64, total: Option<u64>) -> DownloadProgress {
    DownloadProgress { downloaded, total }
}

#[tokio::test]
async fn a_paused_observer_only_receives_the_latest_sample_even_after_sender_drop() {
    let (sender, mut receiver) = download_progress_channel();
    for completed in 0..100_000 {
        sender.publish(sample(completed, Some(100_000)));
    }
    // Retrying from scratch is a lower count, not an old value to ignore.
    sender.publish(sample(0, None));
    drop(sender);
    assert_eq!(receiver.recv().await, Some(sample(0, None)));
    assert_eq!(receiver.recv().await, None);
}

#[tokio::test]
async fn the_explicit_legacy_stream_still_delivers_every_sample() {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let observer = DownloadProgressObserver::from(sender);
    observer.publish(sample(1, Some(2)));
    observer.publish(sample(2, Some(2)));
    drop(observer);
    assert_eq!(receiver.recv().await, Some(sample(1, Some(2))));
    assert_eq!(receiver.recv().await, Some(sample(2, Some(2))));
    assert_eq!(receiver.recv().await, None);
}

#[tokio::test]
#[ignore = "controlled slow-consumer comparison; set YLMCL_PROGRESS_LAB_MODE to legacy or latest"]
async fn progress_backlog_experiment() {
    let mode = std::env::var("YLMCL_PROGRESS_LAB_MODE").unwrap();
    assert!(matches!(mode.as_str(), "legacy" | "latest"));
    let (latest, mut current) = download_progress_channel();
    let (legacy, mut stream) = tokio::sync::mpsc::unbounded_channel();
    let observer = if mode == "legacy" {
        legacy.into()
    } else {
        latest
    };
    let count = 500_000;
    let start = Instant::now();
    for downloaded in 1..=count {
        observer.publish(sample(downloaded, Some(count)));
    }
    let publish_ms = start.elapsed().as_secs_f64() * 1000.0;
    drop(observer);
    // Keep the backlog live for external Windows memory sampling.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let start = Instant::now();
    let mut drained = 0;
    let last = if mode == "legacy" {
        let mut last = None;
        while let Some(value) = stream.recv().await {
            drained += 1;
            last = Some(value);
        }
        last
    } else {
        let latest = current.recv().await;
        assert_eq!(current.recv().await, None);
        drained = usize::from(latest.is_some());
        latest
    };
    assert_eq!(last, Some(sample(count, Some(count))));
    let drain_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("progress_csv,{mode},{count},{drained},{publish_ms:.3},{drain_ms:.3}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "controlled loopback comparison through the real downloader"]
async fn loopback_progress_ablation() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use ylmcl_download::{DownloadConfig, DownloadManager, DownloadOptions, DownloadSpec};

    const SIZE: usize = 32 * 1024 * 1024;
    const ROUNDS: usize = 9;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/artifact", listener.local_addr().unwrap());
    let body: Vec<_> = (0..SIZE).map(|index| (index % 251) as u8).collect();
    let spec = DownloadSpec::new([url], ylmcl_storage::sha1_hex(&body), Some(SIZE as u64));
    let origin = tokio::spawn(async move {
        for _ in 0..ROUNDS * 2 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                header.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            stream.write_all(&body).await.unwrap();
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let manager = DownloadManager::new(DownloadConfig::default()).unwrap();
    for round in 0..ROUNDS {
        let modes = if round % 2 == 0 {
            ["legacy", "latest"]
        } else {
            ["latest", "legacy"]
        };
        for mode in modes {
            let (latest, mut current) = download_progress_channel();
            let (legacy, stream) = tokio::sync::mpsc::unbounded_channel();
            let options = if mode == "legacy" {
                DownloadOptions {
                    progress: Some(legacy),
                    ..Default::default()
                }
            } else {
                DownloadOptions {
                    progress_observer: Some(latest),
                    ..Default::default()
                }
            };
            let path = dir.path().join(format!("{round}-{mode}.bin"));
            let start = Instant::now();
            let report = tokio::time::timeout(
                Duration::from_secs(15),
                manager.download(&spec, &path, options),
            )
            .await
            .unwrap()
            .unwrap();
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(report.bytes, SIZE as u64);
            let unread = if mode == "legacy" {
                stream.len()
            } else {
                assert_eq!(
                    current.recv().await,
                    Some(sample(SIZE as u64, Some(SIZE as u64)))
                );
                assert_eq!(current.recv().await, None);
                1
            };
            println!("transfer_csv,{round},{mode},{SIZE},{elapsed:.3},{unread}");
        }
    }
    origin.await.unwrap();
}
