//! Opt-in Release timing of the production Mod-list path against local packs.
//! Only temporary launcher data and generated receipts are written.

use std::fs;
use std::path::Path;
use std::time::Instant;

use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CreateInstanceRequest, ListLocalModsRequest, ResourceReceipt, SetLocalModEnabledRequest,
};

fn millis(run: impl FnOnce()) -> f64 {
    let start = Instant::now();
    run();
    start.elapsed().as_secs_f64() * 1_000.0
}

fn summarize(mut samples: Vec<f64>) -> (f64, f64) {
    samples.sort_unstable_by(f64::total_cmp);
    (samples[samples.len() / 2], samples[samples.len() * 9 / 10])
}

fn put_profile_receipt(
    recs: &Path,
    i: usize,
    id: &str,
    file: &Path,
    relative: String,
    sha1: String,
) -> String {
    let receipt_id = format!("{i:040x}");
    let record = ResourceReceipt {
        receipt_id: receipt_id.clone(),
        instance_id: if i < 16 {
            id.to_owned()
        } else {
            format!("other-{}", (i - 16) / 24)
        },
        source_id: "modrinth".into(),
        project_id: format!("demo-{i}"),
        project_icon_url: None,
        version_id: "timing".into(),
        file_id: "timing".into(),
        file_name: file.file_name().unwrap().to_string_lossy().into_owned(),
        relative_path: relative,
        sha1,
        size_bytes: fs::metadata(file).unwrap().len(),
        game_version: "timing".into(),
        loader: None,
        enabled: true,
        dependencies: Vec::new(),
        installed_unix_ms: 1,
    };
    fs::write(
        recs.join(format!("{receipt_id}.json")),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    receipt_id
}

#[test]
#[ignore = "requires a local game tree with real packs; set YLMCL_RECEIPT_PROFILE_ROOT and semicolon-separated YLMCL_RECEIPT_PROFILE_PACKS"]
fn real_pack_mod_list_receipt_cost() {
    let root = std::path::PathBuf::from(std::env::var_os("YLMCL_RECEIPT_PROFILE_ROOT").unwrap());
    let packs = std::env::var("YLMCL_RECEIPT_PROFILE_PACKS").unwrap();
    for pack in packs.split(';') {
        let create = |data: &Path| {
            let app = AppService::new(AppConfig {
                data_dir: Some(data.to_owned()),
                ..Default::default()
            })
            .unwrap();
            let instance = app.register_local_version(&root, pack, Vec::new()).unwrap();
            (app, instance.id)
        };
        let baseline = tempfile::tempdir().unwrap();
        let overlay = tempfile::tempdir().unwrap();
        let (base, id) = create(baseline.path());
        let (managed, managed_id) = create(overlay.path());
        assert_eq!(id, managed_id);
        let list = |app: &AppService| {
            app.list_local_mods(ListLocalModsRequest {
                instance_id: id.clone(),
            })
            .unwrap()
        };

        let before = list(&base);
        let expected = root.join("versions").join(pack).join("mods");
        assert_eq!(
            before.mods_dir.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
        assert!(before.rows.len() >= 16);
        let receipts = overlay.path().join("acquisition/receipts");
        fs::create_dir_all(&receipts).unwrap();
        // Model a bundled pack with 16 launcher-managed additions and two
        // dozen additions each in two other instances. These are settled
        // records: their synthetic identities never authorize file writes.
        let seed = &before.rows[..16];
        for i in 0..64 {
            let file = &seed[i % seed.len()].disk_path;
            put_profile_receipt(
                &receipts,
                i,
                &id,
                file,
                seed[i % seed.len()].relative_path.clone(),
                "0".repeat(40),
            );
        }
        assert_eq!(
            managed
                .list_installed_resources(&id)
                .unwrap()
                .receipts
                .len(),
            16
        );
        for _ in 0..3 {
            assert_eq!(list(&base).rows.len(), list(&managed).rows.len());
        }
        let (mut empty, mut with_receipts, mut reads) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..16 {
            let measure = |app: &AppService| {
                millis(|| {
                    std::hint::black_box(list(app));
                })
            };
            if i % 2 == 0 {
                empty.push(measure(&base));
                with_receipts.push(measure(&managed));
            } else {
                with_receipts.push(measure(&managed));
                empty.push(measure(&base));
            }
            reads.push(millis(|| {
                std::hint::black_box(managed.list_installed_resources(&id).unwrap());
            }));
        }
        println!("{pack}, rows={}, ms median/p90: no receipts={:?}, 64 receipts={:?}, receipts endpoint={:?}",
            before.rows.len(), summarize(empty), summarize(with_receipts), summarize(reads));
    }
}

#[test]
#[ignore = "copies the selected pack's Mod files into a temporary isolated instance; set YLMCL_RECEIPT_PROFILE_ROOT and YLMCL_RECEIPT_PROFILE_TOGGLE_PACK"]
fn real_pack_managed_toggle_cost() {
    let root = std::path::PathBuf::from(std::env::var_os("YLMCL_RECEIPT_PROFILE_ROOT").unwrap());
    let pack = std::env::var("YLMCL_RECEIPT_PROFILE_TOGGLE_PACK").unwrap();
    let source = root.join("versions").join(&pack).join("mods");
    let data = tempfile::tempdir().unwrap();
    let app = AppService::new(AppConfig {
        data_dir: Some(data.path().to_owned()),
        ..Default::default()
    })
    .unwrap();
    let instance = app
        .create_instance(CreateInstanceRequest::new(
            "isolated receipt profile",
            "1.20.1",
        ))
        .unwrap();
    let dirs = app.instance_directories(&instance.id).unwrap();
    fs::create_dir_all(&dirs.version_dir).unwrap();
    fs::write(
        dirs.version_dir.join("1.20.1.json"),
        br#"{"id":"1.20.1","type":"release"}"#,
    )
    .unwrap();
    fs::write(
        dirs.version_dir.join("1.20.1.jar"),
        b"timing fixture marker",
    )
    .unwrap();
    let mods = app
        .instance_directories(&instance.id)
        .unwrap()
        .writable_dir
        .join("mods");
    fs::create_dir_all(&mods).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_file()
            && entry.path().extension().is_some_and(|ext| ext == "jar")
        {
            fs::copy(entry.path(), mods.join(entry.file_name())).unwrap();
        }
    }
    let list = app
        .list_local_mods(ListLocalModsRequest {
            instance_id: instance.id.clone(),
        })
        .unwrap();
    let seed = &list.rows[..16];
    let selected = seed.iter().min_by_key(|r| r.size_bytes).unwrap();
    let recs = data.path().join("acquisition/receipts");
    fs::create_dir_all(&recs).unwrap();
    let receipt_id = put_profile_receipt(
        &recs,
        0,
        &instance.id,
        &selected.disk_path,
        selected.relative_path.clone(),
        ylmcl_storage::sha1_file_blocking(&selected.disk_path).unwrap(),
    );
    for i in 1..64 {
        let row = seed[i % seed.len()].clone();
        if i < 16 && row.row_id == selected.row_id {
            continue;
        }
        put_profile_receipt(
            &recs,
            i,
            &instance.id,
            &row.disk_path,
            row.relative_path,
            "0".repeat(40),
        );
    }
    let toggle = |enabled| {
        millis(|| {
            let row = app
                .set_local_mod_enabled(SetLocalModEnabledRequest {
                    instance_id: instance.id.clone(),
                    row_id: selected.row_id.clone(),
                    enabled,
                })
                .unwrap();
            assert_eq!(row.enabled, enabled);
            assert_eq!(row.receipt_id.as_deref(), Some(receipt_id.as_str()));
            assert!(row.disk_path.is_file());
        })
    };
    for _ in 0..3 {
        toggle(false);
        toggle(true);
    }
    let (mut disable, mut enable) = (Vec::new(), Vec::new());
    for _ in 0..16 {
        disable.push(toggle(false));
        enable.push(toggle(true));
    }
    println!(
        "{pack}, rows={}, managed toggle ms median/p90: disable={:?}, enable={:?}",
        list.rows.len(),
        summarize(disable),
        summarize(enable)
    );
}
