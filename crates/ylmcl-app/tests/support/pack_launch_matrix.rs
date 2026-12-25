//! All local distribution adapters end at the same install and real JVM entry.
//! Mojang metadata and payloads are synthetic and served only on loopback.
use super::{config, manifest_document, MockServer};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::Command,
};
use ylmcl_app::{AppService, JobOutcome};
use ylmcl_contract::{ImportModpackRequest, LaunchRequest, StartInstallRequest};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        out.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

// A complete 1×1 GIF; the image reader determines MIME from the bytes.
const ICON: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02\x44\x01\x00\x3b";
const GAME_ICON: &str = "kubejs/config/packicon.png";

fn cases(
    profile: &Value,
    jar: &[u8],
    server: &MockServer,
    with_icon: bool,
) -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let mc = "1.20.1";
    let bundle = |entries: &[(&str, &[u8])], icon_name: &str| {
        let mut files = entries.to_vec();
        if with_icon {
            files.push((icon_name, ICON));
        }
        zip(&files)
    };
    let index = "hash-format='sha256'\nfiles=[]\n";
    let pack=format!("name='Fixture'\npack-format='packwiz:1.1.0'\n[index]\nfile='index.toml'\nhash-format='sha256'\nhash='{}'\n[versions]\nminecraft='{mc}'\n",ylmcl_storage::hash_bytes(index.as_bytes(),ylmcl_storage::HashAlgorithm::Sha256));
    let component = zip(&[(GAME_ICON, ICON)]);
    let ftb_files = with_icon.then(|| {
        json!({"path":"kubejs/config","name":"packicon.png",
        "url":server.url("/pack-icon"),"size":ICON.len(),"sha1":ylmcl_storage::sha1_hex(ICON)})
    });
    let solder_files = with_icon.then(|| json!({"name":"resources","version":"1","url":server.url("/configs.zip"),
        "md5":ylmcl_storage::hash_bytes(&component,ylmcl_storage::HashAlgorithm::Md5),"filesize":component.len()}));
    let atl = if with_icon {
        // ATLauncher's config URL is fixed by the official pack slug. Both declared artifacts
        // are prewarmed by verified content below, so this test never requires that CDN.
        let sha = ylmcl_storage::sha1_hex(&component);
        json!({"minecraft":mc,"version":"1","configs":{"filesize":component.len(),"sha1":sha},
            "mods":[{"file":"fixture.zip","type":"resourcepack","url":"packs/example/files/fixture.zip",
            "download":"server","client":true,"sha1":sha,"filesize":component.len()}]})
    } else {
        json!({"minecraft":mc,"version":"1","noConfigs":true,"mods":[]})
    };
    vec![
      ("mrpack","mrpack",bundle(&[("modrinth.index.json",json!({"formatVersion":1,"game":"minecraft","versionId":"1","name":"Fixture","files":[],"dependencies":{"minecraft":mc}}).to_string().as_bytes())],"modpack-icon.png")),
      ("curseforge","zip",bundle(&[("manifest.json",json!({"manifestType":"minecraftModpack","manifestVersion":1,"minecraft":{"version":mc,"recommendedRam":3072,"modLoaders":[]},"files":[],"overrides":"overrides"}).to_string().as_bytes())],"overrides/kubejs/config/packicon.png")),
      ("prism","zip",bundle(&[("example/mmc-pack.json",json!({"formatVersion":1,"components":[{"uid":"net.minecraft","version":mc}]}).to_string().as_bytes()),("example/instance.cfg",if with_icon { b"name=Fixture\niconKey=author\nOverrideJavaArgs=true\nJvmArgs=-Dylmcl.external.fixture=true\nOverrideMemory=true\nMaxMemAlloc=6144" } else { b"name=Fixture\nOverrideJavaArgs=false\nJvmArgs=-Dylmcl.external.fixture=true" })],"example/author.png")),
      ("hmcl","zip",bundle(&[("modpack.json",b"{}"),("minecraft/pack.json",json!({"jar":mc}).to_string().as_bytes())],"minecraft/kubejs/config/packicon.png")),
      ("mcbbs","zip",bundle(&[("mcbbs.packmeta",json!({"manifestType":"minecraftModpack","manifestVersion":2,"addons":[{"id":"game","version":mc}],"files":[]}).to_string().as_bytes())],"modpack-icon.png")),
      ("packwiz","zip",bundle(&[("pack.toml",pack.as_bytes()),("index.toml",index.as_bytes())],"modpack-icon.png")),
      ("ftb","json",json!({"status":"success","parent":1,"name":"fixture","targets":[{"name":"minecraft","type":"game","version":mc}],"files":ftb_files.into_iter().collect::<Vec<_>>()}).to_string().into_bytes()),
      ("solder","json",json!({"minecraft":mc,"mods":solder_files.into_iter().collect::<Vec<_>>()}).to_string().into_bytes()),
      ("atlauncher","json",atl.to_string().into_bytes()),
      ("client","zip",bundle(&[("versions/1.20.1/1.20.1.json",profile.to_string().as_bytes()),("versions/1.20.1/1.20.1.jar",jar)],GAME_ICON)),
    ]
}
#[tokio::test]
#[ignore = "requires YLMCL_COMPAT_JDK pointing to a JDK 17; mandatory in Windows CI"]
async fn all_distribution_adapters_start_a_real_jvm() {
    let jdk = PathBuf::from(
        std::env::var_os("YLMCL_COMPAT_JDK").expect("set YLMCL_COMPAT_JDK to a JDK 17"),
    );
    let temp = tempfile::tempdir().unwrap();
    let tool = |name: &str| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let status = Command::new(tool("javac"))
        .args(["--release", "17", "-d"])
        .arg(temp.path())
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/LaunchWitness.java"))
        .status()
        .unwrap();
    assert!(status.success());
    let jar = zip(&[(
        "LaunchWitness.class",
        &fs::read(temp.path().join("LaunchWitness.class")).unwrap(),
    )]);
    let server = MockServer::start().await;
    let profile = json!({"id":"1.20.1","type":"release","mainClass":"LaunchWitness","javaVersion":{"majorVersion":17},
      "arguments":{"game":["--gameDir","${game_directory}","--assetsDir","${assets_root}","--index","${assets_index_name}","--username","${auth_player_name}","--uuid","${auth_uuid}","--userType","${user_type}"],"jvm":["-cp","${classpath}"]},
      "downloads":{"client":{"url":server.url("/fixture.jar"),"sha1":ylmcl_storage::sha1_hex(&jar),"size":jar.len()}},
      "libraries":[],"assetIndex":{"id":"compat","url":server.url("/index"),"sha1":ylmcl_storage::sha1_hex(br#"{"objects":{}}"#),"size":14}});
    server.set("/manifest.json", manifest_document(&server, "1.20.1"));
    server.set("/version.json", profile.to_string());
    server.set("/fixture.jar", jar.clone());
    server.set("/index", br#"{"objects":{}}"#.to_vec());
    let component = zip(&[(GAME_ICON, ICON)]);
    server.set("/pack-icon", ICON.to_vec());
    server.set("/configs.zip", component.clone());
    let cache = temp.path().join("cache");
    let downloads = ylmcl_download::DownloadManager::new(Default::default()).unwrap();
    let cache_use = ylmcl_download::hold_cache_use(&cache, &Default::default())
        .await
        .unwrap();
    downloads
        .cache_artifact(
            &cache_use,
            &ylmcl_download::DownloadSpec::new(
                [server.url("/configs.zip")],
                ylmcl_storage::sha1_hex(&component),
                Some(component.len() as u64),
            ),
            Default::default(),
            std::time::Duration::from_secs(5),
            false,
        )
        .await
        .unwrap();
    drop(cache_use);
    let mut cfg = config(&server);
    cfg.cache = Some(cache);
    cfg.data_dir = Some(temp.path().join("data"));
    cfg.modrinth_api_url = server.base.clone();
    let app = AppService::new(cfg).unwrap();
    for (with_icon, redirected) in [(false, false), (true, false), (true, true)] {
        let root = if redirected {
            let parent = temp.path().join("游戏 实例");
            fs::create_dir(&parent).unwrap();
            Some(
                app.set_future_storage(ylmcl_app::storage_center::Area::Instances, Some(&parent))
                    .unwrap(),
            )
        } else {
            None
        };
        for (format, ext, bytes) in cases(&profile, &jar, &server, with_icon) {
            let path = temp.path().join(format!("{format}.{ext}"));
            fs::write(&path, &bytes).unwrap();
            let imported = app
                .import_modpack(ImportModpackRequest {
                    path: path.clone(),
                    name: Some(format!("{format}-{with_icon}-{redirected}")),
                    java: Some(tool("java")),
                    keep_repair_materials: None,
                    update_from: None,
                })
                .await
                .unwrap_or_else(|e| panic!("{format} import: {e}"));
            assert_eq!(
                imported.launch_notice.is_some(),
                format == "prism" && with_icon
            );
            if let Some(root) = &root {
                assert!(
                    imported.instance.game_dir.starts_with(root),
                    "{format} location"
                );
            }
            assert!(
                imported
                    .instance
                    .source
                    .id
                    .starts_with(&format!("{format}-")),
                "selected adapter: {format}"
            );
            let id = imported.instance.id;
            // The library can be visible before installing the game files.
            // A player may already have added a world or changed preferences.
            let writable = app.instance_directories(&id).unwrap().writable_dir;
            let protected = [
                "saves/测试岛/level.dat",
                "saves/测试岛/region/r.0.0.mca",
                "saves/测试岛/serverconfig/player.toml",
                "config/player-owned.toml",
                "options.txt",
            ];
            let marker = format!("user data for {id}");
            for name in protected {
                let target = writable.join(name);
                fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::File::create_new(&target).unwrap();
                fs::write(target, marker.as_bytes()).unwrap();
            }
            let check_assets = || {
                assert_eq!(fs::read(&path).unwrap(), bytes, "{format} original pack");
                for name in protected {
                    assert_eq!(
                        fs::read(writable.join(name)).unwrap(),
                        marker.as_bytes(),
                        "{format} {name}"
                    );
                }
            };
            let job = app
                .start_install(StartInstallRequest::for_instance(&id))
                .unwrap();
            let outcome = app.wait(&job.job_id).await.unwrap();
            assert!(
                matches!(outcome, JobOutcome::Succeeded { .. }),
                "{format} install: {outcome:?}"
            );
            check_assets();
            if let Some(review) = app.pack_repair_preview(&id).await.unwrap() {
                assert!(review.missing.is_empty(), "{format} unexpected repairs");
                let count = app
                    .repair_pack_members(&id, &review.plan_token, "asset-matrix")
                    .await
                    .unwrap();
                assert_eq!(count, 0, "{format} clean pack");
                check_assets();
            }
            let cover = app.version_cover(&id).unwrap();
            if with_icon {
                assert_eq!(
                    cover.kind,
                    ylmcl_contract::VersionCoverKind::PlayerImage,
                    "{format}: cover"
                );
                assert_eq!(
                    app.read_version_cover(&id, &cover.image_path.unwrap())
                        .unwrap(),
                    ICON,
                    "{format}: actual cover bytes"
                );
            } else {
                assert!(cover.image_path.is_none(), "{format}: no icon supplied");
                let game = &imported.instance.game_dir;
                let background =
                    game.join("packmenu/resources/assets/packmenu/textures/gui/background.png");
                fs::create_dir_all(background.parent().unwrap()).unwrap();
                fs::write(&background, ICON).unwrap();
                fs::create_dir_all(game.join("config")).unwrap();
                fs::write(game.join("config/packmenu.cfg"), "general {\nB:\"Folder Pack\"=true\n B:\"Draw Panorama\"=false\n}\nlogo {\nB:\"Enable Logo\"=false\n}\n").unwrap();
                assert!(
                    app.version_cover(&id).unwrap().image_path.is_none(),
                    "{format}: background is not a cover"
                );
                assert!(
                    app.read_version_cover(&id, &background).is_err(),
                    "{format}: unrelated artwork must not be served"
                );
            }
            // Exercise one real child, not just the preview or a -version probe.
            let tuned = format == "prism"
                && with_icon
                && ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"]
                    .iter()
                    .all(|n| std::env::var_os(n).is_none());
            let prior = app.launch_defaults().unwrap();
            if tuned {
                let mut profile = prior.clone();
                profile.memory = Some(ylmcl_contract::MemorySetting::Fixed { megabytes: 2048 });
                profile.gc = Some(ylmcl_contract::GcSetting::StandardG1);
                profile.jvm_arguments = Some(vec![
                    "-Dylmcl.test.tuning=true".into(),
                    "-XX:MaxHeapSize=4G".into(),
                ]);
                app.save_launch_defaults(profile, prior.clone()).unwrap();
            }
            let verify_hint = format == "curseforge"
                && ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"]
                    .iter()
                    .all(|n| std::env::var_os(n).is_none());
            if verify_hint {
                let preview = app.version_memory_preview(&id, None).unwrap();
                assert!(preview.reason.contains("3072"));
                assert!(preview.allocated_mb <= 3072);
            }
            let mut launch = LaunchRequest::new("", "");
            launch.instance_id = Some(id.clone());
            launch.wait = true;
            launch.timeout_ms = Some(30000);
            let report = app
                .launch(launch)
                .await
                .unwrap_or_else(|e| panic!("{format} launch: {e}"));
            assert_eq!(report.exit_code, Some(0), "{format} JVM exit");
            if verify_hint {
                let args = fs::read_to_string(report.game_dir.join("heap-witness.txt")).unwrap();
                let mb = app
                    .launch_attempts(&id)
                    .unwrap()
                    .into_iter()
                    .find(|a| a.session_id == report.session_id)
                    .unwrap()
                    .environment["内存额度"]
                    .parse::<i32>()
                    .unwrap();
                assert!(mb <= 3072);
                assert_eq!(
                    args,
                    format!("-Xmx{mb}M"),
                    "unexpected heap or forced collector"
                );
                println!("CurseForge: child verified author-based heap and no forced collector");
            }
            if tuned {
                assert_eq!(
                    fs::read_to_string(report.game_dir.join("tuning-witness.txt")).unwrap(),
                    "verified"
                );
                app.save_launch_defaults(prior, app.launch_defaults().unwrap())
                    .unwrap();
                println!("Prism: child verified heap, G1 and no forced periodic collection");
            }
            assert_eq!(
                fs::read_to_string(report.game_dir.join("compat-witness.txt")).unwrap(),
                "ok"
            );
            if format == "client" && !with_icon {
                for name in ["Builder_One", "ExplorerTwo"] {
                    let accounts = app.create_offline_account(name).unwrap();
                    let mut request = LaunchRequest::new("", "");
                    request.instance_id = Some(id.clone());
                    request.account_id = accounts.selected_account_id;
                    request.wait = true;
                    request.timeout_ms = Some(30000);
                    fs::rename(
                        report.game_dir.join("compat-witness.txt"),
                        report.game_dir.join(format!("before-{name}.txt")),
                    )
                    .unwrap();
                    let result = app.launch(request).await.unwrap();
                    assert_eq!(result.exit_code, Some(0));
                    let actual =
                        fs::read_to_string(result.game_dir.join("identity-witness.txt")).unwrap();
                    assert_eq!(
                        actual,
                        format!(
                            "{name}\n{}\nlegacy",
                            ylmcl_core::offline_uuid(name).replace('-', "")
                        )
                    );
                }
                app.clear_account_selection().unwrap();
                println!("two named offline identities verified by the same instance JVM");
                let read_settings = || {
                    app.version_settings(&ylmcl_contract::GetVersionSettingsRequest {
                        instance_id: id.clone(),
                    })
                    .unwrap()
                    .settings
                };
                let baseline = read_settings();
                let mut draft = baseline.clone();
                draft.auto_join_server = Some("normal-play.invalid:25565".into());
                let saved = app
                    .save_instance_launch_options(&id, &baseline, &draft)
                    .unwrap()
                    .settings;
                for (port, endpoint) in [
                    (Some(25566), "127.0.0.1:25566"),
                    (None, "normal-play.invalid:25565"),
                ] {
                    let mut request = LaunchRequest::for_instance(id.clone());
                    request.local_server_port = port;
                    request.wait = true;
                    request.timeout_ms = Some(30_000);
                    fs::remove_file(report.game_dir.join("compat-witness.txt")).unwrap();
                    let result = app.launch(request).await.unwrap();
                    assert_eq!(result.exit_code, Some(0));
                    assert_eq!(
                        fs::read_to_string(result.game_dir.join("connect-witness.txt")).unwrap(),
                        endpoint
                    );
                    assert_eq!(
                        read_settings(),
                        saved,
                        "a server test connection must not persist"
                    );
                }
                println!("loopback launch override and the unchanged ordinary endpoint verified by a real JVM");
            }
            check_assets();
            println!("{format} (icon={with_icon}, redirected={redirected}): cover, import, install, JVM arguments, asset index, working directory and natural exit verified");
        }
    }
}
