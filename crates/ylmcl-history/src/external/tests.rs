use super::*;
#[test]
#[ignore = "Only run on explicit isolated source and new output paths"]
fn live_archives() {
    let dir = PathBuf::from(std::env::var_os("YLMCL_ARCHIVE_TEST").unwrap());
    let out = PathBuf::from(std::env::var_os("YLMCL_ARCHIVE_OUT").unwrap());
    fs::create_dir(&out).unwrap();
    let pw = std::env::var("RESTIC_PASSWORD").unwrap();
    let target = out.join("managed");
    create(&target, &pw).unwrap();
    let store = Store::open(&target, &pw).unwrap();
    let mut items = discover(&dir).unwrap().items;
    items.sort_by(|a, b| a.path.cmp(&b.path));
    let limit = std::env::var("YLMCL_ARCHIVE_COUNT")
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(items.len() >= limit);
    let mut prior = None;
    for (i, item) in items.iter().take(limit).enumerate() {
        println!("phase inspect-{i}");
        let start = std::time::Instant::now();
        let v = item.inspect("").unwrap();
        let verified = start.elapsed();
        println!("phase ingest-{i}");
        let c = store.ingest(&v, prior.as_ref()).unwrap();
        println!(
            "{} {} {} entries={} source={} logical={} repository={} verify_ms={} elapsed_ms={}",
            i,
            item.label,
            v.proof.producer,
            v.files,
            fs::metadata(item.path()).unwrap().len(),
            v.bytes,
            c.bytes,
            verified.as_millis(),
            start.elapsed().as_millis()
        );
        assert_eq!(c.points.len(), i + 1);
        let p = c.points.first().unwrap();
        prior = Some(p.clone());
        assert!(store.ingest(&v, None).is_err());
    }
    println!("phase check");
    store.check().unwrap();
    println!("phase export");
    store.export(&out.join("portable"), &pw).unwrap();
    println!("phase browse");
    let snapshots = restic(&out.join("portable"), &pw).unwrap();
    assert_eq!(snapshots.len(), limit);
    println!("phase read");
    let v = snapshots[0].inspect(&pw).unwrap();
    assert!(!v.can_ingest());
    println!("phase restore");
    v.export(&out.join("external"), &pw).unwrap();
}

