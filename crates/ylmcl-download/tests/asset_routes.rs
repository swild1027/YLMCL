use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use ylmcl_download::{DownloadConfig, DownloadManager, DownloadOptions, DownloadSpec};
const LARGE: usize = 512 * 1024;
// Keep bulk training separate from tail behavior. A single body burst after a
// few milliseconds can coalesce with the first chunk on a loaded Windows
// runner, so the real downloader (correctly) cannot learn a bulk rate from it.
const BULK_CHUNK: usize = LARGE / 4;
struct Origin {
    url: String,
    hits: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Origin {
    fn drop(&mut self) {
        self.task.abort()
    }
}
impl Origin {
    async fn new(first_ms: u64, body_ms: u64, trickle: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        let task = tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(reply(s, first_ms, body_ms, trickle));
            }
        });
        Self { url, hits, task }
    }
}
async fn reply(mut s: TcpStream, first: u64, body: u64, trickle: bool) -> std::io::Result<()> {
    let mut reader = BufReader::new(&mut s);
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    let tail_case = line.contains("/tail ") || line.contains("/fallback ");
    let bulk_sample = line.contains("/large ");
    let decline = !trickle && line.contains("/fallback ");
    let size = if line.contains("/tiny ") { 1024 } else { LARGE };
    let mut from = 0;
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some(range) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
            from = range.split('-').next().unwrap().parse::<usize>().unwrap();
        }
    }
    tokio::time::sleep(Duration::from_millis(first)).await;
    if decline {
        s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await?;
        return Ok(());
    }
    let slow_now = trickle && tail_case && from == 0;
    let body = if trickle && !slow_now { 2 } else { body };
    let status = if from > 0 {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let range = if from > 0 {
        format!("Content-Range: bytes {from}-{}/{size}\r\n", size - 1)
    } else {
        String::new()
    };
    s.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n{range}Connection: close\r\n\r\n",
            size - from
        )
        .as_bytes(),
    )
    .await?;
    let mut left = size - from;
    let n = left.min(1024);
    s.write_all(&vec![42; n]).await?;
    left -= n;
    while left > 0 {
        tokio::time::sleep(Duration::from_millis(body)).await;
        let n = if slow_now {
            left.min(8192)
        } else if bulk_sample {
            left.min(BULK_CHUNK)
        } else {
            left
        };
        s.write_all(&vec![42; n]).await?;
        left -= n;
    }
    Ok(())
}
async fn fetch(
    m: &DownloadManager,
    dir: &std::path::Path,
    origins: &[&Origin],
    file: &str,
    size: usize,
) -> ylmcl_download::DownloadReport {
    let spec = DownloadSpec::new(
        origins.iter().map(|s| format!("{}/{file}", s.url)),
        ylmcl_storage::sha1_hex(&vec![42; size]),
        Some(size as u64),
    );
    m.download(
        &spec,
        dir.join(file),
        DownloadOptions {
            asset_objects: Some(Default::default()),
            ..Default::default()
        },
    )
    .await
    .unwrap()
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn real_transfers_choose_a_quick_start_for_tiny_objects_and_a_fast_body_for_large_ones() {
    let a = Origin::new(5, 260, false).await;
    let b = Origin::new(260, 125, false).await;
    let dir = tempfile::tempdir().unwrap();
    let m = DownloadManager::new(DownloadConfig::default()).unwrap();
    for origin in [&a, &b] {
        for _ in 0..3 {
            fetch(&m, dir.path(), &[origin], "large", LARGE).await;
        }
    }
    assert_eq!(
        fetch(&m, dir.path(), &[&b, &a], "tiny", 1024)
            .await
            .source_index,
        1
    );
    assert_eq!(
        fetch(&m, dir.path(), &[&a, &b], "large", LARGE)
            .await
            .source_index,
        1
    );
    assert_eq!(
        (
            a.hits.load(Ordering::Relaxed),
            b.hits.load(Ordering::Relaxed)
        ),
        (4, 4)
    );
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_verified_alternative_can_finish_a_trickling_tail_from_its_checkpoint() {
    let a = Origin::new(2, 350, true).await;
    let b = Origin::new(10, 125, false).await;
    let dir = tempfile::tempdir().unwrap();
    let m = DownloadManager::new(DownloadConfig::default()).unwrap();
    for _ in 0..3 {
        fetch(&m, dir.path(), &[&b], "large", LARGE).await;
    }
    let report = fetch(&m, dir.path(), &[&a, &b], "tail", LARGE).await;
    assert_eq!(report.source_index, 1);
    assert!(report.resumed_from > 0);
    assert!(report.switched_slow_tail);
    assert_eq!(report.network_bytes, LARGE as u64);
    assert_eq!(a.hits.load(Ordering::Relaxed), 1);
    assert_eq!(b.hits.load(Ordering::Relaxed), 4);
    assert_eq!(
        std::fs::read(dir.path().join("tail")).unwrap(),
        vec![42; LARGE]
    );
}

#[tokio::test]
async fn corrupt_or_non_object_donors_never_replace_a_good_download() {
    use ylmcl_download::materials::AssetObjectSources;
    let origin = Origin::new(0, 0, false).await;
    let body = vec![42; 1024];
    let sha = ylmcl_storage::sha1_hex(&body);
    let base = tempfile::tempdir().unwrap();
    let roots = [base.path().join("bad"), base.path().join("good")];
    let relative = std::path::PathBuf::from("assets/objects")
        .join(&sha[..2])
        .join(&sha);
    for (i, root) in roots.iter().enumerate() {
        let file = root.join(&relative);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, vec![if i == 0 { 41 } else { 42 }; 1024]).unwrap();
    }
    let roots_snapshot = AssetObjectSources::from_game_dirs(roots.clone());
    let options = DownloadOptions {
        asset_objects: Some(roots_snapshot),
        ..Default::default()
    };
    let spec = DownloadSpec::new([format!("{}/tiny", origin.url)], sha, Some(1024));
    let m = DownloadManager::new(Default::default()).unwrap();
    let result = m
        .download(&spec, base.path().join("borrowed"), options.clone())
        .await
        .unwrap();
    assert_eq!(result.network_bytes, 0);
    assert_eq!(origin.hits.load(Ordering::Relaxed), 0);
    assert_eq!(std::fs::read(base.path().join("borrowed")).unwrap(), body);
    assert_eq!(
        std::fs::read(roots[0].join(&relative)).unwrap(),
        vec![41; 1024]
    );
    // Ordinary file downloads do not inspect a game directory.
    let ordinary = m
        .download(&spec, base.path().join("ordinary"), Default::default())
        .await
        .unwrap();
    assert_eq!(ordinary.network_bytes, 1024);
    std::fs::remove_file(roots[1].join(relative)).unwrap();
    let fallback = m
        .download(&spec, base.path().join("fallback"), options)
        .await
        .unwrap();
    assert_eq!(fallback.network_bytes, 1024);
    assert_eq!(origin.hits.load(Ordering::Relaxed), 2);
}

#[cfg(any(unix, windows))]
#[tokio::test]
async fn a_redirected_hash_prefix_cannot_borrow_from_outside_the_registered_store() {
    let dir = tempfile::tempdir().unwrap();
    let game = dir.path().join("game");
    let objects = game.join("assets/objects");
    let outside = dir.path().join("not-registered");
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::create_dir(&outside).unwrap();
    let content = vec![42; 1024];
    let sha = ylmcl_storage::sha1_hex(&content);
    std::fs::write(outside.join(&sha), &content).unwrap();
    let prefix = objects.join(&sha[..2]);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &prefix).unwrap();
    #[cfg(windows)]
    {
        let cmd=std::process::Command::new("powershell.exe")
            .args(["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path $env:YLMCL_TEST_LINK -Target $env:YLMCL_TEST_TARGET | Out-Null"])
            .env("YLMCL_TEST_LINK",&prefix).env("YLMCL_TEST_TARGET",&outside).output().unwrap();
        assert!(
            cmd.status.success(),
            "junction fixture: {}",
            String::from_utf8_lossy(&cmd.stderr)
        );
    }
    let origin = Origin::new(0, 0, false).await;
    let opt = DownloadOptions {
        asset_objects: Some(ylmcl_download::materials::AssetObjectSources::from_game_dirs([game])),
        ..Default::default()
    };
    let spec = DownloadSpec::new([format!("{}/tiny", origin.url)], sha, Some(1024));
    let r = DownloadManager::new(Default::default())
        .unwrap()
        .download(&spec, dir.path().join("new"), opt)
        .await
        .unwrap();
    assert_eq!(r.network_bytes, 1024);
    assert_eq!(origin.hits.load(Ordering::Relaxed), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_missing_alternate_can_return_to_the_original_checkpoint_once() {
    let a = Origin::new(1, 350, true).await;
    let b = Origin::new(20, 125, false).await;
    let dir = tempfile::tempdir().unwrap();
    let m = DownloadManager::new(Default::default()).unwrap();
    for _ in 0..3 {
        fetch(&m, dir.path(), &[&b], "large", LARGE).await;
    }
    let r = fetch(&m, dir.path(), &[&a, &b], "fallback", LARGE).await;
    assert!(r.switched_slow_tail);
    assert_eq!(r.attempts, 3);
    assert_eq!(r.source_index, 0);
    assert!(r.resumed_from > 0);
    assert_eq!(r.network_bytes, LARGE as u64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "controlled slow-origin wall-clock comparison, not a public network benchmark"]
async fn compare_a_suddenly_slow_last_asset() {
    for specialized in [false, true] {
        let a = Origin::new(1, 350, true).await;
        let b = Origin::new(80, 25, false).await;
        let dir = tempfile::tempdir().unwrap();
        let m = DownloadManager::new(Default::default()).unwrap();
        for origin in [&a, &b] {
            for _ in 0..3 {
                fetch(&m, dir.path(), &[origin], "large", LARGE).await;
            }
        }
        let spec = DownloadSpec::new(
            [format!("{}/tail", a.url), format!("{}/tail", b.url)],
            ylmcl_storage::sha1_hex(&vec![42; LARGE]),
            Some(LARGE as u64),
        );
        let start = std::time::Instant::now();
        let r = m
            .download(
                &spec,
                dir.path().join("tail"),
                DownloadOptions {
                    asset_objects: specialized.then(Default::default),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(r.switched_slow_tail, specialized);
        assert_eq!(r.network_bytes, LARGE as u64);
        println!(
            "specialized={specialized} elapsed_ms={} transferred={} resumed_from={}",
            start.elapsed().as_millis(),
            r.network_bytes,
            r.resumed_from
        );
    }
}
