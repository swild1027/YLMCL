# 接口索引

字段、枚举、错误和命令签名以源码为准。下表只用于找到拥有状态的代码和实际入口。

| 工作 | 权威入口 |
| --- | --- |
| 玩家调用 | [Rust 线契约](../crates/ylmcl-contract/src/lib.rs) · [共享用例](../crates/ylmcl-app/src/lib.rs) · [CLI](../crates/ylmcl-cli/src/main.rs) · [GPUI](../desktop-gpui/src/main.rs) |
| 下载生命周期 | [任务配方](../crates/ylmcl-contract/src/tasks.rs) · [任务和恢复](../crates/ylmcl-app/src/tasks.rs) · [传输](../crates/ylmcl-download/src/lib.rs) |
| 实例设置、启动与进程 | [实例契约](../crates/ylmcl-contract/src/instances.rs) · [版本服务](../crates/ylmcl-app/src/version_service.rs) · [进程所有者](../crates/ylmcl-app/src/runtime.rs) |

导入任务持有实例 ID 时仍可能处在私有准备期。[下载详情](../desktop-gpui/src/transfers.rs)对中断记录沿实例库可见性判断提供查看入口。未发布时从原任务继续，放弃前告知将失去继续入口并清理私有候选。清理范围由后端按所有权和事务状态复核，已发布实例不受影响。参见[3G 边界验收](research/STAGE3-ACCEPTANCE.md)。

## 启动器工作台偏好

参见[工作台说明](PLAYER-WORKBENCH.md)、[桌面设置](../desktop-gpui/src/settings.rs)、[GPUI 更新与公告](GPUI-NOTICES.md)和[GPUI 主页内容](GPUI-HOME-LAYOUT.md)。旧 Tauri 接线只作历史参考。

## 玩家流程与启动身份

参见[玩家路径](PLAYER-JOURNEYS.md)、[启动偏好](LAUNCH-PREFERENCES.md)和[账号服务](../crates/ylmcl-app/src/accounts.rs)。

## 玩家工作台后端

参见[玩家后端的实物证据和限制](PLAYER-BACKEND.md)。