const LEVEL: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 227, 98, 96, 224, 98, 96, 113, 73, 44, 73, 228, 96, 224,
    244, 73, 45, 75, 205, 241, 75, 204, 77, 5, 138, 164, 230, 230, 51, 51, 112, 131, 36, 194, 82,
    139, 138, 51, 243, 243, 24, 24, 120, 59, 25, 24, 0, 27, 218, 114, 145, 48, 0, 0, 0,
];
fn zipfile(path: &Path, extra: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, data) in std::iter::once(("world\\level.dat", LEVEL)).chain(extra.iter().copied()) {
        z.start_file(
            name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
}
#[test]
fn reject_partial_replaced_alias_and_failed_receipts() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    for name in ["incomplete_2026.zip", "backup-partial.zip", "unknown.sbk"] {
        let p = root.join(name);
        zipfile(&p, &[]);
        assert!(Reference::archive(&p).unwrap().inspect("").is_err());
    }
    let p = root.join("full.zip");
    for name in [
        "../outside",
        "WORLD/level.dat",
        "world/.git/config",
        "con.dat",
    ] {
        zipfile(&p, &[(name, b"no")]);
        assert!(Reference::archive(&p).unwrap().inspect("").is_err());
    }
    zipfile(&p, &[("world/session.lock", b"locked")]);
    let item = Reference::archive(&p).unwrap();
    let checked = item.inspect("").unwrap();
    assert_eq!(checked.files(), 1);
    let index = root.join("backups.json5");
    fs::write(
        &index,
        "[{file:'full.zip',success:false,archival_plugin:'ftbbackups3:zip'}]",
    )
    .unwrap();
    assert!(item.inspect("").is_err());
    fs::write(
        &index,
        format!(
            "[{{file:'full.zip',success:true,archival_plugin:'ftbbackups3:zip',size:{},time:100}}]",
            p.metadata().unwrap().len()
        ),
    )
    .unwrap();
    let complete = item.inspect("").unwrap();
    assert_eq!(complete.proof().reported_ms, Some(100));
    zipfile(&p, &[("new", b"changed")]);
    let dest = root.join("failed");
    assert!(complete.export(&dest, "").is_err());
    assert!(!dest.exists());
}
#[test]
fn tar_and_directory_match_files() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let folder = root.join("folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("level.dat"), LEVEL).unwrap();
    let mut tar = tar::Builder::new(Vec::new());
    tar.append_path_with_name(folder.join("level.dat"), "level.dat")
        .unwrap();
    let bytes = tar.into_inner().unwrap();
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(&bytes).unwrap();
    let mut lz = lz4_flex::frame::FrameEncoder::new(Vec::new());
    lz.write_all(&bytes).unwrap();
    let mut bz = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
    bz.write_all(&bytes).unwrap();
    for (name, b) in [
        ("d.tar.lz4", lz.finish().unwrap()),
        ("e.tar.bz2", bz.finish().unwrap()),
        ("a.tar.gz", gzip.finish().unwrap()),
        ("b.tar.zst", zstd::encode_all(&bytes[..], 1).unwrap()),
        ("c.tar", bytes),
    ] {
        let p = root.join(name);
        fs::write(&p, b).unwrap();
        let v = Reference::archive(&p).unwrap().inspect("").unwrap();
        assert_eq!(
            v.hash,
            Reference::archive(&folder)
                .unwrap()
                .inspect("")
                .unwrap()
                .hash
        );
        v.export(&root.join(format!("{name}-copy")), "").unwrap();
    }
}
#[test]
fn git_uses_committed_blobs_and_verified_local_lfs_only() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("game");
    fs::create_dir(&root).unwrap();
    let run = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .current_dir(&root)
            .args([
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "user.name=QA",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.hooksPath=disabled-hooks",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success());
    };
    run(&["init", "-q"]);
    fs::write(root.join("level.dat"), LEVEL).unwrap();
    run(&["add", "level.dat"]);
    run(&["commit", "-qm", "one"]);
    let hash = format!("{:x}", sha2::Sha256::digest(b"payload"));
    fs::write(
        root.join("chunk"),
        format!("version https://git-lfs.github.com/spec/v1\noid sha256:{hash}\nsize 7\n"),
    )
    .unwrap();
    run(&["add", "chunk"]);
    run(&["commit", "-qm", "two"]);
    fs::write(root.join("level.dat"), "local edit").unwrap();
    let refs = git(&root).unwrap();
    assert_eq!(refs.len(), 2);
    assert!(refs[0].inspect("").is_err());
    let path = root
        .join(".git/lfs/objects")
        .join(&hash[..2])
        .join(&hash[2..4])
        .join(&hash);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "payload").unwrap();
    let v = refs[0].inspect("").unwrap();
    assert!(!v.can_ingest());
    assert!(v.export(&root.join("must-stay-clean"), "").is_err());
    let dest = t.path().join("new");
    v.export(&dest, "").unwrap();
    assert_eq!(fs::read(dest.join("chunk")).unwrap(), b"payload");
    assert_eq!(fs::read(dest.join("level.dat")).unwrap(), LEVEL);
    assert_eq!(fs::read(root.join("level.dat")).unwrap(), b"local edit");
}
#[test]
fn su_keeps_external_members_and_never_claims_live_proof() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let p = root.join("su.zip");
    zipfile(&p,&[(".serverutilities-backup.properties",b"version=1\nworldId=12345678-1111-4444-9999-111111111111\ncreatedAt=123456789\ncustomName=false\n"),("journeymap/sp/a/waypoint",b"outside"),("config/a",b"config")]);
    let v = Reference::archive(&p).unwrap().inspect("").unwrap();
    assert_eq!(v.proof().outside, 3);
    let path = root.join("history");
    let pw = "local test long password";
    create(&path, pw).unwrap();
    let s = Store::open(&path, pw).unwrap();
    let point = s.ingest(&v, None).unwrap().points.remove(0);
    assert!(matches!(point.record.evidence, Evidence::ArchiveV1(_)));
    fs::rename(&p, root.join("detached")).unwrap();
    let dest = root.join("restore");
    s.restore(&point, &dest).unwrap();
    assert_eq!(
        fs::read(dest.join("journeymap/sp/a/waypoint")).unwrap(),
        b"outside"
    );
    assert_eq!(fs::read(dest.join("world/level.dat")).unwrap(), LEVEL);
}

