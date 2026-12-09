use std::{collections::BTreeMap, path::PathBuf};

use ylmcl_app::{AppConfig, AppService, CacheCleanup, CacheCleanupResult, CacheReview};
use ylmcl_cli::{format_size, EXIT_ARGS, EXIT_INSTALL, EXIT_OK};

const HELP: &str = "ylmcl-cli cache review --data-dir <DIR> [--mode policy|completed] [--json]\n\
    ylmcl-cli cache clean --data-dir <DIR> [--mode policy|completed] --confirm <TOKEN> [--json]\n\
    ylmcl-cli cache repair-materials --data-dir <DIR> --instance <ID> [--json]";

enum Operation<'a> {
    Review(CacheCleanup),
    Clean(CacheCleanup, &'a str),
    RepairMaterials(&'a str),
}

fn parse(raw: &[String]) -> Option<(Operation<'_>, PathBuf, bool)> {
    let (verb, mut tail) = raw.split_first()?;
    let mut json = false;
    let mut values = BTreeMap::new();
    while let Some((flag, rest)) = tail.split_first() {
        if flag == "--json" && !json {
            json = true;
            tail = rest;
            continue;
        }
        if !matches!(
            flag.as_str(),
            "--data-dir" | "--mode" | "--confirm" | "--instance"
        ) {
            return None;
        }
        let (value, rest) = rest.split_first()?;
        if value.is_empty()
            || value.starts_with("--")
            || values.insert(flag.as_str(), value.as_str()).is_some()
        {
            return None;
        }
        tail = rest;
    }
    let data = PathBuf::from(values.remove("--data-dir")?);
    let operation = if verb == "repair-materials" {
        Operation::RepairMaterials(values.remove("--instance")?)
    } else {
        let mode = match values.remove("--mode").unwrap_or("policy") {
            "policy" => CacheCleanup::Policy,
            "completed" => CacheCleanup::Completed,
            _ => return None,
        };
        match verb.as_str() {
            "review" => Operation::Review(mode),
            "clean" => {
                let token = values.remove("--confirm")?;
                if token.len() != 40 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return None;
                }
                Operation::Clean(mode, token)
            }
            _ => return None,
        }
    };
    values.is_empty().then_some((operation, data, json))
}

pub(super) async fn run(raw: &[String]) -> i32 {
    if matches!(raw, [flag] if flag == "--help" || flag == "-h") {
        println!("{HELP}");
        return EXIT_OK;
    }
    let Some((operation, data_dir, json)) = parse(raw) else {
        eprintln!("{HELP}");
        return EXIT_ARGS;
    };
    let result: Result<i32, ylmcl_contract::CommandError> = async {
        let service = AppService::new(AppConfig {
            cache: Some(data_dir.join("cache")),
            data_dir: Some(data_dir),
            ..Default::default()
        })?;
        match operation {
            Operation::Review(mode) => {
                let review = service.review_shared_cache(mode).await?.expect("CLI provides cache fallback");
                if json {
                    super::write_json(&serde_json::to_value(&review).expect("cache review DTO"));
                } else {
                    println!("共享下载缓存：{}", review.path.display());
                    match &review.review {
                        CacheReview::Uninitialized => println!("这里还没有可确认的 YLMCL 缓存；未创建或清理任何文件。"),
                        CacheReview::Busy => println!("有任务正在使用缓存；未估算可清理空间，请稍后重试。"),
                        CacheReview::Ready { occupancy, cleanup, confirmation, max_idle_seconds, max_logical_bytes } => {
                            if mode == CacheCleanup::Policy {
                                println!("当前策略：闲置超过 {} 天、或超出 {} 预算的较旧项目会被清理。",
                                    max_idle_seconds / 86400, format_size(*max_logical_bytes));
                            }
                            for (label, current, planned) in [
                                ("已完成的共享下载副本", occupancy.completed, cleanup.completed),
                                ("传输暂存与续传资料", occupancy.staging, cleanup.staging),
                            ] {
                                println!("{label}：{} 项 / {}；本次计划移除 {} 项 / {}",
                                    current.files, format_size(current.logical_bytes),
                                    planned.files, format_size(planned.logical_bytes));
                            }
                            println!("未归类的项目：{} 项，不统计内容也不清理。大小是文件长度，不是磁盘保证释放量。", occupancy.other_entries);
                            println!("已安装的游戏和专属修复材料不在清理范围内。下次安装或修复可能需要重新下载；来源下架后可能无法重取。");
                            if cleanup.staging.files > 0 {
                                println!("移除续传资料后，对应下载可能需要从头开始。");
                            }
                            if let Some(token) = confirmation {
                                println!("确认值：{token}（使用同一资料目录与模式运行 cache clean --confirm）");
                            }
                        }
                    }
                }
            }
            Operation::Clean(mode, token) => {
                let result = service.clean_shared_cache(mode, token.into()).await?.expect("CLI provides cache fallback");
                if json {
                    super::write_json(&serde_json::to_value(&result).expect("cache cleanup DTO"));
                }
                match result {
                    CacheCleanupResult::Applied { removed, not_removed, metadata_cleanup_error, .. } => {
                        if !json {
                            println!("已移除 {} 项，文件长度合计 {}；未移除 {not_removed} 项。",
                                removed.completed.files + removed.staging.files,
                                format_size(removed.completed.logical_bytes.saturating_add(removed.staging.logical_bytes)));
                            if let Some(error) = &metadata_cleanup_error {
                                eprintln!("部分缓存索引未整理：{error}");
                            }
                        }
                        if not_removed > 0 || metadata_cleanup_error.is_some() {
                            return Ok(EXIT_INSTALL);
                        }
                    }
                    state => {
                        if !json {
                            eprintln!("{}", match state {
                                CacheCleanupResult::Busy => "缓存正在使用，未清理。",
                                CacheCleanupResult::Uninitialized => "找不到已初始化的缓存，未清理。",
                                _ => "缓存已变化，未清理；请重新预览。",
                            });
                        }
                        return Ok(EXIT_INSTALL);
                    }
                }
            }
            Operation::RepairMaterials(id) => {
                let usage = service.pack_material_usage(id).await?;
                if json {
                    super::write_json(&serde_json::json!({"materials": usage}));
                } else if let Some(usage) = usage {
                    println!("实例专属修复材料：{}", usage.path.display());
                    println!("保留原包与离线材料：{}；清单 {}", if usage.retain_requested { "已选择" } else { "未选择" }, format_size(usage.index_bytes));
                    println!("原包：{}；独立材料：{}/{} 项 / {}，其中 {} 项的长度与清单不符。",
                        usage.archive_bytes.map(format_size).unwrap_or_else(|| "未找到".into()),
                        usage.blobs.files, usage.expected_blobs, format_size(usage.blobs.logical_bytes), usage.blobs_with_wrong_length);
                    println!("共享缓存清理不触及这里；存在且大小正确不代表已经通过完整性校验。");
                } else {
                    println!("这个实例没有登记修复材料清单。");
                }
            }
        }
        Ok(EXIT_OK)
    }.await;
    result.unwrap_or_else(|error| {
        if json {
            super::write_json(&serde_json::json!({"error":error}));
        } else {
            eprintln!("{}", error.message);
        }
        EXIT_INSTALL
    })
}
