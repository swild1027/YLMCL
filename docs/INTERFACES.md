# 当前接口与所有者

Rust源码是当前契约。本文只作定位，不复制DTO或历次交付流水。当前候选与未完项见[主控交接](../agents/CURRENT.md)，旧wire/消费SHA记录见[档案](archive/README.md#history-4860b10f3d)。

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
- `launch_instance` 返回实际进程回执。可选 `onProgress` 通道发送 `contract::LaunchStage`，覆盖启动准备、等待 Windows 游戏窗口、窗口出现和窗口出现前退出。`closeAfterWindow` 与可选的 `minimizeAfterWindow` 决定窗口出现后的桌面壳行为，由桌面界面在每次启动时提交。进程日志继续通过 `instance_log_tail` 读取。
- `contract/commands.rs` 的安装目标有实例 ID 与指定目录两种。托管实例的路径和版本由 AppService 解析，CLI 的目录入口提供目录和版本。
- 运行环境默认值通过 `get_launch_defaults / save_launch_defaults` 在启动器文档锁内读改写，保存附带原值以识别并发编辑。仅在预览和准备已登记游戏的启动时解析实例覆盖；不把继承值写回实例。指定主版本区间取与游戏要求的交集；随包 Java 在版本文件夹的 `runtime/bin`。全局和实例命令按顺序发起，分别遵循各自等待策略。玩家设置与行为边界见[游戏默认值与实例例外](LAUNCH-PREFERENCES.md)。
- `contract/settings.rs` 的下载与来源组以完整对象替换。`contract/versions.rs` 的版本设置覆盖写入实例文档，Java、内存与布局使用同一 App 写入口。Java 清单快照由 `list_java` 读取，由发现、重扫、添加与安装用例更新。
- `subscribe_job` 保留原事件数组格式。桌面壳根据积压在 33、66 和 132 毫秒之间切换批次间隔，优先采样中间进度。阶段变化不因桌面批次满而被移除，结束事件立即提交。丢失的广播消息和采样进度以计数报告，准确进度仍可读取任务快照。

任何资源在任务/事务/进程之间只有一个权威所有者。UI退订不取消后台操作；文件存在不证明发布完成，发布完成不证明游戏内部启用。preview与native分别构建，IPC失败明确报错。

## 启动器工作台偏好

主页与素材、订阅格式、设置迁移范围见[第二版玩家工作台](PLAYER-WORKBENCH.md)。原生 `portable_settings / restore_portable_settings` 只投影可迁移字段，比较预览基线后写入，实例文档和凭据不参加。社区资源安装请求的可选 `file_label` 与原文件身份分离；预览和安装复用 AppService 的同一文件名规则。旧收据优先于新偏好。

## 玩家流程与启动身份

创建安装的 `installer_java` 只参与该次安装请求与去重指纹；`instance.java` 始终是实例游戏 Java。完成任务按回执中的实例／收据定位；诊断按实例与尝试编号定位。玩家入口和真实／受控验收边界见[第三版玩家路径](PLAYER-JOURNEYS.md)。

## 玩家工作台后端

[玩家后端接线与证据边界](PLAYER-BACKEND.md)列出 CLI 和 Tauri 共用的报价、试验、指标、验收卡、环境编辑与时刻接口，以及服主侧声明和试恢复验收入口。

## 客户端安装与玩家记录

- 实例启动在选择身份与 Java 之前登记。桌面传 `attemptId`，补齐缺少的 Java 沿用本次编号，主动重试产生新编号。`launch_attempts` 返回指定实例最近的记录，包含实际选到的玩家名、Java 子任务号、进程会话号及错误。记录写入失败时会标记仅本次进程可读。读取指定进程日志时向 `instance_log_tail` 传 `sessionId`。CLI 的 `instance attempts` 读取同一份记录。
- 受管游戏把材料清单、当前发布编号和版本文档纳入游戏根目录的同一次事务。记录保存在 `.ylmcl/revisions` 下。安装与本机启动沿同一个版本图和加载器合并规则构造环境。`explain_material` 按相对路径说明已发布或仅观察到的文件。安装器在私有工作目录执行，其库和产物校验后纳入同一事务。已核对的 Forge 工具组合把原版文档、安装器和完整 Java 镜像纳入复用指纹；每项产物仍须逐个匹配上次提交的摘要。已有外部目录按原有布局维修。
- 本地导入的 `keep_repair_materials` 记录额外保留选择。`pack_reserve_estimate` 给出原包大小及可判断的外链体积。`pack_repair_preview` 按实例核对，`repair_pack_members` 用预览令牌和请求编号补回已确认的缺件。CLI 的 `instance repair-preview` 调用相同逻辑。`pack_update_preview` 将玩家所选候选包绑定到原实例及文件摘要，并排导入时重新核对。未额外保留材料时，玩家找回的同一原包可作为本次来源，预览和补回时都核对指纹。平台安装记录文件清单，并保留平台、项目、发行文件和原包摘要，可按原始发行文件和摘要重建独立副本。`platform_pack_origin` 提供查看入口。
- `play_checklist` 与 CLI 的 `instance checklist` 按需读取这次实际观察到的组件与已启用 Mod，`compare_play_checklists` 只比较两份有限大小的小清单，`save_play_checklist` 保存玩家预览过的内容。游戏配置、存档和登录身份不进入分享格式。已明确登记的原版、可信的客户端专用声明与资料不足分别呈现。
- 实例便签是版本设置里的 `play_note`，由实例摘要带回首页。下载中心的“想试试”由 `resource_bookmarks` 与 `set_resource_bookmark` 按全局或明确的实例、资源类别、平台、项目管理。`FileLease` 和原子替换保护跨进程的收藏更新。[客户端计划](CLIENT-ROADMAP.md)

## 可选服主控制台

桌面 `subscribe_job` 通过 Tauri Channel 发送有序 DTO 数组。普通进度按约 33 毫秒合批，超出环形队列容量的事件计入丢弃计数。终态触发立即发送。原生外观上传用二进制请求体及单独的目标元数据头；本地外观与 Mod 图标通过 `raster` 协议按摘要读取 PNG。封面仍由校验过路径的二进制响应返回。

侧栏人物在窗口内使用指针事件。Windows 的 `foreground_cursor` 仅在主窗口可见、未最小化且属于前台时返回一次客户区物理像素坐标（可为负数），失去前台或最小化时返回空。窗外移动按显示帧取样，同时最多一条请求；传入上次的物理坐标时，位置不变可异步短等约 160 毫秒，不触发人物重绘。暂时读取失败时保留姿势并重试；窗内真实指针事件立即接管，迟到的旧回执不参与绘制。坐标按 WebView 实际像素比例换算；不安装全局输入钩子，不记录坐标。实例切换使用 `select_instance` 的持久化回执；外观仍按新身份读取，读取期间只保留上一帧人物作为过渡，不沿用旧身份操作。

Windows 宿主与命令行通过 `ylmcl-suite-ipc` 连接同一个本机管理进程。宿主只在打开套件后发起请求。管理器持有 JVM、文件租约、插件草稿和备份。协议 1 的请求含 `protocol`、`op` 及实例 `id`，持久操作另带 `requestId`。回执为 `{"value":...}` 或 `{"error":"..."}`。维护以草稿修订号核对，日志游标按每次 JVM 启动分代。具体操作入口见[套件服务](../crates/ylmcl-server-suite/src/service.rs)。玩家的一次本机连接复用 `LaunchRequest.local_server_port`，实例原有自动进服设置继续保存在玩家侧。

顶栏「扩展与模块」使用 `suite_info` 读取安装状态，载入通过 `suite_pick` 与 `suite_install_local` 完成。签名安装成功后，宿主显示并打开服主端。停用或换版先锁定安装指针，通过 `retireManager` 请求已运行的管理器退出。管理器排他核对正在执行的操作、运行中的服务器和待执行维护，接受退出后拒绝新操作。宿主确认进程退出后才变更安装指针。上一版管理器使用原有的空闲退出计时，宿主在同一页面等待其进程结束。

驾驶舱使用 `status` 的进程状态及 `start`、`stop` 的回执。套件从 Paper 控制台的 `tps` 输出读取最近一分钟 TPS。三条连续低于 15 的有效回执触发告警，恢复到 15 或样本超过 120 秒时清除。其他指标在取得观测值前显示空值。 `logTail` 提供同一观测与一次运行的原始 stdout/stderr 路径。管理器将字节流分别写入自身的数据目录，实时尾部使用分代游标与有界缓冲。

启动设置的唯一参数来源为 `jvmArgs` 原文。管理器能从现有 `memoryMib` 记录还原 `-Xmx`，保存时写出原文参数。常规启动和维护后启动从同一 Rust 解析器取得参数，并直接传给 Java。原版及加载器的既有启动目标继续由套件解析。 `suite_prepare_java` 沿用 AppService 的 Minecraft 版本元数据和 Java 存储。

配置分屏以 UTF-8 源码为唯一编辑数据，表单替换所选标量的字符范围。 `config` 返回源文本和基线哈希。 `stageConfig` 校验 YAML/JSON 语法与基线，修改通过已有维护草稿应用。复杂 YAML 节点仍可手工编辑。

时光机记录完整停服快照及逐文件 SHA-256 清单。 `previewRollback` 返回范围、路径预览与计划令牌， `restoreScoped` 要求同一令牌、停服与世界锁。地图范围是识别到的世界及维度的 `region`、`entities`、`poi`，保留玩家背包、进度、统计与世界元数据文件。配置范围只覆写预览列出的常见配置和 Mod JAR。发布前独立保存安全快照，持久日志记录每个替换单元。中途中断后，下次通过套件启动或执行支持的停服写操作会先恢复现场。快照保留独立目录与完整清单。相同内容在相邻已发布快照间使用硬链接，首次和变动文件尝试文件系统 CoW，无法克隆时在有界线程池复制。恢复目标始终具有独立可写内容。

套件 0.2 的管理请求继续使用协议 1。控制面板只在相应模块可见时取 `latestBackup` 或 `pendingSummary`。新登记将卷和目录编号留在管理器数据内，已有登记首次使用时建立关联。替换目录后的写操作需重新接入。停服、查看归档和准备独立副本各有自己的前提。

| 服主操作 | 请求与事实出处 |
| --- | --- |
| 新建与继续建服 | `creationStart` 返回已持久化的任务而不是创建结果；`creationList` 的允许操作来自当前阶段。控制和重试绑定任务编号与尝试次数，状态和进度以[跨进程任务记录](../crates/ylmcl-suite-ipc/src/creation.rs)为准。宿主准备 Java 和目录来源，签名管理器接管后提交发布、登记及终态。工作租约随进程退出释放；重试不把其他任务的目录接入。 |
| 下载、安装和撤回扩展 | 宿主的 `extensionActivity` 返回本次下载编号；`extensionControl` 按文件和任务代次暂停、继续或取消，进入最终保存后不再接受取消。`extensionLibrary` 是本机共享下载库，不是服内清单。按回执移除下载不改安装或草稿；在另一游戏版本复用同一文件时，重新核对来源发行版、文件名和摘要。每台服的 `pending` 与 `extensionInventory` 分别报告待安装项和目录内文件。撤回单项绑定草稿修订号。 |
| 预览并执行维护 | `previewMaintenance` 绑定服务器、带代次的草稿修订、启动材料和 JVM 选项。`maintain` 复核 `settingsToken`，`maintenanceRecord` 按原请求编号给出每一步与逐文件回执。`runEvidence` 记录实际启动代次、传入的堆上限、启动前配置指纹和就绪时间。进程中断时保留最后确认过的步骤。 |
| 修改服主 JVM 偏好 | 原生沿用 `preferences` / `savePreferences`。可选 `expectedJvmArgs` 由新版管理器在登记锁内比对；请求仍携带兼容旧管理器的 `preferences`，新版只更新其中的 `jvmArgs`。旧端和旧套件仍能工作，但旧套件不提供原子的版本比对。[交互与回执边界](GPUI-SERVER-JVM.md) |
| 书签及试恢复 | `saveBookmark`、`bookmarkPhoto`、`notebook` 管事件、可选缩略图和备份关联。更新带原记录修订。`clone` 可自动分配新目录和回环端口，完成时副本停止。`trialCopies` 返回原备份对应的副本，`confirmWorldCheck` 只把服主本人的观察记到指定运行代次。 |
| 核对和移交 | `backupInventory` 分类并每页返回至多 64 条。显式 `verifyBackup` 逐文件读回 SHA-256，`saveMaterial` 单独登记留存、来源、缺件或未知，`exportMaterials` 发布到新目录。导出附可写服务端、清单、已保留的外部文件和中文说明。数据库事务时间由服主核对。 |
| 交班待办 | `saveTodo` 绑定这台服的草稿修订、插件指纹、维护回执、备份或服本身。`linkedTarget` 区分原对象、换版和移除。`previewHandoff` 先生成可删减的交接正文，`handoff` 保存确认的文本。 |
| 权限查询 | 桌面宿主校验签名包内的 `YlmclPermissions.jar` 后才能加入维护草稿。运行中的 Paper 通过可选插件调用 LuckPerms 公开 API。`permissions` 绑定服、运行代次、请求标识、玩家、世界及权限，返回命中规则或未知。离线及跨世界查询注明所用固定条件。 |

套件分开构建。宿主在编译时读取 `YLMCL_SUITE_PUBLIC_KEY`（32 字节 Ed25519 公钥，以十六进制表示）。测试和分发使用各自的签名密钥与宿主。未配置公钥的构建会拒绝安装。使用同一公钥环境变量运行 `node scripts/pack-server-suite.mjs <suite.exe> <私钥 PEM> <新包路径> <YlmclPermissions.jar>` 生成离线包。编译权限插件使用[开发指南](DEVELOPMENT.md#构建服主套件的权限查询插件)。管理进程的测试命令为 `node scripts/server-suite-smoke.mjs <套件 exe 绝对路径> <已有测试父目录> <JDK 根目录>`，每次在新的子目录中执行。