#[test]
fn ecosystem_search_separates_live_data_complete_points_and_chains() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for dir in [
        "mods",
        "world",
        "plugins/DriveBackupV2/backups",
        "backups/demo/incremental",
        "saves/current",
    ] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    for level in ["world/level.dat", "saves/current/level.dat"] {
        fs::write(root.join(level), LEVEL).unwrap();
    }
    fs::write(root.join("mods/SimpleBackups-1.2.jar.disabled"), "").unwrap();
    for name in [
        "plugins/DriveBackupV2/backups/server.zip",
        "backups/demo/incremental/a-full.zip",
        "backups/demo/incremental/b-partial.zip",
    ] {
        zipfile(&root.join(name), &[]);
    }
    let d = discover_environment(root).unwrap();
    assert!(d.signals.iter().any(|s| s.contains("Simple Backups")));
    assert_eq!(d.items.len(), 3);
    assert_eq!(d.items.iter().filter(|r| r.can_ingest()).count(), 2);
    assert!(d
        .items
        .iter()
        .find(|r| r.label == "b-partial.zip")
        .unwrap()
        .inspect("")
        .is_err());
}
#[test]
fn ftb2_receipt_and_multiworld_archive_are_bound_to_actual_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("backup.zip");
    zipfile(
        &p,
        &[
            ("world_nether/level.dat", LEVEL),
            ("server.properties", b"port=1"),
        ],
    );
    let index = tmp.path().join("backups.json");
    let mut receipt = serde_json::json!({"backups":[{"backupLocation":"backups/backup.zip","backupFormat":"ZIP","size":p.metadata().unwrap().len(),"complete":true,"sha1":"wrong"}]});
    fs::write(&index, receipt.to_string()).unwrap();
    let reference = Reference::archive(&p).unwrap();
    assert!(reference.inspect("").is_err());
    receipt["backups"][0]["sha1"] =
        format!("{:x}", sha1::Sha1::digest(fs::read(&p).unwrap())).into();
    fs::write(&index, receipt.to_string()).unwrap();
    let v = reference.inspect("").unwrap();
    assert_eq!(v.proof().roots, ["world", "world_nether"]);
    assert_eq!(v.proof().outside, 1);
    receipt["backups"][0]["complete"] = false.into();
    fs::write(&index, receipt.to_string()).unwrap();
    assert!(v.export(&tmp.path().join("stale"), "").is_err());
}
#[test]
#[ignore = "Requires a local restic binary explicitly supplied for the fixture"]
fn external_restic_native_repository_is_unchanged() {
    let t = tempfile::tempdir().unwrap();
    let source = t.path().join("source");
    let repo = t.path().join("restic");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("level.dat"), LEVEL).unwrap();
    let pw = uid().unwrap();
    let run = |args: &[&str]| {
        assert!(
            std::process::Command::new(std::env::var_os("YLMCL_TEST_RESTIC").unwrap())
                .current_dir(&source)
                .arg("--no-cache")
                .arg("-r")
                .arg(&repo)
                .args(args)
                .env("RESTIC_PASSWORD", &pw)
                .status()
                .unwrap()
                .success()
        );
    };
    run(&["init"]);
    run(&["backup", "."]);
    let before = inventory(&repo).unwrap();
    let refs = restic(&repo, &pw).unwrap();
    assert_eq!(refs.len(), 1);
    let v = refs[0].inspect(&pw).unwrap();
    assert_eq!(v.proof().roots.len(), 1);
    assert!(!v.can_ingest());
    let target = t.path().join("restored");
    v.export(&target, &pw).unwrap();
    assert_eq!(
        fs::read(target.join(&v.proof().roots[0]).join("level.dat")).unwrap(),
        LEVEL
    );
    assert_eq!(before, inventory(&repo).unwrap());
}

