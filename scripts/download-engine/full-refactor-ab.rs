#![allow(dead_code,unused_imports)]
use std::{collections::HashMap,path::{Path,PathBuf},sync::{Arc,Mutex,atomic::{AtomicUsize,AtomicU64,Ordering}},time::{Duration,Instant}};
use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::TcpListener,task::JoinHandle};
use ylmcl_core::*;
use ylmcl_download::{DownloadConfig,DownloadManager};
use ylmcl_orchestrator::{InstallInput,InstallOptions,InstallOrchestrator,OrchestratorConfig,HttpSidecarResolver};
use ylmcl_storage::sha1_hex;
fn planned(
    role: FileRole,
    root: TargetRoot,
    relative: &str,
    url: &str,
    bytes: &[u8],
) -> PlannedFile {
    planned_with_sources(role, root, relative, &[url], bytes)
}
fn planned_with_sources(
    role: FileRole,
    root: TargetRoot,
    relative: &str,
    urls: &[&str],
    bytes: &[u8],
) -> PlannedFile {
    PlannedFile {
        role,
        target: InstallTarget::new(root, relative).unwrap(),
        sources: urls
            .iter()
            .map(|url| DownloadSource {
                url: (*url).to_string(),
            })
            .collect(),
        checksum: ChecksumRef::Sha1 {
            hex: sha1_hex(bytes),
        },
        size: Some(bytes.len() as u64),
    }
}
fn instance() -> InstanceDocument {
    InstanceDocument {
        relative: SafeRelativePath::parse("versions/test/test.json").unwrap(),
        json: serde_json::json!({"id": "test", "mainClass": "net.minecraft.client.main.Main"}),
    }
}
fn layout(root: &Path, home: &Path) -> PlanLayout {
    PlanLayout {
        game_dir: root.to_path_buf(),
        root_game_dir: root.to_path_buf(),
        instance_dir: root.join("versions/test"),
        libraries_dir: root.join("libraries"),
        assets_dir: root.join("assets"),
        cache_dir: home.join("cache"),
        natives_dir: home.join("cache/natives/test"),
    }
}
fn base_plan(root: &Path, home: &Path, client: PlannedFile) -> InstallPlan {
    InstallPlan {
        identity: PlanIdentity {
            id: "test".to_string(),
            folder: "test".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            version_type: "release".to_string(),
            jar_id: "test".to_string(),
            assets_index: String::new(),
            loader: LoaderKind::Standard,
        },
        java: JavaRequirement { major: 17 },
        layout: layout(root, home),
        client,
        libraries: Vec::new(),
        natives: Vec::new(),
        asset_index: None,
        assets: AssetPlan {
            layout: AssetLayout::Objects,
            objects: Vec::new(),
        },
        logging: None,
        classpath: Vec::new(),
        jvm_args: Vec::new(),
        game_args: Vec::new(),
        warnings: Vec::new(),
    }
}
use std::net::SocketAddr;
use tokio::{io::{AsyncBufReadExt,BufReader},net::TcpStream};
async fn scenario(kind: &str) {
    let dir=tempfile::tempdir().unwrap(); let root=dir.path().join("game"); let home=dir.path().join("home");
    std::fs::create_dir_all(&root).unwrap();std::fs::create_dir_all(&home).unwrap();
    let n=match kind {"sidecars"=>17,"inventory"=>1028,_=>512};
    let bodies:Vec<Vec<u8>>=(0..n).map(|i| payload(i,if kind=="inventory" {if i>=1024 {4*1024*1024} else {[4096,16384,65536][i%3]}} else {8192})).collect();
    let mut served=Vec::new();
    for (i,body) in bodies.iter().enumerate() {
        served.push((format!("/f/{i}"),body.clone(),if kind=="cold" {Duration::from_millis(150)} else {Duration::ZERO},false));
        if kind=="sidecars" && i>0 {served.push((format!("/sc/{i}"),sha1_hex(body).into_bytes(),Duration::from_millis(150),true));}
    }
    let srv=Srv::start(served).await.unwrap();
    let mut plan=base_plan(&root,&home,planned(FileRole::ClientJar,TargetRoot::GameDir,"client.jar",&srv.url("/f/0"),&bodies[0]));
    let mut targets=vec![root.join("client.jar")];
    for i in 1..n {
        let mut entry=planned(FileRole::Library,TargetRoot::LibrariesDir,&format!("lib-{i}.jar"),&srv.url(&format!("/f/{i}")),&bodies[i]);
        if kind=="sidecars" {entry.checksum=ChecksumRef::MavenSidecarSha1{sidecar_url:srv.url(&format!("/sc/{i}"))};}
        plan.libraries.push(entry);targets.push(root.join(format!("libraries/lib-{i}.jar")));
    }
    if kind=="inventory" {for (target,body) in targets.iter().zip(&bodies){std::fs::create_dir_all(target.parent().unwrap()).unwrap();std::fs::write(target,body).unwrap();}}
    let config=DownloadConfig{concurrency:128,max_attempts:1,..Default::default()};
    let manager=DownloadManager::new(config.clone()).unwrap();
    let orchestrator=InstallOrchestrator::new(manager.clone(),Arc::new(HttpSidecarResolver::new(Duration::from_secs(30)).unwrap()),OrchestratorConfig{download:config,verify_existing:kind=="inventory",max_concurrency:128,..Default::default()});
    let started=Instant::now();
    let outcome=orchestrator.install(InstallInput{plan,instance:instance()},InstallOptions::default()).await.unwrap();
    let elapsed_ms=started.elapsed().as_secs_f64()*1000.;
    assert_eq!(srv.inner.misses.load(Ordering::Relaxed),0);
    let c=srv.counts();assert_eq!(c.sidecars,if kind=="sidecars" {16}else{0});let expected_bytes:usize=bodies.iter().map(Vec::len).sum();
    assert!(outcome.marker.is_file());
    assert!(ylmcl_storage::install::transaction_dirs(&root.join(".ylmcl")).is_empty());
    for (target,body) in targets.iter().zip(&bodies){assert_eq!(&std::fs::read(target).unwrap(),body);}
    assert_eq!(manager.available_permits(),128);
    let (installed,skipped,requests,wire)=if kind=="inventory" {(0,n,0,0)}else {(n,0,n+if kind=="sidecars" {16}else{0},expected_bytes+if kind=="sidecars" {640}else{0})};
    assert_eq!(outcome.files_installed,installed);assert_eq!(outcome.files_skipped,skipped);
    assert_eq!(c.files,requests as u64);assert_eq!(c.bytes,wire as u64);
    println!("{}",serde_json::json!({"scenario":kind,"elapsed_ms":elapsed_ms,"files":n,"payload_bytes":expected_bytes,"requests":c.files,"sidecar_requests":c.sidecars,"wire_bytes":c.bytes,"peak":c.peak,"installed":installed,"skipped":skipped,"content_verified":true,"commit_verified":true}));
}
#[tokio::main(flavor="multi_thread",worker_threads=4)]
async fn main(){scenario(&std::env::args().nth(1).unwrap()).await;}
// ---------------- deterministic payload ----------------
fn payload(seed: usize, len: usize) -> Vec<u8> {
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        x ^= x << 13; x ^= x >> 7; x ^= x << 17;
        out.push((x >> 24) as u8);
    }
    out
}

