//! Local release diagnostics, not a second production download engine.
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use sha1::{Digest, Sha1};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufWriter};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use ylmcl_storage::atomic::{atomic_replace, AtomicFile};
use ylmcl_storage::{hash_file, sha1_hex, HashAlgorithm, Integrity};

const BYTES: usize = 8 * 1024 * 1024;
const CHUNK: usize = 128 * 1024;
const TICK: Duration = Duration::from_millis(5);
const ROUNDS: usize = 20;
const TAG: &str = "\"audit-v1\"";

async fn serve(
    mut socket: TcpStream,
    bytes: &[u8],
    shared: &Mutex<tokio::time::Instant>,
) -> std::io::Result<()> {
    let mut request = Vec::new();
    let mut read = [0; 1024];
    while !request.ends_with(b"\r\n\r\n") {
        let n = socket.read(&mut read).await?;
        if n == 0 {
            return Ok(());
        }
        request.extend_from_slice(&read[..n]);
        assert!(request.len() < 8192);
    }
    let request = std::str::from_utf8(&request).unwrap();
    let mut lines = request.lines();
    let path = lines
        .next()
        .unwrap()
        .split_ascii_whitespace()
        .nth(1)
        .unwrap();
    let range = lines.find_map(|line| {
        let (name, value) = line.split_once(':')?;
        let bounds = value.trim().strip_prefix("bytes=")?;
        name.eq_ignore_ascii_case("range").then_some(bounds)
    });
    let (start, end, status, range_header) = if let Some(bounds) = range {
        let (start, end) = bounds.split_once('-').unwrap();
        let start: usize = start.parse().unwrap();
        let end: usize = end.parse().unwrap();
        assert!(start <= end && end < bytes.len());
        (
            start,
            end,
            "206 Partial Content",
            format!("Content-Range: bytes {start}-{end}/{}\r\n", bytes.len()),
        )
    } else {
        (0, bytes.len() - 1, "200 OK", String::new())
    };
    socket
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nETag: {TAG}\r\n{range_header}Connection: close\r\n\r\n",
                end - start + 1
            )
            .as_bytes(),
        )
        .await?;
    let mut flow_next = tokio::time::Instant::now();
    for chunk in bytes[start..=end].chunks(CHUNK) {
        match path {
            "/per-stream" => {
                flow_next += TICK;
                tokio::time::sleep_until(flow_next).await;
            }
            "/shared" => {
                let deadline = {
                    let mut next = shared.lock().unwrap();
                    *next += TICK;
                    *next
                };
                tokio::time::sleep_until(deadline).await;
            }
            "/unpaced" => {}
            _ => unreachable!(),
        }
        socket.write_all(chunk).await?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Arm {
    name: &'static str,
    parts: usize,
    buffer: usize,
    incremental: bool,
}

async fn pull(
    client: &reqwest::Client,
    url: &str,
    bounds: Option<(usize, usize)>,
    path: &Path,
    arm: Arm,
    budget: &Semaphore,
) -> (usize, f64, Option<String>) {
    let permit = budget.acquire().await.unwrap();
    let mut request = client.get(url);
    let len = if let Some((start, end)) = bounds {
        request = request
            .header(RANGE, format!("bytes={start}-{end}"))
            .header(IF_RANGE, TAG);
        end - start + 1
    } else {
        BYTES
    };
    let mut response = request.send().await.unwrap();
    assert_eq!(response.headers()[ETAG], TAG);
    assert_eq!(response.headers()[CONTENT_LENGTH], len.to_string());
    if let Some((start, end)) = bounds {
        assert_eq!(response.status(), 206);
        assert_eq!(
            response.headers()[CONTENT_RANGE],
            format!("bytes {start}-{end}/{BYTES}")
        );
    } else {
        assert_eq!(response.status(), 200);
    }
    let mut file = BufWriter::with_capacity(arm.buffer, File::create(path).await.unwrap());
    let mut sha = arm.incremental.then(Sha1::new);
    let mut received = 0;
    let mut synced = 0;
    while let Some(chunk) = response.chunk().await.unwrap() {
        assert!(received + chunk.len() <= len);
        file.write_all(&chunk).await.unwrap();
        if let Some(sha) = &mut sha {
            sha.update(&chunk);
        }
        received += chunk.len();
        if synced == 0 || received - synced >= 4 * 1024 * 1024 {
            file.flush().await.unwrap();
            file.get_ref().sync_data().await.unwrap();
            synced = received;
        }
    }
    assert_eq!(received, len);
    drop(response);
    drop(permit);
    let sync = Instant::now();
    file.flush().await.unwrap();
    file.get_ref().sync_all().await.unwrap();
    (
        received,
        sync.elapsed().as_secs_f64() * 1000.0,
        sha.map(|sha| hex::encode(sha.finalize())),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "local HTTP, staging and hashing benchmark; run alone in release mode"]
async fn audit_body_io_and_limited_ranges() {
    let body = Arc::new((0..BYTES).map(|i| (i % 251) as u8).collect::<Vec<_>>());
    let expected = sha1_hex(&body);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared = Arc::new(Mutex::new(tokio::time::Instant::now()));
    let server_body = Arc::clone(&body);
    let server_schedule = Arc::clone(&shared);
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let body = Arc::clone(&server_body);
            let shared = Arc::clone(&server_schedule);
            tokio::spawn(async move { serve(socket, &body, &shared).await.unwrap() });
        }
    });
    let client = reqwest::Client::builder()
        .http1_only()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let budget = Semaphore::new(4);
    let one = Arm {
        name: "single-readback",
        parts: 1,
        buffer: 0,
        incremental: false,
    };
    let ranges = [
        one,
        Arm {
            name: "two-ranges",
            parts: 2,
            ..one
        },
        Arm {
            name: "four-ranges",
            parts: 4,
            ..one
        },
    ];
    let io = [
        one,
        Arm {
            name: "single-buffered",
            buffer: 64 * 1024,
            ..one
        },
        Arm {
            name: "single-incremental",
            incremental: true,
            ..one
        },
    ];
    let mut samples = Vec::new();
    let mut summary = Vec::new();
    for (case, profile, arms) in [
        ("body-io", "unpaced", io),
        ("ranges-fast", "unpaced", ranges),
        ("ranges-per-stream", "per-stream", ranges),
        ("ranges-shared-limit", "shared", ranges),
    ] {
        let url = format!("{base}/{profile}");
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        for round in 0..ROUNDS {
            for i in 0..arms.len() {
                let index = (i + round) % arms.len();
                let arm = arms[index];
                let dir = tempfile::tempdir().unwrap();
                let output = dir.path().join("artifact.bin");
                let paths: Vec<_> = (0..arm.parts)
                    .map(|i| dir.path().join(format!("{i}.part")))
                    .collect();
                // Every arm gets the same aggregate release schedule: the
                // Nth chunk is eligible at N*TICK regardless of connection
                // count. Starting from the previous wakeup would compound
                // OS timer jitter for the one-stream arm.
                *shared.lock().unwrap() = tokio::time::Instant::now();
                let started = Instant::now();
                let fetch = paths.iter().enumerate().map(|(i, path)| {
                    let size = BYTES / arm.parts;
                    let bounds = (arm.parts > 1).then_some((i * size, (i + 1) * size - 1));
                    pull(&client, &url, bounds, path, arm, &budget)
                });
                let downloaded = futures_util::future::join_all(fetch).await;
                let network_and_write_ms = started.elapsed().as_secs_f64() * 1000.0;
                let sync_worker_ms: f64 = downloaded.iter().map(|(_, ms, _)| ms).sum();
                let network_bytes: usize = downloaded.iter().map(|(len, _, _)| len).sum();
                assert_eq!(network_bytes, BYTES);
                if arm.parts == 1 {
                    let hash = match &downloaded[0].2 {
                        Some(hash) => hash.clone(),
                        None => {
                            hash_file(&paths[0], HashAlgorithm::Sha1)
                                .await
                                .unwrap()
                                .sha1
                        }
                    };
                    assert_eq!(hash, expected);
                    atomic_replace(&paths[0], &output).await.unwrap();
                } else {
                    let integrity = Integrity::sha1(&expected, Some(BYTES as u64)).unwrap();
                    let mut merged = AtomicFile::create(&output, integrity).await.unwrap();
                    for path in paths {
                        merged
                            .copy_from(&mut File::open(path).await.unwrap())
                            .await
                            .unwrap();
                    }
                    merged.commit().await.unwrap();
                }
                let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(std::fs::read(&output).unwrap(), *body);
                times[index].push(elapsed_ms);
                samples.push(serde_json::json!({
                    "case": case, "arm": arm.name, "round": round, "requests": arm.parts,
                    "network_bytes": network_bytes, "elapsed_ms": elapsed_ms,
                    "fetch_write_and_sync_ms": network_and_write_ms, "final_sync_worker_ms": sync_worker_ms,
                    "verify_merge_and_publish_ms": elapsed_ms - network_and_write_ms
                }));
            }
        }
        for (arm, elapsed) in arms.iter().zip(&mut times) {
            elapsed.sort_by(f64::total_cmp);
            summary.push(serde_json::json!({
                "case": case, "arm": arm.name, "runs": elapsed.len(),
                "p50_ms": elapsed[9], "p95_ms": elapsed[18]
            }));
        }
    }
    server.abort();
    let evidence = serde_json::json!({
        "fixture": "loopback HTTP/1.1; one process, fixed SHA-1, isolated same-volume outputs; prototype arms, not production manager",
        "bytes": BYTES, "chunk_bytes": CHUNK, "pacing_tick_ms": TICK.as_millis(),
        "os": std::env::consts::OS, "profile": if cfg!(debug_assertions) {"debug"} else {"release"},
        "summary": summary, "samples": samples
    });
    if let Some(path) = std::env::var_os("YLMCL_BODY_IO_EVIDENCE") {
        std::fs::write(path, serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    }
    println!("{}", serde_json::to_string(&evidence["summary"]).unwrap());
}
