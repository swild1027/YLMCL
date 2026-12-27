//! Real NTFS aliases and local-only HTTP. No external files, accounts or servers.
#![cfg(all(windows, debug_assertions))]
use sha2::{Digest, Sha512};
use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::AddVersionRootRequest;
use ylmcl_storage::deployment::observe_usage;

struct Sample {
    app: AppService,
    ids: BTreeSet<String>,
    games: Vec<PathBuf>,
    sent: Arc<AtomicUsize>,
    server: tokio::task::JoinHandle<()>,
    _temp: tempfile::TempDir,
}
impl Drop for Sample {
    fn drop(&mut self) {
        self.server.abort();
    }
}
impl Sample {
    async fn new(count: usize, size: usize, mode: &'static str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("versions-root");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = AppService::new(AppConfig {
            data_dir: Some(temp.path().join("data")),
            modrinth_api_url: base.clone(),
            ..Default::default()
        })
        .unwrap();
        let mut games = vec![];
        for version in ["1.20.1", "1.21.1", "1.18.2"] {
            if version == "1.18.2" && mode != "overlap" {
                continue;
            }
            let dir = root.join("versions").join(version);
            for d in ["mods", "config", "saves/A"] {
                fs::create_dir_all(dir.join(d)).unwrap();
            }
            fs::write(dir.join(format!("{version}.json")),serde_json::to_vec(&serde_json::json!({"id":version,"type":"release","mainClass":"net.minecraft.client.main.Main","libraries":[]})).unwrap()).unwrap();
            fs::write(dir.join(format!("{version}.jar")), b"fixture").unwrap();
            fs::write(dir.join("config/a.txt"), version).unwrap();
            fs::write(dir.join("saves/A/level.dat"), version).unwrap();
            games.push(dir);
        }
        let mut records = serde_json::Map::new();
        for i in 0..count {
            let bytes = vec![i as u8; size];
            for (j, game) in games.iter().enumerate() {
                if mode == "overlap" && i == j {
                    continue;
                }
                fs::write(game.join(format!("mods/{i}.jar")), &bytes).unwrap();
            }
            let sha = ylmcl_storage::sha1_hex(&bytes);
            let mut hashes = serde_json::json!({"sha1":sha});
            if !matches!(mode, "missing" | "corrupt") {
                hashes["sha512"] = serde_json::Value::String(if mode == "bad" {
                    "0".repeat(128)
                } else {
                    hex::encode(Sha512::digest(&bytes))
                });
            }
            records.insert(sha,serde_json::json!({"files":[{"hashes":hashes,"size":size,"url":format!("{base}/{i}")}]}));
        }
        let ids = app
            .add_version_root(AddVersionRootRequest { path: root })
            .unwrap()
            .versions
            .into_iter()
            .filter_map(|e| e.instance_id)
            .collect::<BTreeSet<_>>();
        assert_eq!(ids.len(), games.len());
        let meta = Arc::new(serde_json::to_vec(&records).unwrap());
        let sent = Arc::new(AtomicUsize::new(0));
        let stats = sent.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let data = meta.clone();
                let stats = stats.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0; 8192];
                    let mut n = 0;
                    while !buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                        let len = stream.read(&mut buf[n..]).await.unwrap_or(0);
                        if len == 0 {
                            return;
                        }
                        n += len;
                    }
                    let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                    let target = request.split_ascii_whitespace().nth(1).unwrap();
                    if target == "/version_files" {
                        let _=stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).as_bytes()).await;
                        let _ = stream.write_all(&data).await;
                        return;
                    }
                    let code = target[1..].parse::<u8>().unwrap();
                    if mode == "wait" {
                        stats.fetch_add(1, Ordering::Relaxed);
                        let _ = stream.read(&mut buf).await;
                        return;
                    }
                    if request.contains("range: bytes=0-0") && mode != "full" {
                        let end = if mode == "wrong-range" {
                            size + 1
                        } else {
                            size
                        };
                        stream.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{end}\r\nContent-Length: 1\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
                        stats.fetch_add(1, Ordering::Relaxed);
                        let _ = stream.write_all(&[code]).await;
                        return;
                    }
                    let _=stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n").as_bytes()).await;
                    let code = if mode == "corrupt" {
                        code.wrapping_add(1)
                    } else {
                        code
                    };
                    for chunk in vec![code; size].chunks(16384) {
                        if size >= 524288 {
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                        if stream.write_all(chunk).await.is_err() {
                            return;
                        }
                        stats.fetch_add(chunk.len(), Ordering::Relaxed);
                    }
                });
            }
        });
        Self {
            app,
            ids,
            games,
            sent,
            server,
            _temp: temp,
        }
    }
    fn linked(&self, i: usize) -> bool {
        let state = |n: usize| observe_usage(&self.games[n].join(format!("mods/{i}.jar"))).unwrap();
        state(0).id == state(1).id
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn external_selection_uses_verified_ranges() {
    let n = std::env::var("YLMCL_LINK_SAMPLE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4);
    let size = if n > 4 { 524288 } else { 16384 };
    let s = Sample::new(n, size, "range").await;
    let start = Instant::now();
    let mut plan = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    assert_eq!(plan.count(), n);
    s.app.check_selection_sources(&mut plan).await.unwrap();
    let pre = start.elapsed();
    let start = Instant::now();
    assert_eq!(
        s.app
            .apply_sharing_selection(Arc::new(plan), (0..n).collect())
            .await
            .unwrap(),
        n
    );
    println!(
        "groups={n} scan+lookup={pre:?} apply={:?} body_bytes={}",
        start.elapsed(),
        s.sent.load(Ordering::Relaxed)
    );
    assert_eq!(s.sent.load(Ordering::Relaxed), n);
    assert!((0..n).all(|i| s.linked(i)));
    for d in &s.games {
        for p in ["saves/A/level.dat", "config/a.txt"] {
            assert_eq!(observe_usage(&d.join(p)).unwrap().links, 1)
        }
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn mismatched_sources_never_write_and_no_range_falls_back_to_full_validation() {
    for mode in ["bad", "wrong-range", "full", "missing", "corrupt"] {
        let s = Sample::new(1, 8192, mode).await;
        let mut plan = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
        s.app.check_selection_sources(&mut plan).await.unwrap();
        let applied = s
            .app
            .apply_sharing_selection(Arc::new(plan), [0].into())
            .await;
        if matches!(mode, "full" | "missing") {
            assert_eq!(applied.unwrap(), 1);
            assert!(s.linked(0));
            assert_eq!(s.sent.load(Ordering::Relaxed), 8192);
        } else {
            assert!(applied.is_err());
            assert!(!s.linked(0));
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn stop_during_network_does_not_wait_for_request_timeout_or_start_writing() {
    let s = Sample::new(1, 8192, "wait").await;
    let mut plan = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    s.app.check_selection_sources(&mut plan).await.unwrap();
    let control = ylmcl_app::SharingControl::default();
    let cancel = control.clone();
    let run = s
        .app
        .apply_sharing_controlled(Arc::new(plan), [0].into(), control);
    let (r, elapsed) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(run, async {
            while s.sent.load(Ordering::Relaxed) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let t = Instant::now();
            cancel.cancel();
            t
        })
    })
    .await
    .unwrap();
    println!("cancel after GET: {:?}", elapsed.elapsed());
    assert_eq!(r.unwrap(), 0);
    assert!(!s.linked(0));
    assert!(!s.games[0].join(".ylmcl/managed-sharing.json").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn stop_at_publication_finishes_the_current_batch_only_and_rescan_finds_the_rest() {
    let s = Sample::new(20, 8192, "range").await;
    let mut plan = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    s.app.check_selection_sources(&mut plan).await.unwrap();
    let control = ylmcl_app::SharingControl::default();
    let cancel = control.clone();
    let mut changes = control.subscribe();
    let run = s
        .app
        .apply_sharing_controlled(Arc::new(plan), (0..20).collect(), control);
    let (r, ()) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::join!(run, async {
            changes
                .wait_for(|s| matches!(s, ylmcl_app::SharingProgress::Linking { done: 0, .. }))
                .await
                .unwrap();
            cancel.cancel();
        })
    })
    .await
    .unwrap();
    assert_eq!(r.unwrap(), 16);
    assert_eq!((0..20).filter(|i| s.linked(*i)).count(), 16);
    let next = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    assert_eq!(next.count(), 4);
    assert_eq!(next.linked, 32);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn external_pair_uses_the_same_probe_and_rechecks_local_changes() {
    let s = Sample::new(1, 8192, "range").await;
    let ids: Vec<_> = s.ids.iter().collect();
    let plan = s.app.preview_in_place(ids[0], ids[1]).await.unwrap();
    let selected = plan
        .in_place_files()
        .map(|(name, _)| name.to_owned())
        .collect();
    fs::write(s.games[0].join("mods/0.jar"), vec![1; 8192]).unwrap();
    assert!(s.app.confirm_in_place(plan, selected).await.is_err());
    assert!(!s.linked(0));
    assert_eq!(s.sent.load(Ordering::Relaxed), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn overlapping_selections_in_one_pool_commit_exactly_the_selected_names() {
    let s = Sample::new(4, 8192, "overlap").await;
    let mut plan = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    assert_eq!(plan.count(), 4);
    s.app.check_selection_sources(&mut plan).await.unwrap();
    let chosen = (0..plan.count())
        .filter(|i| plan.path(*i) != "mods/1.jar")
        .collect();
    assert_eq!(
        s.app
            .apply_sharing_selection(Arc::new(plan), chosen)
            .await
            .unwrap(),
        3
    );
    for i in 0..4 {
        let files: Vec<_> = s
            .games
            .iter()
            .filter_map(|d| observe_usage(&d.join(format!("mods/{i}.jar"))).ok())
            .collect();
        if i == 1 {
            assert!(files.iter().all(|file| file.links == 1))
        } else {
            assert!(files
                .iter()
                .all(|file| file.id == files[0].id && file.links == files.len() as u64 + 1))
        }
    }
    let next = s.app.scan_sharing_selection(s.ids.clone()).unwrap();
    assert_eq!(next.count(), 1);
    assert_eq!(next.path(0), "mods/1.jar");
}
