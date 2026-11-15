//! Java commands use the same application inventory and durable tasks as native.
use std::path::PathBuf;
use ylmcl_app::{AppConfig, AppService};
use ylmcl_contract::{
    CommandError, DownloadRecipe, JavaCatalogRequest, JavaImageType, JavaInstallRequest,
};
const USAGE:&str="ylmcl-cli java list|scan|add|forget|catalog|install|remove --data-dir <DIR> [--path <JAVA>] [--major <N>] [--image-type jre|jdk] [--ea] [--release <ID>] [--json]";

pub async fn run(raw: &[String]) -> i32 {
    let mut data = None;
    let mut path = None;
    let mut major = None;
    let mut image_type = JavaImageType::Jre;
    let mut ea = false;
    let mut id = None;
    let mut json = false;
    let Some(action) = raw.first().map(String::as_str) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let parsed = (|| -> Result<(), String> {
        if !matches!(
            action,
            "list" | "scan" | "add" | "forget" | "catalog" | "install" | "remove"
        ) {
            return Err(USAGE.into());
        }
        let mut flags = raw[1..].iter();
        while let Some(flag) = flags.next() {
            match flag.as_str() {
                "--data-dir" => {
                    data = Some(PathBuf::from(flags.next().ok_or("missing --data-dir")?))
                }
                "--path" if matches!(action, "add" | "forget") => {
                    path = Some(PathBuf::from(flags.next().ok_or("missing --path")?))
                }
                "--major" if matches!(action, "catalog" | "install") => {
                    major = Some(
                        flags
                            .next()
                            .ok_or("missing --major")?
                            .parse::<i32>()
                            .map_err(|_| "invalid --major")?,
                    )
                }
                "--image-type" if matches!(action, "catalog" | "install") => {
                    image_type = match flags.next().map(String::as_str) {
                        Some("jre") => JavaImageType::Jre,
                        Some("jdk") => JavaImageType::Jdk,
                        _ => return Err("--image-type must be jre or jdk".into()),
                    }
                }
                "--ea" if matches!(action, "catalog" | "install") => ea = true,
                "--release" if matches!(action, "install" | "remove") => {
                    id = Some(flags.next().ok_or("missing --release")?.clone())
                }
                "--json" => json = true,
                _ => return Err(format!("unknown Java option {flag}")),
            }
        }
        if data.is_none() {
            return Err("--data-dir is required".into());
        }
        if matches!(action, "add" | "forget") && path.is_none() {
            return Err("--path is required".into());
        }
        if matches!(action, "catalog" | "install") && major.is_none() {
            return Err("--major is required".into());
        }
        if matches!(action, "install" | "remove") && id.is_none() {
            return Err("--release is required".into());
        }
        Ok(())
    })();
    if let Err(e) = parsed {
        eprintln!("{e}\n{USAGE}");
        return 2;
    }
    let data = data.unwrap();
    let service = match AppService::new(AppConfig {
        cache: Some(data.join("cache")),
        data_dir: Some(data),
        ..Default::default()
    }) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e.message);
            return 1;
        }
    };
    let result: Result<serde_json::Value, CommandError> = async {
        let catalog = JavaCatalogRequest {
            major: major.unwrap_or(0),
            image_type,
            early_access: ea,
        };
        match action {
            "list" | "scan" => {
                Ok(serde_json::to_value(service.java_inventory(action == "scan").await?).unwrap())
            }
            "add" => Ok(serde_json::to_value(service.add_java(path.unwrap()).await?).unwrap()),
            "forget" => {
                Ok(serde_json::to_value(service.forget_java(path.unwrap()).await?).unwrap())
            }
            "catalog" => Ok(serde_json::to_value(service.java_catalog(catalog).await?).unwrap()),
            "remove" => {
                service.remove_managed_java(id.unwrap()).await?;
                Ok(serde_json::json!({"removed":true}))
            }
            "install" => {
                let release = service
                    .java_catalog(catalog)
                    .await?
                    .into_iter()
                    .find(|r| Some(&r.id) == id.as_ref())
                    .ok_or_else(|| {
                        CommandError::invalid_argument("该发行版不在查询结果中，请重新选择。")
                    })?;
                let task =
                    service.start_download(DownloadRecipe::Java(JavaInstallRequest { release }))?;
                if let Some(token) = service.cancel_handle(&task.task_id) {
                    crate::install_ctrl_c_handler(&token);
                }
                let snapshot = service.wait_download(&task.task_id).await?;
                if let Some(error) = snapshot.error {
                    return Err(error);
                }
                if snapshot.state != ylmcl_contract::DownloadTaskState::Succeeded {
                    return Err(CommandError::new(
                        ylmcl_contract::ErrorCode::Cancelled,
                        "Java task did not complete",
                    ));
                }
                Ok(snapshot.result.unwrap_or(serde_json::Value::Null))
            }
            _ => unreachable!(),
        }
    }
    .await;
    let code = match result {
        Ok(value) => {
            if json {
                println!("{}", value)
            } else {
                println!("{}", serde_json::to_string_pretty(&value).unwrap())
            };
            0
        }
        Err(e) => {
            if json {
                println!("{}", serde_json::json!({"error":e}))
            } else {
                eprintln!("{}", e.message)
            };
            1
        }
    };
    let _ = service.shutdown().await;
    code
}
