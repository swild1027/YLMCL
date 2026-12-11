//! Branch-only benchmark on stock GitHub-hosted Windows, no fixture binaries.
#![cfg(windows)]

use std::{
    collections::BTreeMap,
    fs,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Instant,
};
use ylmcl_storage::{
    copy_hash::sha256_file,
    deployment::{available_space, CheckedFile},
    file_hash::hash_file,
    install::{InstallTransaction, Materialization},
    HashAlgorithm, Integrity,
};

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Io {
    read_ops: u64,
    write_ops: u64,
    other_ops: u64,
    reads: u64,
    writes: u64,
    other: u64,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetProcessIoCounters(handle: *mut std::ffi::c_void, io: *mut Io) -> i32;
    fn GetProcessTimes(
        handle: *mut std::ffi::c_void,
        created: *mut u64,
        exited: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
}
#[derive(Clone, Copy)]
struct Work {
    cpu_ms: f64,
    read: u64,
    write: u64,
}
fn work() -> Work {
    let mut io = Io::default();
    let (mut a, mut b, mut k, mut u) = (0, 0, 0, 0);
    // SAFETY: Windows uses a process pseudo-handle and initialized buffers;
    // FILETIME is two DWORDs (eight bytes) and the IO counters are six u64s.
    unsafe {
        assert_ne!(GetProcessIoCounters(GetCurrentProcess(), &mut io), 0);
        assert_ne!(
            GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u),
            0
        );
    }
    Work {
        cpu_ms: (k + u) as f64 / 10_000.,
        read: io.reads,
        write: io.writes,
    }
}
struct Body {
    path: PathBuf,
    len: u64,
    sha1: String,
    sha256: String,
}
async fn manifest(root: &Path) -> BTreeMap<String, Body> {
    let mut out = BTreeMap::new();
    for item in fs::read_dir(root).unwrap() {
        let e = item.unwrap();
        let path = e.path();
        let len = e.metadata().unwrap().len();
        let hash = hash_file(&path, HashAlgorithm::Sha256).await.unwrap();
        out.insert(
            e.file_name().into_string().unwrap(),
            Body {
                path,
                len,
                sha1: hash.sha1,
                sha256: hash.value,
            },
        );
    }
    out
}
fn free(root: &Path) -> u64 {
    let mut old = available_space(root).unwrap().unwrap();
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(150));
        let value = available_space(root).unwrap().unwrap();
        if value == old {
            break;
        }
        old = value;
    }
    old
}

async fn trial(
    volume: &Path,
    cohort: &str,
    files: &[(&String, &Body)],
    clone: bool,
) -> tempfile::TempDir {
    let temp = tempfile::tempdir_in(volume).unwrap();
    let root = temp.path().join("candidate");
    let before = free(volume);
    let start = Instant::now();
    let w0 = work();
    let mut txn = InstallTransaction::begin(&root).await.unwrap();
    let mut cloned = 0;
    let mut cloned_bytes = 0;
    for (name, b) in files {
        let path = Path::new("mods").join(name);
        let checksum = Integrity::sha1(&b.sha1, Some(b.len)).unwrap();
        if clone {
            let method = txn
                .stage_path(&path, &b.path, checksum, Some(&b.sha256))
                .await
                .unwrap();
            if method == Materialization::RefsBlockClone {
                cloned += 1;
                cloned_bytes += b.len;
            }
        } else {
            let mut f = tokio::fs::File::open(&b.path).await.unwrap();
            txn.stage_material(&path, &mut f, checksum, &b.sha256)
                .await
                .unwrap();
        }
    }
    let stage_ms = start.elapsed().as_secs_f64() * 1000.;
    let w1 = work();
    let before_publish = Instant::now();
    txn.stage_json("instance.json", &serde_json::json!({"verified":true}))
        .await
        .unwrap();
    txn.commit_retained()
        .await
        .unwrap()
        .cleanup()
        .await
        .unwrap();
    let publish_ms = before_publish.elapsed().as_secs_f64() * 1000.;
    let w2 = work();
    let allocated = i128::from(before) - i128::from(free(volume));
    let total: u64 = files.iter().map(|(_, b)| b.len).sum();
    if clone {
        assert!(cloned > 0, "real application clone did not operate");
    }
    println!("PACK cohort={cohort} clone={clone} files={} bytes={total} refs_hits={cloned} cloned_bytes={cloned_bytes} used={allocated} stage_ms={stage_ms:.2} stage_cpu_ms={:.2} stage_process_read={} stage_process_write={} publish_ms={publish_ms:.2} publish_cpu_ms={:.2} publish_process_read={} publish_process_write={}",files.len(),w1.cpu_ms-w0.cpu_ms,w1.read-w0.read,w1.write-w0.write,w2.cpu_ms-w1.cpu_ms,w2.read-w1.read,w2.write-w1.write);
    for (name, b) in files {
        let target = root.join("mods").join(name);
        assert_ne!(
            CheckedFile::open(&target).unwrap().state().unwrap().id,
            CheckedFile::open(&b.path).unwrap().state().unwrap().id
        );
    }
    let (name, b) = files.iter().max_by_key(|(_, b)| b.len).unwrap();
    let target = root.join("mods").join(name);
    let mut f = fs::OpenOptions::new().write(true).open(&target).unwrap();
    f.seek(SeekFrom::Start(32)).unwrap();
    f.write_all(b"copy on write witness").unwrap();
    f.sync_all().unwrap();
    drop(f);
    assert_eq!(sha256_file(&b.path).unwrap(), b.sha256);
    assert!(b.path.is_file());
    temp
}

