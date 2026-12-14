//! Release-only local measurement; reads distribution jars, never writes to the source.
use crate::{maintenance, mod_draft, worldpoints};
use serde_json::json;
use std::{fs, path::PathBuf, time::Instant};

#[test]
#[ignore = "set YLMCL_QA_MODS to a Forge 1.19.2 mods directory"]
fn measure_maintenance() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("server");
    let draft = tmp.path().join("draft");
    fs::create_dir_all(root.join("mods")).unwrap();
    let args = "libraries/net/minecraftforge/forge/1.19.2-43.4.12/win_args.txt";
    fs::create_dir_all(root.join(args).parent().unwrap()).unwrap();
    fs::write(root.join(args), "--fml.mcVersion 1.19.2").unwrap();
    fs::write(
        root.join("run.bat"),
        format!("@echo off\njava @user_jvm_args.txt @{args} %*\npause\n"),
    )
    .unwrap();
    fs::write(root.join("user_jvm_args.txt"), "-Xmx4G").unwrap();
    let mut files: Vec<_> = fs::read_dir(std::env::var_os("YLMCL_QA_MODS").unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "jar"))
        .collect();
    files.sort();
    let mut rows = Vec::new();
    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap();
        if rows.len() < 24 {
            if let Ok(mut meta) = mod_draft::mod_info(path, "forge") {
                if meta["clientOnly"] != true {
                    let disabled = root.join("mods").join(format!("{name}.disabled"));
                    fs::copy(path, &disabled).unwrap();
                    meta["kind"] = json!("modEnable");
                    meta["target"] = json!(format!("mods/{name}"));
                    meta["loader"] = json!("forge");
                    meta["gameVersion"] = json!("1.19.2");
                    meta["baseline"] = json!(maintenance::optional_hash(&disabled).unwrap());
                    rows.push(meta);
                    continue;
                }
            }
        }
        fs::copy(path, root.join("mods").join(name)).unwrap();
    }
    assert_eq!(rows.len(), 24);
    maintenance::write_pending(&draft, &json!(rows)).unwrap();
    let plan = maintenance::pending_plan(&draft).unwrap();
    let revision = plan["revision"].as_str().unwrap();
    for _ in 0..3 {
        let at = Instant::now();
        maintenance::validate(&root, &draft, revision).unwrap();
        println!(
            "validate {} + {}: {:?}",
            files.len() - rows.len(),
            rows.len(),
            at.elapsed()
        );
    }
    let at = Instant::now();
    maintenance::apply(&root, &draft, revision, |_| Ok(())).unwrap();
    println!("apply elapsed {:?}", at.elapsed());
    for r in rows {
        assert!(root.join(r["target"].as_str().unwrap()).is_file());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "set YLMCL_QA_PAYLOAD to a large, redistributable or local test file"]
fn measure_asset_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("server");
    let data = tmp.path().join("mgr");
    fs::create_dir(&data).unwrap();
    fs::create_dir_all(root.join("world/pokemon")).unwrap();
    fs::create_dir_all(root.join("config/cobblemon")).unwrap();
    fs::write(
        root.join("config/cobblemon/main.json"),
        r#"{"storageFormat":"nbt"}"#,
    )
    .unwrap();
    fs::write(root.join("world/level.dat"), "world").unwrap();
    fs::write(root.join("world/pokemon/test.dat"), "old").unwrap();
    let id = "a".repeat(32);
    worldpoints::capture(&data, &root, &json!({"requestId":id})).unwrap();
    fs::write(root.join("world/pokemon/test.dat"), "new").unwrap();
    let payload = PathBuf::from(std::env::var_os("YLMCL_QA_PAYLOAD").unwrap());
    let size = fs::copy(payload, root.join("world/unrelated.bin")).unwrap();
    let at = Instant::now();
    let r=worldpoints::apply(&data,&root,&json!({"requestId":"b".repeat(32),"point":id,"restoreParts":{"world":false,"pokemon":true,"balance":false}})).unwrap();
    println!("asset restore {:?}", at.elapsed());
    let list = worldpoints::list(&data).unwrap();
    let safety = list["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == r["safety"])
        .unwrap();
    println!(
        "safety logical={} packed={} files={}",
        safety["logicalBytes"], safety["addedPackedBytes"], safety["fileCount"]
    );
    assert_eq!(
        fs::metadata(root.join("world/unrelated.bin"))
            .unwrap()
            .len(),
        size
    );
    let out = tmp.path().join("out");
    worldpoints::restore(&data, &json!({"point":r["safety"]}), &out).unwrap();
    assert_eq!(
        fs::read(out.join("world/pokemon/test.dat")).unwrap(),
        b"new"
    );
}

#[test]
#[ignore = "YLMCL_QA_PAYLOAD: isolated large file for full and incremental snapshots"]
fn measure_snapshots() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("server");
    let store = t.path().join("store");
    let dir = t.path().join("manager");
    fs::create_dir_all(root.join("config")).unwrap();
    fs::create_dir_all(root.join("world/region")).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::write(root.join("world/level.dat"), b"same").unwrap();
    fs::copy(
        std::env::var_os("YLMCL_QA_PAYLOAD").unwrap(),
        root.join("world/region/payload"),
    )
    .unwrap();
    for i in 0..600 {
        fs::write(root.join(format!("config/{i}.json")), b"{}").unwrap();
    }
    for i in 0..4000 {
        fs::write(root.join(format!("world/region/{i}.dat")), b"chunk").unwrap();
    }
    for round in 0..4 {
        let start = Instant::now();
        let row = crate::backup::backup(&root, &store).unwrap();
        println!(
            "snapshot {round} {:?} reused={}",
            start.elapsed(),
            row["hardlinkedFiles"]
        );
        if round == 3 {
            let scope = serde_json::from_value(json!({"world":false,"config":true})).unwrap();
            let id = row["id"].as_str().unwrap();
            let p = crate::rollback::preview(&root, &store, id, scope).unwrap();
            assert_eq!(p["count"], 600);
            let start = Instant::now();
            crate::rollback::apply(&root, &dir, &store, id, scope, p["token"].as_str().unwrap())
                .unwrap();
            println!("restore 600 configurations {:?}", start.elapsed());
        }
    }
}