[开黑前对单](GPUI-INSTANCE-DETAIL.md#开黑前对单)：`AppService::play_checklist`、`compare_play_checklists` 和 `export_play_checklist` 负责读、比和无覆盖保存；`environment_recipe` 和 `export_environment_recipe` 负责预览、确认并导出公开下载引用。

## 客户端安装与玩家记录

[安装协调](../crates/ylmcl-app/src/install.rs) · [运行记录](../crates/ylmcl-app/src/runtime.rs) · [受管修订](../crates/ylmcl-storage/src/revision.rs) · [实例用例](../crates/ylmcl-app/src/instance_service.rs)。

## 应用资源与任务历史

[存储中心](../crates/ylmcl-app/src/storage_center.rs)登记今后放置及历史位置。实例列表与按编号读取使用同一根目录次序。文件操作保留实际路径，传给 Java 的路径由[共享 JVM 参数层](../crates/ylmcl-core/src/jvm.rs)在生成参数时转换。

链接下载完成后，任务详情从 UrlDownloadResult 读取文件位置和校验依据。verified_bytes 仅在指定或平台摘要比对成功时计入文件长度，本地指纹保留空值。source_page 可能为空。回到导入确认时使用保存路径，须由玩家另行确认安装。

[三档策略和验证边界](research/STAGE3-RESOURCES.md)适用于玩家与服主视图。设置备份在 workspace 下可选写入 `resourceMode`。旧备份缺失时保留本机偏好。启动、任务注册和活动观察不触发历史扫描，首次查询历史、查询未命中任务或执行历史控制时初始化索引并协调未完成记录。

## 世界与外部历史

[世界导入与复制](../crates/ylmcl-app/src/player/world_management.rs)在读取游戏登记时一并解析可写位置。预览带回用于展示的游戏、隔离目录和独立副本的存储位置，界面不根据当前登录或卡片顺序重新选择。提交与最终发布前核对登记和已确认的位置。仅改变当前选择不影响已核对的目标。目录、版本或名称发生变化时请重新预览。文件内容和兼容风险由各自的检查负责。这些检查不能排除其他程序与最后一次落盘同时修改磁盘。

本机历史的 `restore_archive_world` 只向私有暂存目录写入唯一嵌套世界。附带资料按块校验，合并实际写入世界的回读摘要、文件数与原始字节数后核对整份记录。提取完整归档仍用 `restore`，多世界归档仍需完整取回。

[自动接收与空间管理](research/STAGE5C-2C.md)由本机订阅触发，共用历史库租约。保留预览需要明确确认才移除自动点。

[玩家离线点](research/STAGE5C-2A.md)与[第三方来源](research/STAGE5C-2B.md)共用世界历史视图。`ylmcl_history::external` 的 Reference 仅指向来源，inspect 返回已核对的范围，export 独立提取。完整归档经确认后可用 Store::ingest 发布独立点。Git 和 Restic 只原位读取。玩家恢复由 AppService::recover_history 承接，服主原仓库与事务回档仍走服主套件。

## 可选服主控制台

协议 1 的 `status` 可选携带 `logCursor`。省略时只读状态，null 请求当前有界日志，已有游标请求增量。新套件在同一批次返回 `logTail`，遥测只在状态里给出。日志异常单独返回 `logTailError`。两个字段都不存在时，GPUI 按旧协议单独请求 `logTail`。旧调用方仍可直接使用带遥测的原日志操作。

[IPC 契约](../crates/ylmcl-suite-ipc/src/lib.rs) · [管理请求所有者](../crates/ylmcl-server-suite/src/service.rs) · [套件签名打包](../scripts/pack-server-suite.mjs) · [权限查询插件](DEVELOPMENT.md#构建服主套件的权限查询插件)。

[服主 JVM 字符范围及额度](../crates/ylmcl-contract/src/server_jvm.rs) · [签名套件保存、旧版回退与实际验收](GPUI-SERVER-JVM.md)。

[5E 联动协议与证据](research/STAGE5E.md)。协议 1 的 `status.runIdentity` 只在本次运行就绪时提供。无此对象才使用旧详情提示。新增只读 `clientReview` 要求已保存的关联，返回去除本机字段的声明、维护摘要和副本标志。`clientJoinTarget` 可带 `review: true`，在核对代次与进程端口的同次操作附上最新摘要。缺少新操作的旧管理器保留显式提示的兼容路径。

[本机客户端关联与单次直连](GPUI-OPERATOR-INTAKE.md#关联本机客户端并直连)：`savePreferences.expectedClients` 只在比对成功后修改关联清单，`clientJoinTarget` 核对登记、就绪状态、启动代次及本次端口。玩家引擎仍统一接收单次 `LaunchRequest.local_server_port`。

[工作台显示与终端快捷命令](GPUI-OPERATOR-INTAKE.md#工作台显示与终端快捷命令)：`savePreferences.resetOverviewDisplay` 只恢复显示项和顺序，`savePreferences.expectedCommands` 比对并更新快捷命令。终端填入、历史浏览不发 RPC；显式发送才使用已有的 `command`。

[本机服解除管理与重新接入](GPUI-OPERATOR-INTAKE.md#解除本机服管理与重新接入)：`status` 和 `scheduleInfo` 提供确认前提示，`detach` 在管理器中再次核对状态并仅移除登记；同一原目录仍用 `inspect` / `register` 重新接入。

[扩展环境与入服声明](GPUI-OPERATOR-INTAKE.md#扩展环境对照副本排查与入服声明)：`extensionEnvironment` 给出只读的磁盘快照、公开摘要和依赖分组，`compare_extension_snapshots` 只比较用户提交的文件摘要，不从输入路径读写。`serverRequirements` / `saveServerRequirements` 单独读写服主声明；玩家 `AppService::check_server_declaration` 校验其格式后按当前实例核对。

### 原生游戏库的中断提示

[AppService::interrupted_instance_install](../crates/ylmcl-app/src/tasks.rs) 只在用户要求安装时查询目标的最近安装。返回值仅供定位详情。启动、渲染和活动徽标不调用该查询。继续操作仍经过原任务控制与执行身份校验。

### 存储位置的可见范围

[storage_locations 与 set_reviewed_storage](../crates/ylmcl-app/src/storage_center.rs) 向桌面提供只读位置快照和基于快照的后续位置调整。没有引入新的持久化权限。原入口仍可不带快照调用。GUI 的手工变更以已显示的当前位置复核，历史位置只读。
