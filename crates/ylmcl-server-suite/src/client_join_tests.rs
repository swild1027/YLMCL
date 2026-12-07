use super::*;
use std::{
    process::Command,
    time::{Duration, Instant},
};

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
    let jdk = PathBuf::from(std::env::var_os("YLMCL_COMPAT_JDK").unwrap());
    let tool = |name: &str| {
        jdk.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let java = tool("java");
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let root = tmp.path().join("server");
    fs::create_dir(&data).unwrap();
    fs::create_dir(&root).unwrap();
    let witness = tmp.path().join("ReadyWitness.java");
    fs::write(&witness, r#"public class ReadyWitness {
        public static void main(String[] args) throws Exception {
            // Timeout bounds test cleanup even if the harness dies abruptly.
            new Thread(() -> { try { Thread.sleep(12000); } catch (Exception e) {} System.exit(0); }).start();
            System.out.println("[Server thread/INFO]: Done (0.01s)! For help, type help");
            var input = new java.io.BufferedReader(new java.io.InputStreamReader(System.in));
            for (String line; (line = input.readLine()) != null;) if (line.equals("stop")) System.exit(0);
        }
    }"#).unwrap();
    assert!(
        Command::new(tool("javac"))
            .arg(&witness)
            .status()
            .unwrap()
            .success()
    );
    let mut jar = zip::ZipWriter::new(fs::File::create(root.join("fixture.jar")).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        (
            "META-INF/MANIFEST.MF",
            b"Manifest-Version: 1.0\nMain-Class: ReadyWitness\n\n".to_vec(),
        ),
        (
            "ReadyWitness.class",
            fs::read(tmp.path().join("ReadyWitness.class")).unwrap(),
        ),
    ] {
        jar.start_file(name, options).unwrap();
        jar.write_all(&bytes).unwrap();
    }
    jar.finish().unwrap();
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
    assert_eq!(good.unwrap()["port"], 25566);
    assert!(redirected.is_err());
    assert!(unrelated.is_err());
    assert!(stale.is_err());
    assert_eq!(status().unwrap()["state"], "stopped");
    assert!(join("linked", &live["generation"], 25566).is_err());
}
