# 接口索引

字段、枚举、错误和命令签名以源码为准。下表只用于找到拥有状态的代码和实际入口。

| 工作 | 权威入口 |
| --- | --- |
| 玩家调用 | [Rust 线契约](../crates/ylmcl-contract/src/lib.rs) · [共享用例](../crates/ylmcl-app/src/lib.rs) · [CLI](../crates/ylmcl-cli/src/main.rs) · [Tauri](../frontend/src-tauri/src/lib.rs) · [GPUI](../desktop-gpui/src/main.rs) |
| 下载生命周期 | [任务配方](../crates/ylmcl-contract/src/tasks.rs) · [任务和恢复](../crates/ylmcl-app/src/tasks.rs) · [传输](../crates/ylmcl-download/src/lib.rs) |
| 实例设置、启动与进程 | [实例契约](../crates/ylmcl-contract/src/instances.rs) · [版本服务](../crates/ylmcl-app/src/version_service.rs) · [进程所有者](../crates/ylmcl-app/src/runtime.rs) |

## 启动器工作台偏好

参见[工作台说明](PLAYER-WORKBENCH.md)、[Tauri 接线](../frontend/src-tauri/src/workbench.rs)、[GPUI 更新与公告](GPUI-NOTICES.md)和[GPUI 主页内容](GPUI-HOME-LAYOUT.md)。

## 玩家流程与启动身份

参见[玩家路径](PLAYER-JOURNEYS.md)、[启动偏好](LAUNCH-PREFERENCES.md)和[账号服务](../crates/ylmcl-app/src/accounts.rs)。

## 玩家工作台后端

参见[玩家后端的实物证据和限制](PLAYER-BACKEND.md)。

[开黑前对单](GPUI-INSTANCE-DETAIL.md#开黑前对单)：`AppService::play_checklist`、`compare_play_checklists` 和 `export_play_checklist` 负责读、比和无覆盖保存；`environment_recipe` 和 `export_environment_recipe` 负责预览、确认并导出公开下载引用。

## 客户端安装与玩家记录

[安装协调](../crates/ylmcl-app/src/install.rs) · [运行记录](../crates/ylmcl-app/src/runtime.rs) · [受管修订](../crates/ylmcl-storage/src/revision.rs) · [实例用例](../crates/ylmcl-app/src/instance_service.rs)。

## 可选服主控制台

[IPC 契约](../crates/ylmcl-suite-ipc/src/lib.rs) · [管理请求所有者](../crates/ylmcl-server-suite/src/service.rs) · [套件签名打包](../scripts/pack-server-suite.mjs) · [权限查询插件](DEVELOPMENT.md#构建服主套件的权限查询插件)。

[服主 JVM 字符范围及额度](../crates/ylmcl-contract/src/server_jvm.rs) · [签名套件保存、旧版回退与实际验收](GPUI-SERVER-JVM.md)。

[本机客户端关联与单次直连](GPUI-OPERATOR-INTAKE.md#关联本机客户端并直连)：`savePreferences.expectedClients` 只在比对成功后修改关联清单，`clientJoinTarget` 核对登记、就绪状态、启动代次及本次端口。玩家引擎仍统一接收单次 `LaunchRequest.local_server_port`。

[工作台显示与终端快捷命令](GPUI-OPERATOR-INTAKE.md#工作台显示与终端快捷命令)：`savePreferences.resetOverviewDisplay` 只恢复显示项和顺序，`savePreferences.expectedCommands` 比对并更新快捷命令。终端填入、历史浏览不发 RPC；显式发送才使用已有的 `command`。

[本机服解除管理与重新接入](GPUI-OPERATOR-INTAKE.md#解除本机服管理与重新接入)：`status` 和 `scheduleInfo` 提供确认前提示，`detach` 在管理器中再次核对状态并仅移除登记；同一原目录仍用 `inspect` / `register` 重新接入。

[扩展环境与入服声明](GPUI-OPERATOR-INTAKE.md#扩展环境对照副本排查与入服声明)：`extensionEnvironment` 给出只读的磁盘快照、公开摘要和依赖分组，`compare_extension_snapshots` 只比较用户提交的文件摘要，不从输入路径读写。`serverRequirements` / `saveServerRequirements` 单独读写服主声明；玩家 `AppService::check_server_declaration` 校验其格式后按当前实例核对。