// ---------------- minimal HTTP/1.1 server ----------------
struct Res { body: Arc<Vec<u8>>, delay: Duration, sidecar: bool }

struct Inner {
    files: HashMap<String, Res>,
    requests: AtomicU64,
    misses: AtomicU64,
    sidecars: AtomicU64,
    bytes_out: AtomicU64,
    active: AtomicU64,
    peak: AtomicU64,
}

struct Srv { inner: Arc<Inner>, addr: SocketAddr }

#[derive(Clone, Copy, Debug)]
struct Counts { files: u64, sidecars: u64, bytes: u64, peak: u64 }

impl Srv {
    async fn start(files: Vec<(String, Vec<u8>, Duration, bool)>) -> std::io::Result<Self> {
        let mut map = HashMap::new();
        for (p, b, d, s) in files {
            map.insert(p, Res { body: Arc::new(b), delay: d, sidecar: s });
        }
        let inner = Arc::new(Inner {
            files: map,
            requests: AtomicU64::new(0),
            misses: AtomicU64::new(0),
            sidecars: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            active: AtomicU64::new(0),
            peak: AtomicU64::new(0),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let inner2 = Arc::clone(&inner);
        tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = listener.accept().await else { break };
                let inner = Arc::clone(&inner2);
                tokio::spawn(async move { handle_conn(sock, inner).await; });
            }
        });
        Ok(Self { inner, addr })
    }
    fn url(&self, path: &str) -> String { format!("http://{}{}", self.addr, path) }
    fn counts(&self) -> Counts {
        Counts {
            files: self.inner.requests.load(Ordering::Relaxed),
            sidecars: self.inner.sidecars.load(Ordering::Relaxed),
            bytes: self.inner.bytes_out.load(Ordering::Relaxed),
            peak: self.inner.peak.load(Ordering::Relaxed),
        }
    }
}

async fn handle_conn(sock: TcpStream, inner: Arc<Inner>) {
    let mut reader = BufReader::new(sock);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line).await { Ok(0) => return, Ok(_) => {}, Err(_) => return }
        if line.trim().is_empty() { continue; }
        let mut parts = line.split_whitespace();
        let _method = parts.next();
        let Some(raw_path) = parts.next() else { return };
        let key = raw_path.split('?').next().unwrap_or(raw_path).to_string();
        loop {
            line.clear();
            match reader.read_line(&mut line).await { Ok(0) => return, Ok(_) => {}, Err(_) => return }
            if line == "\r\n" || line == "\n" || line.is_empty() { break; }
        }
        let Some(res) = inner.files.get(&key) else {
            inner.misses.fetch_add(1, Ordering::Relaxed);
            let _ = reader.get_mut()
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n")
                .await;
            continue;
        };
        inner.requests.fetch_add(1, Ordering::Relaxed);
        if res.sidecar { inner.sidecars.fetch_add(1, Ordering::Relaxed); }
        let now = inner.active.fetch_add(1, Ordering::Relaxed) + 1;
        inner.peak.fetch_max(now, Ordering::Relaxed);
        if !res.delay.is_zero() { tokio::time::sleep(res.delay).await; }
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: keep-alive\r\n\r\n",
            res.body.len()
        );
        let s = reader.get_mut();
        let ok = s.write_all(head.as_bytes()).await.is_ok()
            && s.write_all(&res.body).await.is_ok();
        let _ = s.flush().await;
        if ok { inner.bytes_out.fetch_add(res.body.len() as u64, Ordering::Relaxed); }
        inner.active.fetch_sub(1, Ordering::Relaxed);
        if !ok { return; }
    }
}
