use super::*;

#[test]
#[ignore = "set YLMCL_BENCH_ROOTS to absolute folders for a read-only local measurement"]
fn profile_version_walk() {
    use std::thread;
    let roots: Vec<_> =
        std::env::split_paths(&std::env::var_os("YLMCL_BENCH_ROOTS").unwrap()).collect();
    assert!(!roots.is_empty() && roots.iter().all(|p| local_absolute(p) && ordinary_path(p)));
    let task = ScanTask::new("measurement".into(), true);
    let threads: usize = std::env::var("YLMCL_BENCH_THREADS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| walk::workers(8));
    assert!((1..=32).contains(&threads));
    let mut v = Visit::new(&task, vec![], 0);
    let started = Instant::now();
    let (first, elapsed) = thread::scope(|s| {
        let monitor = s.spawn(|| {
            loop {
                {
                    let p = task.progress.lock().unwrap();
                    if !p.report.locations.is_empty() {
                        return Some(started.elapsed().as_secs_f64() * 1000.);
                    }
                    if p.state.is_terminal() {
                        return None;
                    }
                }
                thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        if std::env::var_os("YLMCL_BENCH_NO_QUICK").is_none() {
            quick::pass(&mut v, Some(&roots));
        }
        if std::env::var_os("YLMCL_BENCH_QUICK_ONLY").is_none() {
            walk::all(&v, roots, threads);
        }
        let total = v.finish();
        let elapsed = started.elapsed().as_secs_f64() * 1000.;
        task.finish(VersionScanState::Completed, None, total);
        (monitor.join().unwrap(), elapsed)
    });
    let s = task.game_status();
    let ids: Vec<_> = s
        .scan
        .candidates
        .iter()
        .map(|p| super::super::pool_id_for_root(p))
        .collect();
    let evidence: Vec<_> = s
        .report
        .locations
        .iter()
        .map(|v| {
            (
                super::super::pool_id_for_root(&v.root),
                v.layout,
                v.versions,
                v.review,
            )
        })
        .collect();
    println!(
        "DISC={}",
        serde_json::json!({"threads":threads,"visited":s.scan.directories_visited,"ms":elapsed,"first":first,"candidates":ids.len(),"evidence":evidence,"found":s.report.locations.len(),"ids":ids,"issues":s.scan.issues.len(),"skipped":s.report.pruned,"unreadable":s.report.unreadable,"links":s.report.links_skipped})
    );
}

use crate::{AppConfig, AppService};
use tempfile::TempDir;
use ylmcl_contract::{GameLayout, GameSearchStatus};

fn write(path: &Path, data: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}
fn standard(path: &Path) {
    write(
        &path.join("versions/1.20.1/1.20.1.json"),
        r#"{"id":"1.20.1","type":"release","mainClass":"net.minecraft.client.main.Main"}"#,
    );
    write(&path.join("versions/1.20.1/1.20.1.jar"), "fixture");
}
fn service(data: &Path) -> AppService {
    AppService::new(AppConfig {
        data_dir: Some(data.to_owned()),
        ..Default::default()
    })
    .unwrap()
}
fn search_folder(service: &AppService, root: &Path) -> GameSearchStatus {
    let start = service
        .start_game_search(GameSearchRequest::Folder {
            root: root.to_owned(),
        })
        .unwrap();
    let until = Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let status = service.game_search_status(&start.scan_id).unwrap();
        if status.scan.state.is_terminal() {
            return status;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
}
#[test]
fn test_tree_markers_apply_to_broad_passes_but_do_not_take_away_folder_access() {
    let t = TempDir::new().unwrap();
    let root = t.path().join("locations");
    let marked = root.join("Minecraft-verify");
    let sibling = root.join("archive/test/backup/玩家");
    let sub = marked.join("nested/.minecraft");
    standard(&marked);
    standard(&sub);
    standard(&sibling);
    write(&marked.join(".ylmcl-test-root"), "");
    let task = ScanTask::new("area".into(), true);
    let mut visit = Visit::new(&task, vec![], 0);
    quick::pass(&mut visit, Some(std::slice::from_ref(&root)));
    assert!(task.game_status().report.locations.is_empty());
    walk::all(&visit, vec![root.clone()], 2);
    let locations = task.game_status().report.locations;
    assert_eq!(locations.len(), 1);
    assert_eq!(locations[0].root, sibling);
    let app = service(&t.path().join("owner"));
    assert_eq!(search_folder(&app, &marked).report.locations.len(), 2);
    app.set_version_discovery_exclusions(vec![sub]).unwrap();
    let request = search_folder(&app, &marked);
    assert_eq!(request.report.locations.len(), 1);
    assert_eq!(request.report.locations[0].root, marked);
}

#[test]
fn a_folder_named_like_the_marker_is_still_a_folder() {
    let t = TempDir::new().unwrap();
    let game = t.path().join("user");
    standard(&game);
    fs::create_dir(game.join(".ylmcl-test-root")).unwrap();
    let task = ScanTask::new("area".into(), true);
    let visit = Visit::new(&task, vec![], 0);
    walk::all(&visit, vec![game.clone()], 1);
    assert_eq!(task.game_status().report.locations[0].root, game);
}

#[test]
fn distinguishes_native_versions_foreign_profiles_and_content_without_registering() {
    let t = TempDir::new().unwrap();
    let data = t.path().join("owner");
    let root = t.path().join("selected");
    let app = service(&data);
    let deep =
        root.join("assets/自定义/甲/乙/丙/丁/世界/归档/一/二/三/四/五/六/七/八/版本/.minecraft");
    standard(&deep);
    let partial = root.join("配置/继承版本");
    write(
        &partial.join("versions/game/game.json"),
        r#"{"id":"game","inheritsFrom":"1.21.4"}"#,
    );
    let prism = root.join("第三方/MultiMC/instances/夜航");
    write(
        &prism.join("instance.cfg"),
        "name=夜航\nPreLaunchCommand=never-run",
    );
    write(
        &prism.join("mmc-pack.json"),
        r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.7.10"}]}"#,
    );
    let curse = root.join("Dunes");
    write(
        &curse.join("minecraftinstance.json"),
        r#"{"gameVersion":"1.19.2","baseModLoader":{"name":"fabric"},"name":"North"}"#,
    );
    let atl = root.join("ATL");
    write(
        &atl.join("instance.json"),
        r#"{"id":"1.18.1","launcher":{"name":"Cove","pack":"Coral"}}"#,
    );
    let mr = root.join("Launcher/profiles/Bay");
    write(&root.join("Launcher/app.db"), "never parse this");
    fs::create_dir_all(mr.join("mods")).unwrap();
    let old = root.join("portable/profiles/mist");
    write(
        &old.join("profile.json"),
        r#"{"metadata":{"name":"雨林","loader":"forge","game_version":"1.16.5"}}"#,
    );
    fs::create_dir_all(old.join("saves")).unwrap();
    let content = root.join("no launcher");
    for game in [&content, &prism.join(".minecraft")] {
        fs::create_dir_all(game.join("saves")).unwrap();
        fs::create_dir_all(game.join("resourcepacks")).unwrap();
        write(&game.join("options.txt"), "do not read player settings");
    }
    // No evidence from a directory name alone, general application JSON, or
    // an exported manifest missing launcher metadata.
    fs::create_dir_all(root.join("fake/.minecraft/versions/almost")).unwrap();
    write(&root.join("false/versions/a/a.json"), r#"{"id":"a"}"#);
    write(&root.join("fake/instance.json"), r#"{"name":"game"}"#);
    write(
        &root.join("fake/mmc-pack.json"),
        r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1"}]}"#,
    );
    write(&root.join("fake/profile.json"), r#"{"name":"unrelated"}"#);
    write(
        &root.join("fake/minecraftinstance.json"),
        r#"{"gameVersion":"1.12.2"}"#,
    );
    standard(&root.join("node_modules/a"));
    standard(&root.join("excluded/a"));
    standard(&t.path().join("other disk"));
    app.set_version_discovery_exclusions(vec![root.join("excluded")])
        .unwrap();
    let before = fs::read(data.join("version-pools.json")).unwrap();
    let s = search_folder(&app, &root);
    assert_eq!(s.scan.state, VersionScanState::Completed);
    assert_eq!(s.report.locations.len(), 8, "{:?}", s.report.locations);
    assert_eq!(s.scan.candidates.len(), 2);
    for (dir, layout, version) in [
        (&deep, GameLayout::Versions, Some("1.20.1")),
        (&partial, GameLayout::Versions, Some("1.21.4")),
        (&prism, GameLayout::Prism, Some("1.7.10")),
        (&curse, GameLayout::CurseForge, Some("1.19.2")),
        (&atl, GameLayout::AtLauncher, Some("1.18.1")),
        (&mr, GameLayout::Modrinth, None),
        (&old, GameLayout::Modrinth, Some("1.16.5")),
        (&content, GameLayout::GameData, None),
    ] {
        let found = s.report.locations.iter().find(|v| &v.root == dir).unwrap();
        assert_eq!(found.layout, layout);
        assert_eq!(found.minecraft.as_deref(), version);
    }
    assert_eq!(fs::read(data.join("version-pools.json")).unwrap(), before);
    assert!(app.list_instances().unwrap().instances.is_empty());
    for target in [prism, root.join("excluded/a"), t.path().join("other disk")] {
        assert!(
            app.accept_game_search_result(&s.scan.scan_id, target)
                .is_err()
        );
    }
    let pool = app
        .accept_game_search_result(&s.scan.scan_id, deep.clone())
        .unwrap();
    assert_eq!(pool.pool.root, deep);
    assert!(pool.versions[0].instance_id.is_some());
    assert_eq!(
        fs::read_to_string(deep.join("versions/1.20.1/1.20.1.jar")).unwrap(),
        "fixture"
    );
    assert_eq!(search_folder(&app, &root).scan.candidates, [partial]);
}

#[test]
fn replacing_the_directory_or_its_version_store_invalidates_the_result() {
    let t = TempDir::new().unwrap();
    let app = service(&t.path().join("launcher"));
    let parent = t.path().join("selected");
    let game = parent.join("store");
    standard(&game);
    let first = search_folder(&app, &parent);
    fs::rename(game.join("versions"), t.path().join("held-versions")).unwrap();
    standard(&game);
    assert!(
        app.accept_game_search_result(&first.scan.scan_id, game.clone())
            .is_err()
    );
    let second = search_folder(&app, &parent);
    assert!(
        app.accept_game_search_result(&first.scan.scan_id, game.clone())
            .is_err()
    );
    fs::rename(&game, t.path().join("held-game")).unwrap();
    standard(&game);
    assert!(
        app.accept_game_search_result(&second.scan.scan_id, game)
            .is_err()
    );
    assert!(app.list_version_pools().unwrap().pools.is_empty());
}

#[test]
fn scopes_are_explicit_and_never_expand_an_empty_selection() {
    assert!(validate(GameSearchRequest::Disks { roots: vec![] }).is_err());
    assert!(
        validate(GameSearchRequest::Disks {
            roots: vec![PathBuf::from("not-a-disk")]
        })
        .is_err()
    );
    assert!(
        validate(GameSearchRequest::Folder {
            root: "relative".into()
        })
        .is_err()
    );
    let root = TempDir::new().unwrap();
    let a = root.path().join("a");
    let b = root.path().join("b");
    standard(&a.join(".minecraft"));
    standard(&b.join(".minecraft"));
    let task = ScanTask::new("scoped".into(), true);
    volumes(&task, vec![a.clone()], vec![], 0);
    assert_eq!(task.status().candidates, [a.join(".minecraft")]);
    assert!(task.cancel());
    let visited = volumes(&task, vec![b], vec![], 0);
    assert_eq!(visited, 0);
    task.finish(VersionScanState::Completed, None, visited);
    assert_eq!(task.status().state, VersionScanState::Cancelled);
    assert_eq!(task.status().candidates, [a.join(".minecraft")]);
}

#[test]
fn ignores_large_or_unrelated_metadata_and_reports_a_damaged_store() {
    let t = TempDir::new().unwrap();
    let root = t.path().join("test");
    let app = service(&t.path().join("data"));
    let large = root.join("massive");
    fs::create_dir_all(&large).unwrap();
    fs::File::create(large.join("instance.json"))
        .unwrap()
        .set_len(8 * 1024 * 1024)
        .unwrap();
    let bad = root.join("damaged");
    write(&bad.join("versions/C/C.json"), "!");
    write(&bad.join("versions/C/C.jar"), "fixture");
    let found = search_folder(&app, &root);
    assert_eq!(found.report.locations.len(), 1);
    assert_eq!(found.report.locations[0].layout, GameLayout::GameData);
    assert!(found.report.locations[0].review);
    assert!(found.scan.candidates.is_empty());
}

#[cfg(unix)]
#[test]
fn child_and_version_links_do_not_escape_the_search() {
    use std::os::unix::fs::symlink;
    let t = TempDir::new().unwrap();
    let root = t.path().join("chosen");
    let app = service(&t.path().join("profile"));
    let outside = t.path().join("elsewhere");
    standard(&outside);
    write(&root.join("options.txt"), "");
    symlink(&outside, root.join("elsewhere")).unwrap();
    symlink(outside.join("versions"), root.join("versions")).unwrap();
    symlink(&root, root.join("loop")).unwrap();
    let status = search_folder(&app, &root);
    assert!(status.scan.candidates.is_empty());
    assert_eq!(
        status.report.locations[0].layout,
        GameLayout::IndirectVersions
    );
    assert_eq!(status.report.links_skipped, 3);
    assert!(
        validate(GameSearchRequest::Folder {
            root: root.join("elsewhere")
        })
        .is_err()
    );
}

#[test]
fn incremental_locations_match_complete_scan_even_after_coalescing() {
    let task = ScanTask::new("incremental".into(), false);
    task.set_request(Some(GameSearchRequest::Common));
    let mut received = vec![];
    for index in 0..161 {
        let layout = if index % 3 == 0 {
            GameLayout::Prism
        } else {
            GameLayout::Versions
        };
        let item = GameLocation {
            root: PathBuf::from(format!("game-{index}")),
            layout,
            name: None,
            minecraft: None,
            versions: 1,
            review: false,
        };
        // Exercise the snapshot without walking a real installation.
        task.progress.lock().unwrap().report.locations.push(item);
        if index % 19 == 0 {
            let part = task.update_since(received.len()).unwrap();
            assert!(part.scan.candidates.is_empty());
            received.extend(part.report.locations);
            assert!(task
                .update_since(received.len())
                .unwrap()
                .report
                .locations
                .is_empty());
        }
    }
    task.finish(VersionScanState::Completed, None, 1234);
    let last = task.update_since(received.len()).unwrap();
    assert!(last.scan.state.is_terminal());
    received.extend(last.report.locations);
    let full = task.game_status();
    assert_eq!(received, full.report.locations);
    assert_eq!(full.scan.candidates.len(), 107);
    assert_eq!(full.scan, task.status());
    assert!(task.update_since(162).is_err());
}
