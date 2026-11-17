# 当前接口与所有者

Rust源码是当前契约。本文只作定位，不复制DTO或历次交付流水。当前候选与未完项见[主控交接](../agents/CURRENT.md)，旧wire/消费SHA记录见[档案](archive/2026-11-15-workspace/README.md)。

| 所有者 | 入口 | 边界 |
| --- | --- | --- |
| contract | `crates/ylmcl-contract/src/` | wire请求、响应、错误、任务、设置；当前消费者同步变更 |
| core | `crates/ylmcl-core/src/` | VersionGraph、启动计划、规则、兼容需求 |
| storage | `crates/ylmcl-storage/src/` | 校验、原子发布、事务、租约与恢复 |
| download | `crates/ylmcl-download/src/` | 网络预算、来源健康、传输/缓存/断点；不解析产品来源语义 |
| orchestrator | `crates/ylmcl-orchestrator/src/` | 安装顺序、材料消费、外部进程 |
| app | `crates/ylmcl-app/src/` | 用例、来源装配、实例、任务、Java生命周期与运行会话 |
| adapters | `crates/ylmcl-cli/`、`frontend/src-tauri/` | 调同一AppService，不重建业务规则 |
| UI | `frontend/src/lib/`、`frontend/src/pages/` | Gateway、展示、选择草稿；与Rust DTO一致 |

- `contract/tasks.rs` 定义 `DownloadRecipe` 和任务视图。`start_download` 接收配方，`active_downloads` 提供活跃摘要，`download_history` 分页，`status_download` 读取单条详情。`download_origin_activity` 读取共享调度器。`app/tasks.rs` 持有任务记录和恢复逻辑。
- `contract/commands.rs` 的安装目标有实例 ID 与指定目录两种。托管实例的路径和版本由 AppService 解析，CLI 的目录入口提供目录和版本。
- `contract/settings.rs` 的启动器设置以完整对象替换。`contract/versions.rs` 的版本设置覆盖写入实例文档，Java、内存与布局使用同一 App 写入口。Java 清单快照由 `list_java` 读取，由发现、重扫、添加与安装用例更新。

任何资源在任务/事务/进程之间只有一个权威所有者。UI退订不取消后台操作；文件存在不证明发布完成，发布完成不证明游戏内部启用。preview与native分别构建，IPC失败明确报错。
