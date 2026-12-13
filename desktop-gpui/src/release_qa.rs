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
    let current = if action == "candidate" || action == "suite" {
        actual
    } else {
        "0.1.0"
    };
    if matches!(action.as_str(), "boot" | "candidate" | "busy") {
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
        if action != "candidate" {
            return Err("old launcher retained".into());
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
