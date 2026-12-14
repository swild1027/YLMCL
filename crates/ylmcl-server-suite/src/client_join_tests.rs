use super::*;
use std::{
    process::Command,
    time::{Duration, Instant},
};

fn fixture_java(tmp: &Path, root: &Path) -> PathBuf {
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap());
    let tool = |name: &str| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let witness = tmp.join("ReadyWitness.java");
    fs::write(&witness, r#"public class ReadyWitness {
        public static void main(String[] args) throws Exception {
            // Timeout bounds test cleanup even if the harness dies abruptly.
            new Thread(() -> { try { Thread.sleep(12000); } catch (Exception e) {} System.exit(0); }).start();
            var props=new java.util.Properties();
            try(var in=java.nio.file.Files.newInputStream(java.nio.file.Path.of("server.properties"))){props.load(in);}
            var socket=new java.net.ServerSocket(Integer.parseInt(props.getProperty("server-port")),4,java.net.InetAddress.getByName("127.0.0.1"));
            System.out.println("[Server thread/INFO]: Done (0.01s)! For help, type help");
            var input = new java.io.BufferedReader(new java.io.InputStreamReader(System.in));
            for (String line; (line = input.readLine()) != null;) if (line.equals("stop")) System.exit(0);
        }
    }"#).unwrap();
    assert!(Command::new(tool("javac"))
        .arg(&witness)
        .status()
        .unwrap()
        .success());
    let mut jar = zip::ZipWriter::new(fs::File::create(root.join("fixture.jar")).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    jar.start_file("META-INF/MANIFEST.MF", options).unwrap();
    jar.write_all(b"Manifest-Version: 1.0\nMain-Class: ReadyWitness\n\n")
        .unwrap();
    jar.start_file("ReadyWitness.class", options).unwrap();
    jar.write_all(&fs::read(tmp.join("ReadyWitness.class")).unwrap())
        .unwrap();
    jar.finish().unwrap();
    tool("java")
}

#[test]
fn client_links_save_is_scoped_and_rejects_a_stale_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("server.properties"), "server-port=25566\n").unwrap();
    let svc = Service::new(data);
    let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let id = &row["id"];
    let read = || svc.dispatch(json!({"op":"preferences","id":id})).unwrap();
    let old = read();
    let mut latest = old.clone();
    latest["showBackups"] = false.into();
    svc.dispatch(json!({"op":"savePreferences","id":id,"preferences":latest}))
        .unwrap();
    let mut draft = old.clone();
    draft["clients"] = json!(["isolated-client"]);
    let request = json!({"op":"savePreferences","id":id,"preferences":draft,"expectedClients":old["clients"]});
    svc.dispatch(request.clone()).unwrap();
    assert_eq!(read()["clients"], draft["clients"]);
    assert_eq!(read()["showBackups"], false);
    assert!(svc.dispatch(request).unwrap_err().contains("别处更改"));
}

