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

重点接口从源码定位：`tasks.rs`的持久下载配方/状态、`settings.rs`的设置、`instances.rs`的实例、`java.rs`的运行时/目录/固定工件。Java实现仅在未合候选上时不能按main已具备来调用；先看真实HEAD。

任何资源在任务/事务/进程之间只有一个权威所有者。UI退订不取消后台操作；文件存在不证明发布完成，发布完成不证明游戏内部启用。preview与native分别构建，IPC失败明确报错。
