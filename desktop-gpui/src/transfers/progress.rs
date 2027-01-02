use super::{Kind, State, bytes, state};

pub(super) fn task_activity(status: State, kind: Kind, phase: &str) -> &'static str {
    if status == State::Running {
        stage_label(kind, phase)
    } else {
        state(status)
    }
}

pub(super) fn stage_label(kind: Kind, id: &str) -> &'static str {
    match id {
        "preparing" => "准备任务",
        "version_index" => "获取 Minecraft 版本索引",
        "version_profile" => "读取并核对版本信息",
        "forge_checksum" => "核对 Forge 校验信息",
        "neoforge_checksum" => "核对 NeoForge 校验信息",
        "forge_installer" => "获取 Forge 安装包",
        "neoforge_installer" => "获取 NeoForge 安装包",
        "forge_profile" => "解析 Forge 安装配置",
        "neoforge_profile" => "解析 NeoForge 安装配置",
        "fabric_profile" => "获取 Fabric 版本信息",
        "gtnh_archive" => "下载 GTNH 整合包",
        "indexing_archive" => "记录原包指纹并缓存",
        "game_install" => "安装游戏与依赖",
        "recovering" => "核对已有文件",
        "planning" => "解析安装计划",
        "prefetching" => "提前准备安装文件",
        "prefetch_index" => "预取资源索引",
        "prefetch_assets" => "预取声音和材质",
        "prefetch_libraries" => "预取运行库和配置",
        "resolving_sidecars" => "查找依赖校验信息",
        "transaction_open" => "建立安装事务",
        "downloading" => "下载文件",
        "hydrating_assets" => "准备游戏资源",
        "client" => "游戏主程序",
        "library" => "游戏运行库",
        "native" => "平台运行库",
        "asset_index" => "游戏资源索引",
        "logging" => "日志配置",
        "retrying" => "重试未完成文件",
        "asset_object" => "声音、材质等游戏资源",
        "staging" => "核对并准备游戏文件",
        "extracting_natives" => "解压平台运行库",
        "staging_marker" => "准备版本标记",
        "committing" => "完成安装写入",
        "reading_manifest" => "核对整合包",
        "resolving_dependencies" => "核对整合包依赖",
        "resolving_source" => "查找下载来源",
        "downloading_archive" if kind.is_pack() => "下载整合包",
        "downloading_archive" => "下载资源文件",
        "extracting_overrides" => "解压实例文件",
        "awaiting_files" => "等待补齐文件",
        "waiting_network" => "等待网络恢复",
        "waiting_server" => "等待下载站点恢复",
        "checking_network" => "正在检查连接",
        "processing_files" => "准备整合包文件",
        "downloading_components" => "获取整合包组件",
        "extracting_components" => "解压组件文件",
        "finalizing_import" => "整理实例资料",
        "waiting_for_install" => "等待安装",
        "installing_resource" => "安装资源文件",
        "preparing_loader" => "准备安装环境",
        "installer_client" => "准备 Minecraft 主程序",
        "installer_inputs" => "准备加载器依赖",
        "installing_loader" => "安装加载器",
        "extracting_java" => "解压 Java 运行环境",
        "asset_mapping" => "整理游戏资源",
        "succeeded" | "done" | "aborting" | "aborted" | "failed" => "整理执行结果",
        _ => "处理任务",
    }
}
pub(super) fn stage_amount(stage: &ylmcl_contract::DownloadStage) -> Option<String> {
    let n = stage.completed?;
    let unit = match stage.unit.as_deref()? {
        "bytes" => {
            return Some(match stage.total {
                Some(total) => format!("{} / {}", bytes(n), bytes(total)),
                None => format!("已接收 {}", bytes(n)),
            });
        }
        "files" => "个文件",
        "components" => "个组件",
        // A 0/1 flag just repeats the stage state; it isn't measured progress.
        "steps" if stage.total != Some(1) => "步",
        _ => return None,
    };
    Some(match stage.total {
        Some(total) => format!("{n} / {total} {unit}"),
        None => format!("{n} {unit}"),
    })
}

#[cfg(test)]
mod progress_tests {
    use super::{Kind, State, stage_amount, state, task_activity};
    use ylmcl_contract::{DownloadStage, DownloadStageState};

    #[test]
    fn pack_progress_is_measured_in_its_own_unit() {
        let amount = |unit: &str, n, total| {
            stage_amount(&DownloadStage {
                id: "test".into(),
                state: DownloadStageState::Active,
                completed: Some(n),
                total,
                unit: Some(unit.into()),
            })
        };
        assert_eq!(
            amount("bytes", 2048, None).as_deref(),
            Some("已接收 2.0 KiB")
        );
        assert_eq!(amount("files", 2, Some(5)).as_deref(), Some("2 / 5 个文件"));
        assert_eq!(
            amount("components", 1, Some(2)).as_deref(),
            Some("1 / 2 个组件")
        );
        assert_eq!(amount("steps", 1, Some(3)).as_deref(), Some("1 / 3 步"));
        assert_eq!(amount("steps", 0, Some(1)), None);
        assert_eq!(amount("future_unit", 2, Some(5)), None);
    }

    #[test]
    fn unknown_stages_stay_readable_and_do_not_override_actual_state() {
        assert_eq!(
            task_activity(State::Running, Kind::PackImport, "future_stage"),
            "处理任务"
        );
        assert_eq!(
            task_activity(State::Running, Kind::PackImport, "reading_manifest"),
            "核对整合包"
        );
        for status in [
            State::Paused,
            State::Cancelling,
            State::Cancelled,
            State::Failed,
            State::Succeeded,
            State::RequiresResume,
        ] {
            assert_eq!(
                task_activity(status, Kind::PackImport, "reading_manifest"),
                state(status)
            );
        }
    }
}
