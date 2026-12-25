//! Replaces only the system folder picker in the opt-in replay profile.
//! Every path below is created here. No local account or external game.
use std::fs;

pub(super) fn example(player: bool) -> gpui_kit::Result<Option<tempfile::TempDir>> {
    if !player || std::env::var("YLMCL_REPLAY_LIBRARY").as_deref() != Ok("recovery") {
        return Ok(None);
    }
    let root = tempfile::Builder::new().prefix("ylmcl-games-").tempdir()?;
    fs::write(root.path().join(".ylmcl-test-root"), [])?;
    let write = |path: &str, data: &str| -> std::io::Result<()> {
        let p = root.path().join(path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, data)
    };
    for (name, version, complete) in [
        ("白桦林", "1.21.1", true),
        ("旧硬盘/夜航", "1.20.1", false),
        ("备份/海岛工坊", "1.12.2", true),
    ] {
        let folder = format!("{name}/.minecraft/versions/{version}/{version}");
        write(&format!("{folder}.json"),&serde_json::json!({"id":version,"type":"release","mainClass":"net.minecraft.client.main.Main"}).to_string())?;
        if complete {
            write(&format!("{folder}.jar"), "non-executable fixture")?;
        }
    }
    let config = if std::env::var("YLMCL_REPLAY_PRISM").as_deref() == Ok("command") {
        "name=苔原\nOverrideCommands=true\nWrapperCommand=nonexistent-fixture-only"
    } else {
        "name=苔原\nOverrideMemory=true\nMaxMemAlloc=6144\nOverrideJavaArgs=true\nJvmArgs=-Dfixture.private=do-not-show\nOverrideJavaLocation=false\nJavaPath=ignored"
    };
    write("Prism/instances/苔原/instance.cfg", config)?;
    write(
        "Prism/instances/苔原/.minecraft/mods/local.jar",
        "fixture only",
    )?;
    write(
        "Prism/instances/苔原/.minecraft/config/weather.toml",
        "snow=true",
    )?;
    write(
        "Prism/instances/苔原/.minecraft/saves/夜幕/level.dat",
        "world",
    )?;
    write("Prism/instances/苔原/.minecraft/logs/latest.log", "skip")?;
    write(
        "Prism/instances/苔原/mmc-pack.json",
        r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.20.4"}]}"#,
    )?;
    write(
        "CurseForge/绿野/minecraftinstance.json",
        r#"{"gameVersion":"1.19.2","name":"绿野","baseModLoader":{"name":"forge"}}"#,
    )?;
    write("远行者/options.txt", "")?;
    fs::create_dir_all(root.path().join("远行者/saves"))?;
    fs::create_dir_all(root.path().join("远行者/resourcepacks"))?;
    // A build product with the same two directory names is not a version.
    write("unrelated/versions/fake/fake.json", r#"{"id":"fake"}"#)?;
    Ok(Some(root))
}