#[tokio::test]
#[ignore = "requires the explicit GitHub-hosted ReFS VHDX and official GTNH archives"]
async fn actual_gtnh_materialization_matrix() {
    let root = PathBuf::from(std::env::var_os("YLMCL_REFS_TEST_ROOT").unwrap());
    let old = manifest(&root.join("2.9.0")).await;
    let new = manifest(&root.join("2.9.2")).await;
    let same: Vec<_> = new.iter().collect();
    let cross: Vec<_> = old
        .iter()
        .filter(|(name, old)| new.get(*name).is_some_and(|n| n.sha256 == old.sha256))
        .collect();
    assert_eq!(same.len(), 243);
    assert_eq!(cross.len(), 158);
    // Do not let the delayed ReFS reclamation of the preceding trial change
    // the free-space baseline of the next trial.
    let mut outputs = Vec::new();
    for (name, files) in [("same", &same), ("cross", &cross)] {
        for enabled in [true, false, false, true] {
            outputs.push(trial(&root, name, files, enabled).await);
        }
    }
    let temp = tempfile::tempdir_in(&root).unwrap();
    let largest = new.values().max_by_key(|b| b.len).unwrap();
    let stage = temp.path().join("raw-stage");
    let t = Instant::now();
    reflink_copy::reflink(&largest.path, &stage).unwrap();
    let ioctl = t.elapsed().as_secs_f64() * 1000.;
    let t = Instant::now();
    let proof = hash_file(&stage, HashAlgorithm::Sha256).await.unwrap();
    let hashing = t.elapsed().as_secs_f64() * 1000.;
    assert_eq!(
        (proof.sha1, proof.value),
        (largest.sha1.clone(), largest.sha256.clone())
    );
    let t = Instant::now();
    fs::OpenOptions::new()
        .write(true)
        .open(&stage)
        .unwrap()
        .sync_all()
        .unwrap();
    println!("PHASE sample_bytes={} clone_operation_ms={ioctl:.2} dual_digest_ms={hashing:.2} flush_ms={:.2}",largest.len,t.elapsed().as_secs_f64()*1000.);
    fs::remove_file(&stage).unwrap();
    assert!(largest.path.is_file());
    let other = tempfile::tempdir_in(std::env::var_os("YLMCL_CLONE_PROBE_DST").unwrap()).unwrap();
    let mut txn = InstallTransaction::begin(other.path()).await.unwrap();
    let mode = txn
        .stage_path(
            Path::new("other.jar"),
            &largest.path,
            Integrity::sha1(&largest.sha1, Some(largest.len)).unwrap(),
            Some(&largest.sha256),
        )
        .await
        .unwrap();
    assert_eq!(mode, Materialization::IndependentCopy);
    txn.stage_json("instance.json", &serde_json::json!({"cross_volume":true}))
        .await
        .unwrap();
    txn.commit_retained()
        .await
        .unwrap()
        .cleanup()
        .await
        .unwrap();
    assert_eq!(
        sha256_file(&other.path().join("other.jar")).unwrap(),
        largest.sha256
    );
    println!("TXN cross-volume={mode:?} identity-and-content-verified");
    drop(outputs);
}