#[test]
fn rotation_retention_and_recovery() {
    use lifecycle::Cycle;
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let dir = base.join("archives");
    fs::create_dir(&dir).unwrap();
    let mut shared = vec![0; 512 * 1024];
    getrandom::fill(&mut shared).unwrap();
    let mut rows = Vec::new();
    let mut stamps = Vec::new();
    let mut total = 0;
    for i in 0..6 {
        let path = dir.join(format!("{i}.zip"));
        let mut unique = vec![0; 128 * 1024];
        getrandom::fill(&mut unique).unwrap();
        zipfile(
            &path,
            &[("world/shared", &shared), ("world/change", &unique)],
        );
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - std::time::Duration::from_secs(600 - i))
            .unwrap();
        let n = path.metadata().unwrap().len();
        total += n;
        rows.push(serde_json::json!({"file":format!("{i}.zip"),"time":1000+i,"size":n,"success":true,"archival_plugin":"ftbbackups3:zip"}));
        stamps.push(Reference::archive(&path).unwrap().inspect("").unwrap().hash);
    }
    fs::write(dir.join("backups.json"), serde_json::to_vec(&rows).unwrap()).unwrap();
    let before = inventory(&dir).unwrap();
    let vault = base.join("vault");
    let pw = uid().unwrap();
    create(&vault, &pw).unwrap();
    let s = Store::open(&vault, &pw).unwrap();
    let prefs = base.join("prefs");
    let mut cycle = Cycle::open(&s, &prefs).unwrap();
    assert!(cycle.subscribe(&s, &vault, false).is_err());
    cycle.subscribe(&s, &dir, false).unwrap();
    cycle.turn(&s).unwrap();
    assert_eq!(s.catalog().unwrap().points.len(), 4, "{}", cycle.report);
    cycle.toggle(&s, 0).unwrap();
    cycle.turn(&s).unwrap();
    assert_eq!(s.catalog().unwrap().points.len(), 4);
    cycle.toggle(&s, 0).unwrap();
    let mut cycle = Cycle::open(&s, &prefs).unwrap();
    cycle.turn(&s).unwrap();
    let c = s.catalog().unwrap();
    assert_eq!(c.points.len(), 6);
    let old = cycle.preview(&c, 2);
    assert_eq!(old.points.len(), 4);
    let pinned = &old.points[0];
    cycle.pin(&s, pinned).unwrap();
    assert!(cycle.apply(&s, &old).is_err());
    let plan = cycle.preview(&c, 2);
    assert_eq!(plan.points.len(), 3);
    cycle.apply(&s, &plan).unwrap();
    cycle.turn(&s).unwrap();
    let kept = s.catalog().unwrap();
    assert_eq!(kept.points.len(), 3);
    assert!(kept.points.contains(pinned));
    assert_eq!(inventory(&dir).unwrap(), before);
    println!(
        "original={total} vault={} pruned={} policy={}",
        c.bytes,
        kept.bytes,
        inventory(&prefs).unwrap().2
    );
    assert!(kept.bytes < c.bytes);
    // Simulate the producer rotating old ZIPs out of this isolated directory.
    let rotated = base.join("rotated");
    fs::create_dir(&rotated).unwrap();
    for i in 0..5 {
        let name = format!("{i}.zip");
        fs::rename(dir.join(&name), rotated.join(&name)).unwrap();
    }
    cycle.turn(&s).unwrap();
    assert_eq!(s.catalog().unwrap().points.len(), 3);
    let equivalent: u64 = kept
        .points
        .iter()
        .map(|pt| match &pt.record.evidence {
            Evidence::ArchiveV1(a) => a.automatic.as_ref().unwrap().bytes,
            _ => unreachable!(),
        })
        .sum();
    let coexist =
        kept.bytes + dir.join("5.zip").metadata().unwrap().len() + inventory(&prefs).unwrap().2;
    assert!(coexist < equivalent);
    println!(
        "retained_originals={equivalent} rotating_zip_plus_vault_and_policy={coexist} saved={}",
        equivalent - coexist
    );
    fs::rename(dir, base.join("offline")).unwrap();
    for pt in kept.points {
        let out = base.join(&pt.record.event);
        s.restore(&pt, &out).unwrap();
        let n: usize = pt.record.note.trim_end_matches(".zip").parse().unwrap();
        assert!(matches!(n, 0 | 4 | 5));
        assert_eq!(inventory(&out).unwrap().0, stamps[n]);
    }
}

