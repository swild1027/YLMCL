use std::{collections::BTreeMap, path::PathBuf};
use ylmcl_app::{AppConfig, AppService, SharingAction};
use ylmcl_cli::{EXIT_ARGS, EXIT_INSTALL, EXIT_OK};

const USAGE: &str = "ylmcl-cli sharing status|enable|disable|drain|collect --data-dir DIR
ylmcl-cli sharing deploy --data-dir DIR --left INSTANCE --right INSTANCE [--archive ORIGINAL.zip]
ylmcl-cli sharing leave --data-dir DIR --instance INSTANCE
ylmcl-cli sharing detach --data-dir DIR --instance INSTANCE --file RELATIVE_PATH [--keep-changed]
ylmcl-cli sharing repair --data-dir DIR --instance INSTANCE --file RELATIVE_PATH [--archive ORIGINAL_FILE_OR_PACK] [--keep-changed]
ylmcl-cli sharing resume --data-dir DIR --instance INSTANCE
明确启用的 NTFS 试点。disable 立即停止新增；leave 每次最多独立化 16 项，可重复。";

fn parse(args: &[String]) -> Result<(PathBuf, SharingAction), String> {
    let operation = args.first().ok_or_else(|| "缺少共享操作".to_owned())?;
    let mut options = BTreeMap::new();
    let mut keep = false;
    let mut remaining = args[1..].iter();
    while let Some(flag) = remaining.next() {
        match flag.as_str() {
            "--keep-changed" if !keep => keep = true,
            "--data-dir" | "--left" | "--right" | "--archive" | "--instance" | "--file" => {
                let value = remaining
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with("--"))
                    .ok_or_else(|| format!("{flag} 缺少值"))?;
                if options.insert(flag.as_str(), value.clone()).is_some() {
                    return Err(format!("重复参数 {flag}"));
                }
            }
            _ => return Err(format!("未知或重复参数 {flag}")),
        }
    }
    let mut need = |flag: &str| options.remove(flag).ok_or_else(|| format!("缺少 {flag}"));
    let data = PathBuf::from(need("--data-dir")?);
    let action = match operation.as_str() {
        "status" => SharingAction::Status,
        "enable" => SharingAction::Enable,
        "disable" => SharingAction::Disable,
        "drain" => SharingAction::Drain,
        "collect" => SharingAction::Collect,
        "deploy" => SharingAction::Deploy {
            left: need("--left")?,
            right: need("--right")?,
            archive: options.remove("--archive").map(PathBuf::from),
        },
        "leave" => SharingAction::Leave {
            instance: need("--instance")?,
        },
        "resume" => SharingAction::Resume {
            instance: need("--instance")?,
        },
        "repair" => {
            let instance = need("--instance")?;
            let file = need("--file")?;
            SharingAction::Repair {
                instance,
                file,
                archive: options.remove("--archive").map(PathBuf::from),
                keep_changed: keep,
            }
        }
        "detach" => SharingAction::Detach {
            instance: need("--instance")?,
            file: need("--file")?,
            keep_changed: keep,
        },
        _ => return Err("未知共享操作".into()),
    };
    if !options.is_empty() || (keep && !matches!(operation.as_str(), "detach" | "repair")) {
        return Err("有不适用于该操作的参数".into());
    }
    Ok((data, action))
}

pub async fn run(args: &[String]) -> i32 {
    if args.iter().any(|x| x == "--help" || x == "-h") {
        println!("{USAGE}");
        return EXIT_OK;
    }
    let (data, action) = match parse(args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return EXIT_ARGS;
        }
    };
    let result = async {
        let service = AppService::new(AppConfig {
            data_dir: Some(data),
            ..Default::default()
        })?;
        service.managed_sharing(action).await
    }
    .await;
    match result {
        Ok(result) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&result).expect("sharing report")
            );
            EXIT_OK
        }
        Err(e) => {
            eprintln!("{}", e.message);
            EXIT_INSTALL
        }
    }
}