#[test]
#[ignore = "requires the JDK 17 fixture; starts a non-Minecraft test JVM"]
fn local_client_joins_only_the_ready_associated_run_and_its_startup_port() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    let java = fixture_java(tmp.path(), &root);
    let properties = root.join("server.properties");
    fs::write(&properties, "server-port=25566\n").unwrap();
    let svc = Service::new(data);
    let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let id = &row["id"];
    let status = || svc.dispatch(json!({"op":"status","id":id}));
    let join = |client: &str, generation: &Value, port: u16| {
        svc.dispatch(json!({
            "op":"clientJoinTarget","id":id,"client":client,"generation":generation,"port":port
        }))
    };
    assert!(join("linked", &json!("old"), 25566).is_err());
    svc.dispatch(json!({"op":"savePreferences","id":id,"expectedClients":[],"preferences":{"clients":["linked"]}})).unwrap();
    svc.dispatch(
        json!({"op":"start","id":id,"java":java,"jar":"fixture.jar","requestId":"01".repeat(16)}),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(6);
    let observed = loop {
        let s = status();
        if !s.as_ref().is_ok_and(|v| v["state"] == "starting") || Instant::now() >= deadline {
            break s;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    let result = (|| -> Result<_, String> {
        let observed = observed?;
        // An unrelated, recognizable JAR added after startup must not become the run's version.
        let mut extra = zip::ZipWriter::new(fs::File::create(root.join("next.jar")).unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        extra.start_file("META-INF/MANIFEST.MF", opt).unwrap();
        extra
            .write_all(b"Main-Class: net.minecraft.server.Main\n")
            .unwrap();
        extra.start_file("version.json", opt).unwrap();
        extra.write_all(br#"{"id":"1.21.1"}"#).unwrap();
        extra.finish().unwrap();
        let run = &observed["generation"];
        fs::write(properties, "server-port=25999\n").map_err(|e| e.to_string())?;
        Ok((
            observed.clone(),
            join("linked", run, 25566),
            join("linked", run, 25999),
            join("other", run, 25566),
            join("linked", &json!("previous"), 25566),
        ))
    })();
    svc.dispatch(json!({"op":"stop","id":id,"requestId":"02".repeat(16)}))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while status().is_ok_and(|s| s["state"] == "stopping") && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(40));
    }
    let (live, good, redirected, unrelated, stale) = result.unwrap();
    assert_eq!(live["state"], "running");
    assert_eq!(live["localPort"], 25566);
    let good = good.unwrap();
    assert_eq!(good["port"], 25566);
    assert!(good["version"].is_null());
    assert_eq!(inspect::inspect(&root).unwrap()["version"], "1.21.1");
    assert!(redirected.is_err());
    assert!(unrelated.is_err());
    assert!(stale.is_err());
    assert_eq!(status().unwrap()["state"], "stopped");
    assert!(join("linked", &live["generation"], 25566).is_err());
}

#[cfg(windows)]
#[test]
#[ignore = "requires the JDK 17 fixture; injects a Windows sharing error with only disposable files"]
fn an_unwritable_launch_projection_does_not_turn_a_live_jvm_into_a_failed_start() {
    use std::os::windows::fs::OpenOptionsExt;

    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    let java = fixture_java(tmp.path(), &root);
    fs::write(root.join("server.properties"), "server-port=25569\n").unwrap();
    let svc = Service::new(data.clone());
    let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let id = row["id"].as_str().unwrap();
    let dir = data.join("servers").join(id);
    let projection = dir.join("launch-evidence.json");
    store(&projection, &json!({"generation":"1234", "startedAt":42})).unwrap();
    let locked = fs::File::options()
        .read(true)
        .share_mode(3) // read/write sharing but no delete/atomic replacement
        .open(&projection)
        .unwrap();

    let start =
        json!({"op":"start","id":id,"java":java,"jar":"fixture.jar","requestId":"03".repeat(16)});
    let reply = svc.dispatch(start.clone());
    let status = || svc.dispatch(json!({"op":"status","id":id}));
    let until = Instant::now() + Duration::from_secs(6);
    let observed = loop {
        let current = status();
        if !current
            .as_ref()
            .is_ok_and(|value| value["state"] == "starting")
            || Instant::now() >= until
        {
            break current;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    // Status observes the live line; the durable receipt can finish later.
    let evidence_until = Instant::now() + Duration::from_secs(3);
    let evidence = loop {
        let record = svc.dispatch(json!({"op":"runEvidence","id":id}));
        if !record
            .as_ref()
            .is_ok_and(|value| value["readyAt"].is_null())
            || Instant::now() >= evidence_until
        {
            break record;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let replay = svc.dispatch(start.clone());
    fs::create_dir(dir.join("last-ready.json")).unwrap();
    let stopped = svc.dispatch(json!({"op":"stop","id":id,"requestId":"04".repeat(16)}));
    let lease_released = FileLease::try_acquire(&root.join(".ylmcl-server.lease"), false)
        .map(|lease| lease.is_some());
    let invalid = svc.dispatch(json!({
        "op":"start","id":id,"java":start["java"],"jar":"missing.jar","requestId":"05".repeat(16)
    }));
    let after_invalid = svc.dispatch(json!({"op":"runEvidence","id":id}));
    drop(locked);

    assert_eq!(read_optional(&projection).unwrap()["generation"], "1234");
    let observed = observed.unwrap();
    assert_eq!(observed["state"], "running", "the JDK fixture became ready");
    let reply = reply.expect("diagnostic projection failure must not fail a real JVM start");
    assert_eq!(reply["pid"], observed["pid"]);
    assert_eq!(reply["generation"], observed["generation"]);
    assert_eq!(replay.unwrap(), reply);
    let run = evidence.unwrap();
    assert_eq!(run["generation"], observed["generation"]);
    assert_eq!(run["pid"], observed["pid"]);
    assert!(run["readyAt"].as_u64().is_some());
    assert_eq!(stopped.unwrap()["state"], "stopped");
    assert!(
        lease_released.unwrap(),
        "stopping releases the runtime lease"
    );
    assert!(
        invalid.unwrap_err().contains("missing.jar"),
        "a missing launch target must still fail"
    );
    assert_eq!(after_invalid.unwrap(), run);
}

#[test]
fn managed_java_explicit_auto_survives_reread_and_jar_changes_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    fs::write(root.join("server.properties"), "server-port=25566").unwrap();
    let installed = tmp.path().join("original/bin/java.exe");
    fs::write(root.join(".ylmcl-server.json"),json!({"name":"fixture","version":"1.20.1","kind":"Vanilla","java":installed,"target":{"Jar":"fixture.jar"}}).to_string()).unwrap();
    let svc = Service::new(data);
    let row = svc.dispatch(json!({"op":"register","root":root})).unwrap();
    let id = &row["id"];
    let read = || svc.dispatch(json!({"op":"preferences","id":id})).unwrap();
    let save = |p: Value| svc.dispatch(json!({"op":"savePreferences","id":id,"preferences":p}));
    let mut p = read();
    assert_eq!(p["java"], json!(installed));
    let manual = tmp.path().join("other/bin/java.exe");
    p["java"] = json!(manual);
    save(p.clone()).unwrap();
    assert_eq!(read()["java"], json!(manual));
    p["java"] = Value::Null;
    save(p.clone()).unwrap();
    assert!(read()["java"].is_null());
    p["jar"] = "other.jar".into();
    assert!(save(p).is_err());
    assert_eq!(read()["jar"], "managed-server");
}