#[test]
#[ignore = "Requires a read-only seven-point FTB fixture and official restic"]
fn lifecycle_witness() {
    let root = PathBuf::from(std::env::var_os("YLMCL_ROTATION_SOURCE").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("history");
    let prefs = tmp.path().join("local");
    let pw = uid().unwrap();
    let before = inventory(&root).unwrap();
    create(&vault, &pw).unwrap();
    let store = Store::open(&vault, &pw).unwrap();
    let mut cycle = lifecycle::Cycle::open(&store, &prefs).unwrap();
    cycle.subscribe(&store, &root, false).unwrap();
    for i in 0..3 {
        let t = std::time::Instant::now();
        cycle.turn(&store).unwrap();
        println!("turn {i} ms={} {}", t.elapsed().as_millis(), cycle.report);
    }
    let all = store.catalog().unwrap();
    assert_eq!(all.points.len(), 7);
    let plan = cycle.preview(&all, 3);
    assert_eq!(plan.points.len(), 4);
    cycle.apply(&store, &plan).unwrap();
    let kept = store.catalog().unwrap();
    println!("{} prefs={}", cycle.report, inventory(&prefs).unwrap().2);
    assert_eq!(kept.points.len(), 3);
    drop(store);
    for p in kept.points {
        let Location::Managed { snapshot, .. } = p.location else {
            panic!()
        };
        let out = tmp.path().join(&p.record.event);
        assert!(
            std::process::Command::new(std::env::var_os("YLMCL_TEST_RESTIC").unwrap())
                .arg("--no-cache")
                .arg("-r")
                .arg(&vault)
                .args(["restore", &snapshot, "--target"])
                .arg(&out)
                .env("RESTIC_PASSWORD", &pw)
                .status()
                .unwrap()
                .success()
        );
        let original = Reference::archive(&root.join(p.record.note))
            .unwrap()
            .inspect("")
            .unwrap();
        assert_eq!(inventory(&out.join("world")).unwrap().0, original.hash);
        println!("matched {} files", original.files());
    }
    assert_eq!(inventory(&root).unwrap(), before);
}

#[test]
fn generic_requires_two_observations_and_forgetting_never_deletes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("archives");
    fs::create_dir(&dir).unwrap();
    let z = dir.join("complete.zip");
    let write = |data: &[u8]| {
        zipfile(&z, &[("world/change", data)]);
        fs::File::options()
            .write(true)
            .open(&z)
            .unwrap()
            .set_modified(SystemTime::now() - std::time::Duration::from_secs(500))
            .unwrap();
    };
    write(b"A");
    let vault = root.join("vault");
    let pw = uid().unwrap();
    create(&vault, &pw).unwrap();
    let s = Store::open(&vault, &pw).unwrap();
    let mut c = lifecycle::Cycle::open(&s, &root.join("prefs")).unwrap();
    c.subscribe(&s, &dir, true).unwrap();
    c.turn(&s).unwrap();
    assert!(s.catalog().unwrap().points.is_empty());
    c.age_observations(&s).unwrap();
    write(b"changed");
    c.turn(&s).unwrap();
    assert!(s.catalog().unwrap().points.is_empty());
    c.age_observations(&s).unwrap();
    c.turn(&s).unwrap();
    assert_eq!(s.catalog().unwrap().points.len(), 1);
    c.forget_source(&s, 0).unwrap();
    write(b"new");
    c.turn(&s).unwrap();
    assert!(z.exists());
    assert_eq!(s.catalog().unwrap().points.len(), 1);
}
