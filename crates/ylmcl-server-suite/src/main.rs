mod backup;
mod build_task;
mod creation;
mod duty;
#[cfg(test)]
mod efficiency_tests;
mod environment;
mod extension_inventory;
mod inspect;
mod inventory;
mod jvm;
mod maintenance;
mod mod_draft;
mod modpacks;
mod notebook;
mod panel;
mod performance;
mod player_checks;
mod plugins;
mod preferences;
mod properties;
mod registry;
mod rollback;
mod runtime;
mod service;
mod snapshot_files;
mod worldpoints;
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;
#[cfg(windows)]
mod transport;

use std::path::PathBuf;

#[tokio::main(worker_threads = 2)]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [operation, directory] = args.as_slice() else {
        return Err("用法：ylmcl-server-suite <request|serve> <管理数据目录>。request 从标准输入读取一个 JSON 请求。".into());
    };
    let data = PathBuf::from(directory);
    if !data.is_absolute() {
        return Err("管理目录必须为绝对路径".into());
    }
    #[cfg(windows)]
    {
        if operation == "serve" {
            return transport::serve(data).await;
        }
        if operation == "request" {
            use std::io::Read;
            let mut input = Vec::new();
            std::io::stdin()
                .take(65537)
                .read_to_end(&mut input)
                .map_err(|e| e.to_string())?;
            if input.len() > 65536 {
                return Err("请求过长".into());
            }
            let request = serde_json::from_slice(&input).map_err(|e| e.to_string())?;
            println!(
                "{}",
                ylmcl_suite_ipc::request(
                    &data,
                    &std::env::current_exe().map_err(|e| e.to_string())?,
                    &request,
                    || Ok(())
                )?
            );
            return Ok(());
        }
    }
    Err("这个管理进程面向 Windows，支持 request 和 serve 两个入口".into())
}
