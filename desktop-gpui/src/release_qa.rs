//! Only compiled into a development replay build with an isolated release channel.
use super::*;
use ylmcl_desktop_host::distribution::{self, Startup, Target};
pub fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(2);
    let action = args.next().unwrap().into_string().unwrap();
    let data = PathBuf::from(args.next().unwrap());
    if !data.is_absolute() || !data.join("qa-only").is_file() {
        return Err("QA profile required".into());
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let _entered = runtime.enter();
    let service =
        Arc::new(AppService::new(entry::profile_app_config(&data)).map_err(|e| e.message)?);
    let actual = env!("CARGO_PKG_VERSION");
    if action == "candidate" {
        if data.join("fail-before-ready").is_file() {
            std::fs::write(data.join("attempted"), "yes").unwrap();
            return Err("QA startup failure".into());
        }
        if data.join("slow-start").is_file() {
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
    if action == "recover-entry" {
        let Startup::Local(mut session) = distribution::recover_entry(&data, "0.1.0")? else {
            return Err("unexpected forward".into());
        };
        session.ready()?;
        std::fs::write(data.join("recovered"), "original").unwrap();
        return Ok(());
    }
    if action == "manage" {
        let Startup::Local(_session) = distribution::start(&data, actual, true, false, vec![])?
        else {
            return Err("unexpected forwarding".into());
        };
        let reply = ylmcl_desktop_host::suite::request(&data, serde_json::json!({"op":"hello"}))?;
        assert_eq!(reply["protocol"], 1);
        ylmcl_desktop_host::suite::request(&data, serde_json::json!({"op":"retireManager"}))?;
        return Ok(());
    }
    let current = if matches!(action.as_str(), "candidate" | "suite" | "local") {
        actual
    } else {
        "0.1.0"
    };
    if matches!(
        action.as_str(),
        "boot" | "candidate" | "busy" | "fallback" | "local" | "local-old"
    ) {
        let _busy = if action == "busy" {
            ylmcl_storage::FileLease::try_acquire(&data.join("native-desktop/activity.lease"), true)
                .unwrap()
        } else {
            None
        };
        let startup = distribution::start(
            &data,
            current,
            true,
            false,
            vec![
                "--qa-release".into(),
                "candidate".into(),
                data.clone().into_os_string(),
            ],
        )?;
        let Startup::Local(mut session) = startup else {
            return Ok(());
        };
        if matches!(action.as_str(), "local" | "local-old") {
            return ylmcl_desktop_host::suite_install::install(&data, &data.join("local.zip"))
                .map(drop);
        }
        if action == "fallback" {
            use ylmcl_desktop_host::suite_install;
            let result = suite_install::installed(&data);
            assert_eq!(result == Ok(true), suite_install::current(&data).is_ok());
            let message = result
                .map(|_| "compatible".to_owned())
                .unwrap_or_else(|e| e);
            std::fs::write(data.join("fallback.txt"), message).map_err(|e| e.to_string())?;
            return Ok(());
        }
        if action != "candidate" {
            return Err("old launcher retained".into());
        }
        if data.join("delay-ready").exists() {
            // Exercise the real parent deadline while the candidate owns
            // the activity lease. Never leave the fixture running indefinitely.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(85);
            std::fs::write(data.join("leasing"), "yes").unwrap();
            while data.join("delay-ready").exists() {
                if std::time::Instant::now() >= deadline {
                    return Err("QA candidate release timed out".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let workbench = Workbench::new(data.clone(), service, runtime.handle().clone());
        application()
            .with_quit_mode(QuitMode::Explicit)
            .with_assets(art::Art)
            .run(move |cx| {
                let _view = workbench
                    .open(
                        false,
                        |o| {
                            o.show = false;
                            o.focus = false;
                        },
                        cx,
                    )
                    .unwrap();
                if session.ready().is_ok() {
                    std::fs::write(data.join("ready"), actual).unwrap();
                }
                cx.quit()
            });
        return Ok(());
    }
    let target = match action.as_str() {
        "suite" | "coordinated" => Target::Suite,
        "launcher" => Target::Launcher,
        _ => return Err("invalid QA action".into()),
    };
    let offer = runtime.block_on(distribution::check(&service, &data, current, target))?;
    if offer.available() {
        runtime.block_on(distribution::download(&service, &data, &offer))?;
        distribution::confirm(&service, &data, &offer)?;
    }
    Ok(())
}
