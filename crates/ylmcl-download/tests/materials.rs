use std::{
    fs,
    sync::{Arc, Mutex},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ylmcl_download::{materials, DownloadConfig, DownloadRuntime, DownloadSpec};
use ylmcl_storage::sha1_hex;

#[tokio::test]
async fn installed_material_revalidates_the_requested_strong_digest_without_persisting_a_blob() {
    use ylmcl_download::DownloadOptions;
    use ylmcl_storage::{hash_bytes, FileHash, HashAlgorithm};
    let dir = tempfile::tempdir().unwrap();
    let donor = dir.path().join("installed");
    let relative = std::path::PathBuf::from("libraries/real.jar");
    fs::create_dir_all(donor.join("libraries")).unwrap();
    let bytes = b"verified bytes shared between digest protocols";
    let witness = FileHash::new("sha512", hash_bytes(bytes, HashAlgorithm::Sha512)).unwrap();
    let sha1 = FileHash::sha1(sha1_hex(bytes));
    let source = donor.join(&relative);
    fs::write(&source, bytes).unwrap();
    let config = DownloadConfig {
        max_attempts: 1,
        ..Default::default()
    };
    let mgr = DownloadRuntime::new(&config)
        .unwrap()
        .manager(config)
        .unwrap();
    let options = DownloadOptions {
        installed_artifacts: materials::InstalledArtifacts::from_receipts([(
            donor,
            vec![(witness.clone(), relative.clone()), (sha1, relative)],
        )]),
        ..Default::default()
    };
    let spec = DownloadSpec::with_checksum(
        ["http://127.0.0.1:1/offline"],
        witness,
        Some(bytes.len() as u64),
    );
    let cache = dir.path().join("cache");
    let target = dir.path().join("installed-copy.jar");
    mgr.copy_cached(
        &cache,
        &spec,
        &target,
        options.clone(),
        std::time::Duration::from_secs(1),
        false,
    )
    .await
    .unwrap();
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert!(fs::read_dir(&cache)
        .unwrap()
        .flatten()
        .all(|item| item.path().extension().is_none_or(|e| e != "blob")));
    fs::write(source, vec![0x55; bytes.len()]).unwrap();
    assert!(mgr
        .copy_cached(
            &cache,
            &spec,
            &target,
            options,
            std::time::Duration::from_secs(1),
            false
        )
        .await
        .is_err());
    assert_eq!(fs::read(target).unwrap(), bytes);
}

#[tokio::test]
async fn whole_donor_is_read_only_and_disappears_for_the_next_task_after_forget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("other");
    fs::create_dir_all(root.join("mods")).unwrap();
    let source = root.join("mods/one.jar");
    fs::write(&source, b"opaque jar bytes").unwrap();
    let catalog = dir.path().join("metadata/library.json");
    let config = DownloadConfig {
        max_attempts: 1,
        ..Default::default()
    };
    let runtime = DownloadRuntime::new(&config)
        .unwrap()
        .with_material_library(Some(catalog.clone()));
    let spec = DownloadSpec::new(
        ["http://127.0.0.1:1/no-network"],
        sha1_hex(b"opaque jar bytes"),
        Some(16),
    );
    let output = dir.path().join("output.jar");
    let task = runtime.manager(config.clone()).unwrap();
    // Creating this task does not open a catalog: the fully authorized donor
    // is registered before its first eligible material request.
    assert_eq!(materials::index_root(&catalog, &root).unwrap(), 1);
    let result = task
        .download(&spec, &output, Default::default())
        .await
        .unwrap();
    assert_eq!(result.network_bytes, 0);
    fs::write(output, b"changed in game").unwrap();
    assert_eq!(fs::read(source).unwrap(), b"opaque jar bytes");
    materials::forget_root(&catalog, &root).unwrap();
    assert!(runtime
        .manager(config)
        .unwrap()
        .download(&spec, dir.path().join("absent"), Default::default())
        .await
        .is_err());
}

#[tokio::test]
async fn a_broken_optional_catalog_only_removes_donor_opportunities() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = dir.path().join("material-library.json");
    let original = b"{ not a catalog";
    fs::write(&catalog, original).unwrap();
    let data = Arc::new(b"known exact payload".to_vec());
    let (url, requests, origin) = range_origin(data.clone(), false).await;
    let config = DownloadConfig {
        max_attempts: 1,
        ..Default::default()
    };
    let task = DownloadRuntime::new(&config)
        .unwrap()
        .with_material_library(Some(catalog.clone()))
        .manager(config)
        .unwrap();
    let target = dir.path().join("verified.jar");
    let spec = DownloadSpec::new([url.clone()], sha1_hex(&data), Some(data.len() as u64));
    let result = task
        .download(&spec, &target, Default::default())
        .await
        .unwrap();
    assert_eq!(result.network_bytes, data.len() as u64);
    assert_eq!(fs::read(&target).unwrap(), *data);
    let incorrect = DownloadSpec::new([url], sha1_hex(b"other"), Some(data.len() as u64));
    assert!(task
        .download(&incorrect, &target, Default::default())
        .await
        .is_err());
    assert_eq!(fs::read(&target).unwrap(), *data);
    assert_eq!(requests.lock().unwrap().as_slice(), &[None, None]);
    assert_eq!(fs::read(&catalog).unwrap(), original);
    let error = materials::roots(&catalog).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    origin.abort();
}

