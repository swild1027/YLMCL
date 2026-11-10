// Diagnostic only: compare the two existing hash calls with a combined identity check.
// Compile against the same release dependencies; this does not change the product.
use std::{path::PathBuf, time::Instant};
use ylmcl_storage::{hash_bytes, hash_file, HashAlgorithm};
#[tokio::main(flavor = "current_thread")]
async fn main() {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("scratch directory"));
    std::fs::create_dir(&root).unwrap();
    let payload = vec![37u8; 16 * 1024 * 1024];
    let sha512 = hash_bytes(&payload, HashAlgorithm::Sha512);
    let sha1 = hash_bytes(&payload, HashAlgorithm::Sha1);
    let path = root.join("synthetic-16m.blob");
    std::fs::write(&path, &payload).unwrap();
    // Both cases use a deliberately warm filesystem page cache, as an alias hit can.
    hash_file(&path, HashAlgorithm::Sha512).await.unwrap();
    let mut rows = Vec::new();
    for round in 0..20 {
        for two_pass in if round % 2 == 0 {
            [true, false]
        } else {
            [false, true]
        } {
            let began = Instant::now();
            let actual = hash_file(&path, HashAlgorithm::Sha512).await.unwrap();
            assert_eq!(actual.value, sha512);
            if two_pass {
                assert_eq!(
                    hash_file(&path, HashAlgorithm::Sha1).await.unwrap().sha1,
                    sha1
                );
            } else {
                assert_eq!(actual.sha1, sha1);
            }
            rows.push(serde_json::json!({"round":round,"two_pass":two_pass,"elapsed_ms":began.elapsed().as_secs_f64()*1000.,"logical_read_bytes":payload.len()*if two_pass {2}else{1},"both_identities_checked":true}));
        }
    }
    let summary: Vec<_> = [true, false]
        .into_iter()
        .map(|two_pass| {
            let mut times: Vec<f64> = rows
                .iter()
                .filter(|row| row["two_pass"] == two_pass)
                .map(|row| row["elapsed_ms"].as_f64().unwrap())
                .collect();
            times.sort_by(f64::total_cmp);
            serde_json::json!({"two_pass":two_pass,"p50_ms":times[9],"p95_ms":times[18],"runs":20})
        })
        .collect();
    let report = serde_json::json!({"scope":"diagnostic of the existing non-SHA1 alias verification calls; 16MiB synthetic SHA512; warm OS page cache; optimized standalone Rust; no product change or installation timing claim","summary":summary,"samples":rows});
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("{}", serde_json::to_string(&report["summary"]).unwrap());
}
