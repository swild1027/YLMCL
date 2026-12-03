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

fn manifest(name: &str, doc: Value) -> Vec<u8> {
    zip(&[(name, doc.to_string().as_bytes())])
}

fn cases(profile: &Value, jar: &[u8]) -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let mc = "1.20.1";
    let index = "hash-format='sha256'\nfiles=[]\n";
    let pack=format!("name='Fixture'\npack-format='packwiz:1.1.0'\n[index]\nfile='index.toml'\nhash-format='sha256'\nhash='{}'\n[versions]\nminecraft='{mc}'\n",ylmcl_storage::hash_bytes(index.as_bytes(),ylmcl_storage::HashAlgorithm::Sha256));
    vec![
      ("mrpack","mrpack",manifest("modrinth.index.json",json!({"formatVersion":1,"game":"minecraft","versionId":"1","name":"Fixture","files":[],"dependencies":{"minecraft":mc}}))),
      ("curseforge","zip",manifest("manifest.json",json!({"manifestType":"minecraftModpack","manifestVersion":1,"minecraft":{"version":mc,"modLoaders":[]},"files":[],"overrides":"overrides"}))),
      ("prism","zip",zip(&[("example/mmc-pack.json",json!({"formatVersion":1,"components":[{"uid":"net.minecraft","version":mc}]}).to_string().as_bytes()),("example/instance.cfg",b"name=Fixture")])),
      ("hmcl","zip",zip(&[("modpack.json",b"{}"),("minecraft/pack.json",json!({"jar":mc}).to_string().as_bytes())])),
      ("mcbbs","zip",manifest("mcbbs.packmeta",json!({"manifestType":"minecraftModpack","manifestVersion":2,"addons":[{"id":"game","version":mc}],"files":[]}))),
      ("packwiz","zip",zip(&[("pack.toml",pack.as_bytes()),("index.toml",index.as_bytes())])),
      ("ftb","json",json!({"status":"success","parent":1,"name":"fixture","targets":[{"name":"minecraft","type":"game","version":mc}],"files":[]}).to_string().into_bytes()),
      ("solder","json",json!({"minecraft":mc,"mods":[]}).to_string().into_bytes()),
      ("atlauncher","json",json!({"minecraft":mc,"version":"1","noConfigs":true,"mods":[]}).to_string().into_bytes()),
      ("client","zip",zip(&[("versions/1.20.1/1.20.1.json",profile.to_string().as_bytes()),("versions/1.20.1/1.20.1.jar",jar)])),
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
      "arguments":{"game":["--gameDir","${game_directory}","--assetsDir","${assets_root}","--index","${assets_index_name}"],"jvm":["-cp","${classpath}"]},
      "downloads":{"client":{"url":server.url("/fixture.jar"),"sha1":ylmcl_storage::sha1_hex(&jar),"size":jar.len()}},
      "libraries":[],"assetIndex":{"id":"compat","url":server.url("/index"),"sha1":ylmcl_storage::sha1_hex(br#"{"objects":{}}"#),"size":14}});
    server.set("/manifest.json", manifest_document(&server, "1.20.1"));
    server.set("/version.json", profile.to_string());
    server.set("/fixture.jar", jar.clone());
    server.set("/index", br#"{"objects":{}}"#.to_vec());
    let mut cfg = config(&server);
    cfg.data_dir = Some(temp.path().join("data"));
    cfg.modrinth_api_url = server.base.clone();
    let app = AppService::new(cfg).unwrap();
    for (format, ext, bytes) in cases(&profile, &jar) {
        let path = temp.path().join(format!("{format}.{ext}"));
        fs::write(&path, bytes).unwrap();
        let imported = app
            .import_modpack(ImportModpackRequest {
                path,
                name: Some(format.into()),
                java: Some(tool("java")),
                keep_repair_materials: None,
                update_from: None,
            })
            .await
            .unwrap_or_else(|e| panic!("{format} import: {e}"));
        assert!(
            imported
                .instance
                .source
                .id
                .starts_with(&format!("{format}-")),
            "selected adapter: {format}"
        );
        let id = imported.instance.id;
        let job = app
            .start_install(StartInstallRequest::for_instance(&id))
            .unwrap();
        let outcome = app.wait(&job.job_id).await.unwrap();
        assert!(
            matches!(outcome, JobOutcome::Succeeded { .. }),
            "{format} install: {outcome:?}"
        );
        let mut launch = LaunchRequest::new("", "");
        launch.instance_id = Some(id);
        launch.wait = true;
        launch.timeout_ms = Some(30000);
        let report = app
            .launch(launch)
            .await
            .unwrap_or_else(|e| panic!("{format} launch: {e}"));
        assert_eq!(report.exit_code, Some(0), "{format} JVM exit");
        assert_eq!(
            fs::read_to_string(report.game_dir.join("compat-witness.txt")).unwrap(),
            "ok"
        );
        println!("{format}: import, install, JVM arguments, asset index, working directory and natural exit verified");
    }
}