#[tokio::test]
async fn shifted_archive_uses_only_missing_ranges_and_checks_full_original_when_ranges_are_ignored()
{
    let dir = tempfile::tempdir().unwrap();
    let donor = dir.path().join("old");
    fs::create_dir_all(donor.join("mods")).unwrap();
    let mut x = 174153u32;
    let before: Vec<u8> = (0..3 * 1024 * 1024)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect();
    fs::write(donor.join("mods/old.jar"), &before).unwrap();
    let mut after = b"insert into ZIP header".to_vec();
    after.extend_from_slice(&before);
    let new = dir.path().join("new.jar");
    fs::write(&new, &after).unwrap();
    let map = materials::make_map(&new).unwrap();
    let catalog = dir.path().join("lib.json");
    materials::index_root(&catalog, &donor).unwrap();
    materials::put_map(&catalog, map.clone()).unwrap();
    assert!(
        materials::lookup(&catalog)
            .unwrap()
            .reusable_bytes(&map.sha1, map.size)
            > map.size / 2
    );
    let bytes = Arc::new(after);
    for honor in [true, false] {
        let (url, headers, server) = range_origin(bytes.clone(), honor).await;
        let config = DownloadConfig {
            max_attempts: 1,
            ..Default::default()
        };
        let mgr = DownloadRuntime::new(&config)
            .unwrap()
            .with_material_library(Some(catalog.clone()))
            .manager(config)
            .unwrap();
        let path = dir.path().join(format!("assembled-{honor}"));
        let r = mgr
            .download(
                &DownloadSpec::new([url], map.sha1.clone(), Some(map.size)),
                &path,
                Default::default(),
            )
            .await
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), *bytes);
        let calls = headers.lock().unwrap().clone();
        assert!(calls[0].is_some());
        if honor {
            assert!(calls.iter().all(Option::is_some));
            assert!(r.network_bytes < map.size / 2);
        } else {
            assert_eq!(calls.last(), Some(&None));
            assert_eq!(r.network_bytes, map.size);
        }
        server.abort();
    }
}

async fn range_origin(
    bytes: Arc<Vec<u8>>,
    honor: bool,
) -> (
    String,
    Arc<Mutex<Vec<Option<String>>>>,
    tokio::task::JoinHandle<()>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mod.jar", listener.local_addr().unwrap());
    let headers = Arc::new(Mutex::new(vec![]));
    let requests = headers.clone();
    let served = bytes.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut header = Vec::new();
            while !header.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                if socket.read(&mut byte).await.unwrap_or(0) == 0 {
                    break;
                }
                header.push(byte[0]);
            }
            let text = String::from_utf8_lossy(&header).to_ascii_lowercase();
            let range = text
                .lines()
                .find_map(|l| l.strip_prefix("range: bytes="))
                .map(str::to_owned);
            requests.lock().unwrap().push(range.clone());
            let (status, part, extra) = if let Some(range) = range.filter(|_| honor) {
                let (a, b) = range.split_once('-').unwrap();
                let a = a.parse::<usize>().unwrap();
                let b = b.parse::<usize>().unwrap();
                (
                    "206 Partial Content",
                    &served[a..=b],
                    format!("Content-Range: bytes {a}-{b}/{}\r\n", served.len()),
                )
            } else {
                ("200 OK", served.as_slice(), String::new())
            };
            let _=socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",part.len()).as_bytes()).await;
            let _ = socket.write_all(part).await;
        }
    });
    (url, headers, server)
}

#[tokio::test]
async fn java_archives_with_only_rebuilt_clocks_keep_payloads_and_authoritative_whole_digest() {
    fn jar(path: &std::path::Path, year: u16) {
        use std::io::Write;
        let mut jar = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for n in 0..30u8 {
            let time = zip::DateTime::from_date_and_time(year, 2, 2, 1, 1, 0).unwrap();
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .last_modified_time(time);
            jar.start_file(format!("resource/{n}.bin"), opts).unwrap();
            jar.write_all(&vec![n; 30000]).unwrap();
        }
        jar.finish().unwrap();
    }
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("old");
    fs::create_dir_all(root.join("mods")).unwrap();
    jar(&root.join("mods/old.jar"), 2023);
    let target = t.path().join("new.jar");
    jar(&target, 2025);
    let map = materials::make_map(&target).unwrap();
    assert!(map.validate());
    assert!(map.blocks.iter().any(|b| b.zip.is_some()));
    let index = t.path().join("library.json");
    materials::index_root(&index, &root).unwrap();
    materials::put_map(&index, map.clone()).unwrap();
    let reusable = materials::lookup(&index)
        .unwrap()
        .reusable_bytes(&map.sha1, map.size);
    assert!(reusable > map.size * 9 / 10);
    let bytes = Arc::new(fs::read(target).unwrap());
    let (url, calls, server) = range_origin(bytes.clone(), true).await;
    let cfg = DownloadConfig::default();
    let manager = DownloadRuntime::new(&cfg)
        .unwrap()
        .with_material_library(Some(index))
        .manager(cfg)
        .unwrap();
    let output = t.path().join("result.jar");
    let report = manager
        .download(
            &DownloadSpec::new([url], &map.sha1, Some(map.size)),
            &output,
            Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(fs::read(output).unwrap(), *bytes);
    assert_eq!(report.network_bytes, map.size - reusable);
    assert!(calls.lock().unwrap().iter().all(Option::is_some));
    server.abort();
}
