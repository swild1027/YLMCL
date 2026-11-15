# 契约与接口索引

Rust serde 是 wire 权威。当前 `CONTRACT_VERSION=2`；工程轮号与协议版本是不同概念，协议变化需单独兼容决定。本文索引接口，不另定义 DTO。

## 外部业务入口

- 安装四命令：contract/src/commands.rs 的 StartInstallRequest/Response、CancelResponse、JobStatusSnapshot；AppService::start_install/cancel/status；Tauri service.rs；TS tauriGateway.ts。
- 实例：contract/src/instances.rs 的创建、摘要、配置更新、选择和问题列表；app/instance_service.rs 组合用例，instances.rs 持久化；Tauri instances.rs 与 nativeInstancesGateway.ts 薄适配。
- 版本隔离（M4-4B）：`IsolationPolicy`（off / mod_capable / non_release / mod_capable_or_non_release / all）、`IsolationFacts` 与 `resolve` 在 core/isolation.rs；`InstanceSummary.isolation_policy` 为显式策略（缺省=继承启动器默认），`effective_isolation` 为已记录安装事实或显式策略解析结果（缺省=尚未决定）。`SetInstanceIsolationRequest`、`SetLauncherIsolationRequest` 与 `LauncherStateDto.isolation_policy` 是加法式入口。安装用合并版本的 `type` 判定 release、用实际 loader 组件判定 mod_capable；启动优先使用安装记录的 resolved 事实，旧实例无策略时保持原目录启发式。布局切换遇到 mods/saves/config 等用户文件时拒绝，不自动搬移或合并。
- M5 设置：contract/src/settings.rs 的 `LauncherSettings` 分组（sources/download/display/auxiliary）、`SourcePreference`（official_first/mirror_first/official_only）、`SpeedLimit` 与 `SetLauncherSettingsRequest`；app 持久化在 `launcher.json` 并以 `LauncherStateDto.settings` 返回，`AppService::set_launcher_settings` 校验后写入。三个来源族独立，缺省为 `official_first`/`guarded`/`unlimited`，旧文档无 `settings` 键时读为旧缺省且不重写；样例在 fixtures/m5/。M5-1A 生效：作业启动时快照设置（请求显式值 > 持久设置 > AppConfig 旧缺省），`sources.file_downloads` 决定文件/安装器下载来源，`sources.version_list` 决定 manifest、loader profile 与版本文档的来源顺序（镜像候选仍逐个校验 SHA-1，禁用校验不算成功）；设置修改只影响后续作业；`sources.community_resources` 不参与官方认证或上述文件/版本路径。M5-1B 生效：`download.speed_limit`（`unlimited` 或 `bytes_per_second`）在作业启动时快照，作为整任务共享的字节桶传给下载管理器；限制是任务总速率，不是每文件、每连接或每线程速率，字节桶仅在预留额度时短暂加锁，等待时不持有桶锁；在途文件在限速等待期间仍占下载并发许可，以约束连接、缓冲及 part 文件写入者数量；排队尚未取得许可的文件不发起 HTTP 连接，取消/熔断均可中断限速与许可等待；0 不是合法限速。Forge/NeoForge 的安装器 jar 虽在来源解析阶段读取其内嵌文档，仍作为文件交由同一任务 DownloadManager 下载（含重试、来源偏好、SHA-1、32 MiB 流式上限及取消）；后续工具、client 与计划文件复用该 manager，不重置桶额度。JSON 与小型 SHA-1 sidecar 仍属元数据请求。M5-1C 生效：`download.cache_dir` 仅在请求未显式给 cache 时作为缓存默认（请求 > 持久 > 旧 AppConfig），`download.target_dir` 仅在无实例的 ad-hoc 安装且请求未给 game_dir 时作为目标目录；两处持久目录在作业启动时解析为绝对路径、按需创建并写探针校验，失败在创建任务前返回 invalid_argument。已有实例目录、旧缓存与用户文件不搬迁/删除；运行中作业保持启动时快照，缓存锁/GC/事务仍归 download/storage。目录选择与“打开目录”的 UI 属前端消费，不在后端宣称已完成。社区真实来源仍属 M5-2。
- M5-2A 获取契约（**冻结形状，非实现**）：contract/src/acquisition.rs 的 `AcquisitionCategory`/`CategoryCapability`/`CatalogSnapshot`/`ComponentCatalogEntry`/`AcquisitionAvailability`、`PageRequest`/`ResourceQuery`/`ResourceQueryResult`、`ResourceFile`/`ResourceDependency`/`ResourceChecksum`、`InstallTarget`/`ChangePreview`、`AcquisitionTaskRef` 与 `AcquisitionError`/`AcquisitionFailureReason`；冻结样本在 fixtures/m5/acquisition-samples.json。加法于 `CONTRACT_VERSION=2`，不改既有 DTO 或 wire 字符串；`AcquisitionTaskRef.job_id` 就是 `StartInstallResponse.job_id`，任务状态仍由 status/`JobStatusSnapshot` 与 job channel 给出。app/acquisition.rs 只提供既有用例映射、任务引用转换与预览后目标校验的纯函数，不新增命令、任务框架或注册中心。启动组件按精确 `game_version` 动态发现，id/group/loader/筛选维度/hash 算法均为来源字符串，示例名称不构成白名单；`supported`/`not_released_for_game_version`/`not_adapted`/`source_restricted`/`combination_conflict`/`compatibility_unknown` 分别表达。game/mod 是冻结首切片，其余四类以 `extension_pending` 加交付包号标出接点；`files_only` 不得记为已安装，`dedupe_key`/`resume_of` 支撑去重与失败后继续。真实查询、组件解析、一次安装、模组依赖及 2D–2F 实现不在本包。
- M5-2B-1 目录接点（首接点 SHA 冻结形状与命令名，本包已交真实来源与 CLI 调用）：contract/src/acquisition.rs 加法给出 `CATALOG_GAME_COMMAND="list_game_catalog"` 与 `CATALOG_COMPONENT_COMMAND="query_component_catalog"`，以及 `GameCatalogRequest`/`GameCatalogSnapshot`/`GameVersionEntry`/`GameReleaseChannel`（`release`/`snapshot`/`historical`/`unknown`，来源出现新类型不许猜成正式版）、`ComponentCatalogRequest`（精确 `game_version`）。`CatalogSnapshot` 加法 `failures`（逐来源 `AcquisitionError`）与 `empty_reason`：无组件且无失败/解释的形状被 `validate` 拒绝，网络失败不得降级成空结果；版本变化用 `selection_is_stale` 判定整份快照失效。`AcquisitionFailureReason` 加法 `catalog_unavailable`（可重试）与 `catalog_response_invalid`（不可重试），两者映射既有 `network_failed`。`AppService::game_catalog(GameCatalogRequest) -> Result<GameCatalogSnapshot, CommandError>` 与 `AppService::component_catalog(ComponentCatalogRequest) -> Result<CatalogSnapshot, CommandError>` 是 CLI/Tauri 共用的唯一业务入口；首接点 SHA 中两者先校验请求、再返回明确的「实现未交」错误；实现 SHA 后两者直连 app/catalog.rs，绝不返回空目录或 mock 数据。样本见 fixtures/m5/acquisition-samples.json 新增 `game_catalog*`、`component_catalog*` 与 `errors` 段及 README。`CONTRACT_VERSION` 仍为 2，2A 冻结段落与 wire 字符串一字未改，新增字段全为 `#[serde(default)]`。真实来源、按 `sources.version_list` 的候选顺序、`LoaderRegistry` 覆盖、无发行/未适配/受限/未知如实区分、网络失败不伪装空结果、CLI `catalog` 调用与受控/真实证据均已随本包交付，细节见下一行；本包不实现社区模组获取或一次创建安装。
- M5-2B-1 实现边界：app/catalog.rs 复用 `source::fetch_version_manifest`（同一 `sources.version_list` 策略）、`source::fabric_loader_versions_url`/`metadata_candidates` 与 `LoaderRegistry::kinds()`；metadata.rs 抽出 `fetch_document` 保留状态码/头部供目录区分，原 `fetch_json`/`fetch_text` 行为不变。游戏目录按来源 `releaseTime` 排序，`channel` 四分类（来源新类型=unknown 而非猜成 release），`as_of` 取来源最大 `releaseTime`；清单获取失败是 `network_failed` 错误，绝不返回空目录。组件目录先由官方 manifest 校验**精确**版本存在，再查一个真实来源 Fabric meta `/v2/versions/loader/{game_version}` 并核对响应的 `intermediary.version`；`as_of` 取来源 `Date`/`Last-Modified`。404 或空数组=该版本无发行，403/429=来源受限并写 `failures`，2xx 坏响应=兼容未知并写 `catalog_response_invalid`，所有候选传输失败=`catalog_unavailable` 顶层 `network_failed` 错误。其余 loader 覆盖由既有 `LoaderRegistry` 派生（不是硬编码白名单），Quilt 为 `not_adapted`、Forge/NeoForge 无版本目录为 `compatibility_unknown`，一律不编造版本；Fabric 的 `supported` 仅表示真实版本 + 既有 adapter/安装通路存在，逐版本全流程启动证据仍归 2B-2/W6。CLI `catalog games|components` 走同一 AppService，`--manifest-url`/`--fabric-meta-url` 仅为诊断与受控测试覆盖。真实公网与受控 HTTP 证据分别记录，未测项不写成通过。
- 启动：LaunchRequest/LaunchReport（commands.rs）；SessionReport/ListSessionsResponse（instances.rs）。launch.rs 准备命令，runtime.rs 持有 Child、锁、会话及日志。process_started 仅代表进程启动。
- 账号：StartAuthRequest、AuthAttemptTargetRequest、AuthAttemptSnapshot、AccountTargetRequest、AccountSummary、AccountsResponse 与 AuthState；AppService 提供开始/查询/取消授权、列表、选择、清除选择、移除。Tauri accounts.rs 和 TS nativeAccountsGateway.ts 只做固定命令适配；open_auth_verification 只接受后端快照中的官方设备页。
- 玩家外观：contract/src/appearance.rs 的 `AppearanceTarget`、`AppearanceSnapshot` 与 `UpdateAppearanceRequest` 以 account/instance/全局离线身份为边界；app/appearance.rs 校验 PNG、原子保存并返回安全摘要。Tauri 只转发 `get_appearance`/`update_appearance`。默认或本地外观不等于官方在线皮肤同步。
- 本地整合包：Tauri `dragDropEnabled=true` 时，原生 `onDragDropEvent` 只传递实际路径给既有 `import_modpack`；导入成功后选择新实例并调用 `start_instance_install`，不手工拼接下载或安装状态。
- 订阅：JobEventDto/JobOutcomeDto 与 job_event_to_dto 是共同序列化出口。Tauri subscribe_job/unsubscribe_job 仅管理观察者；CLI 使用同一 AppService 结果和共享序列化。
- 启动性能探针：startup.rs/startupProbe.ts 是默认关闭的诊断接口，不是业务任务完成/游戏就绪协议，不加入安装状态机。

## 命名与字段

invoke 外层 jobId/instanceId/subscriptionId/attemptId 对应 Tauri Rust 参数 job_id/instance_id/subscription_id/attempt_id；request 内的 JSON DTO 始终 snake_case。不得把整个 request 转 camelCase。

Rust Option 按 serde 属性可能省略；TS 使用 optional；不可把未知/省略解释为已安装、已退出或已授权。InstanceSummary.installed 只证明 marker 存在；LaunchReport.state 是 process_started/exited，SessionReport.state 是 started/exited/terminated/lost。AuthState 的 succeeded/rejected/failed/expired/cancelled 都是终态，waiting_for_user/verifying 可继续查询。

LaunchRequest.account_id 缺省始终保留旧离线路径，不因界面存在 selected_account_id 而暗中改用正版。原生启动显式传当前账号 ID；清除选择走 clear_account_selection，不删除账号或凭据。账号 ID 是后端生成的 opaque 键，前端不得自行提交玩家名、UUID 或令牌替代它。

AuthAttemptSnapshot 只含短期展示所需的 user_code、官方验证地址和安全摘要，不含 device_code 或任何 access/refresh/Xbox/XSTS/Minecraft token。本地认证操作失败使用 auth_failed；未配置、拒绝、需重登、过期、Xbox 限制、无资格、凭据存储和网络错误各有稳定码。无资格与无 Java 档案共用 no_entitlement，具体说明由后端 message 提供。

展示 store/types 是 preview/视图模型，不能代替 wire。手写 TS 镜像新增字段/枚举时同时核对 Rust 序列化、TS、固定命令、消费者及测试。新增必需语义不能靠默认值、类型断言、mock 或另一套 DTO 掩盖。

## 内部维护边界

- core → Installation/Launch plan：版本图、规则、LoaderAdapter/Registry 决定差异。账号类型显式决定在线/离线；在线身份缺 UUID 或令牌是错误，不按 token 非空猜测并降级。
- download → orchestrator：提供校验后的内容与下载错误，不写实例成功标记。消费缓存的副本/字节仍按约定复验，GC 与读者复用租约。
- storage → orchestrator：commit_retained 交付持久收据；所有参与者 finish/rollback 后才清理。失败和取消同样保留证据，不能重新加即时清理 commit 便捷入口。
- orchestrator → app：FactSink 在有损事件之前记录；业务终态由 Job 唯一发布，进度投递不能越过终态。
- app/accounts：只拥有安全账号摘要、选择与持久代次；索引和凭据发布共用文件租约，迟到网络结果不能跨过移除代次。
- app/credentials：只拥有 CurrentUser DPAPI 密文读写/删除，不决定账号生命周期；app/auth 只拥有有界官方认证网络会话和短期令牌。
- app/auth_service：组合授权、凭据、索引、刷新单飞和启动身份；前端没有第二份认证状态机或秘密存储。
- app → 壳：错误、身份、目录、互斥、持久化均由用例决定；壳不能复制验证或从文件名重建业务状态。

## 尚未统一为更强协议的边界

cancelled=false 可表示提交已开始或已经结束，当前 status 没有 Committing 枚举；取消受理也不保证回滚IO必定成功，必要时报告失败并保留现场。不得根据 false 猜测成功/取消。

版本规划/实例IO/worker错误仍沿既有ErrorCode投影，分类调整时同步当前调用者。其余未验项以ROADMAP为准；实例读侧迁移已由greenfield精简删除。

未来演进先补对应兼容/故障回归，再改协议。详见 ARCHITECTURE.md、archive/ACCEPTANCE-2026-11-01.md 和本轮 M2 总验收报告。
## DOWNLOAD-PACK M0 接口加法（ds-executor 首接点）

发布者/输入：ds-executor，代码输入 `8b13d1ad0687d4d9f0fdae7e9c96d330647c436b` / `codex/ds-download-pack`；加法于 `CONTRACT_VERSION=2`，2A/2B-1 旧字段与枚举字符串一律不改。本节是 wire 定义与判据，真实目录实现由紧随的 M0 实现 SHA 交付；已发布/已消费 SHA 由两端 CURRENT 与包内发布记录维护。

- `ComponentCatalogEntry.installable: Option<bool>`（wire 可选布尔，`None` 序列化省略）：单独表达「当前安装通路能否尝试」，与 `availability` 的全流程证据语义分离。`supported` 仍要求该版本/组合全流程有证据；「有发行 + 有 adapter」不再等于 supported。无完整证据但有真实版本与真实安装通路时为 `availability=compatibility_unknown` 且 `installable=true`（可尝试、未验证）；无发行/未适配/来源受限/组合冲突一律不可尝试，与 `installable=true` 并存是矛盾形状，由 `ComponentCatalogEntry::validate` / `CatalogSnapshot::validate` 拒绝。`supported` 不允许空 `versions`，判据对整条列出的版本集合成立，不能由个别已验版本推广。
- 集中判据 `ComponentCatalogEntry::can_try_install()`：旧 wire 缺省时只有 `supported` 沿旧判据可尝试；`compatibility_unknown` 缺省保守为不可尝试，须显式 `installable=true` 才进 `CatalogSnapshot::installable_components()`。所有目录筛选/组件选择共用此判据，前端不得另算或用 note 覆盖。
- `GameCatalogSnapshot.empty_reason: Option<String>`（加法，缺省省略）：`versions` 是服务按请求 `channel`/`limit` 投影后的结果；排序/筛选统一由 app 调用 `GameCatalogSnapshot::projected()` 完成，CLI/React 不再各实现一套。源清单失效是 `network_failed` 错误；请求筛选后的合法空集带 `empty_reason` 且 `validate` 通过，无理由的空列表仍被拒绝。
- 已冻结但必须同步消费的错误：`catalog_unavailable`（可重试）与 `catalog_response_invalid`（不可重试）均映射既有 `network_failed`；TS `FailureReason` union/oneOf、运行时守卫、展示与 retryable 规则须与 `fixtures/m5/acquisition-samples.json` 的 `errors` 段一致。保留严格未知枚举拒绝与 Ready+conflicts 负例，不删样本或放宽为任意字符串；这是组合 98/3 红灯的前端闭合项。
- 镜像回退：按`source::metadata_candidates`顺序查询，官方成功或明确403即结束，不为诊断额外访问后续镜像。失败时沿允许候选继续；镜像404/空数组/429/坏响应不冒充官方结论，所有候选失败为顶层`catalog_unavailable`。判定统一在app，前端不另写切源规则。
- 受影响消费者：gpt-executor（TS 镜像/守卫/显示、Tauri 参数与命令注册）、ds-reviewer（组合检查与负例样本）、CLI（不再本地投影）。Greenfield当前字段与消费者同步；可选字段只表达当前业务的未知/未指定，不承诺未发布旧响应兼容；命令名仍取 `CATALOG_GAME_COMMAND`/`CATALOG_COMPONENT_COMMAND`，参数仍包裹 `{ request }`。

### M0 实现口径（ds-executor）

- 已发布首接点 `2025da7a5d9b2bcc5b0f64a96884e7d6ee5df075`（wire/判据/样本）；紧随的实现提交 SHA 由包内发布记录与本人 CURRENT 给出。
- `AppService::game_catalog` 返回按请求投影后的 `versions`（`GameCatalogSnapshot::projected()`），CLI 已改为直接消费、不再本地筛选；合法空集带 `empty_reason`，清单失效仍是 `network_failed` 错误。
- Fabric 目录不再返回 `supported`：真实版本 + 既有 adapter/安装通路为 `compatibility_unknown` + `installable=true`（可尝试、未验证）；无通路为 `not_adapted` + `installable=false`；注册表派生条目全部 `installable=false` 且无编造版本。
- 组件来源探测按策略顺序探测 `metadata_candidates`，官方有效或明确403即结束，不额外请求后续镜像，每个候选分类为有效/无发行/受限/坏响应/不可用；官方 403 不被镜像结果绕过；无有效结果时只有官方候选能下「无发行/受限/兼容未知」结论；全候选失败为顶层 `catalog_unavailable` 网络错误。非成功候选的受限/坏响应/不可用诊断写入 `CatalogSnapshot.failures`，404/空数组作为源事实写入条目 note。
- 受控回归：镜像 404/429/坏响应/5xx + 官方有效、官方 403 不绕过、全失败顶层错误、真实 HTTP 双候选遍历、服务侧投影与合法空集、集中判据与矛盾形状。组合绿灯仍由 ds-reviewer 绑定具体候选 SHA 确认，后端不宣称组合通过。

### Fabric目录与安装边界（greenfield精简后）

- `918e808`将`0.0.0`判无发行的结论已纠正；它是来源声明的no-op映射，游戏身份与映射坐标分离。
- 目录只取当前游戏来源元数据，正常解析版本/错误并返回可尝试状态；不预取安装profile，也不在官方有效后继续审计镜像。来源失败时沿允许候选回退，官方403不绕过。
- 真正安装选定组合时，由source统一校验profile的`inheritsFrom`和loader坐标；React/CLI不各自验证一遍，目录不以附加网络请求重复安装检查。
- 无旧用户格式兼容义务；自有格式变化直接同步Rust/CLI/Tauri/TS。支持证据仍逐组合区分目录、安装和启动，列出版本不宣称已全流程验证。

## DOWNLOAD-PACK M1（ds-executor，已重放到 greenfield 基线）

发布者/输入：ds-executor，`codex/ds-download-pack`，新基线 main `60dfb54`（含 M0 集成 `69bb033` 与 greenfield 精简 `943ebf2`）。M1 原提交 `80c1daa` 与持久性修补 `e2819f4` 已在新区线重放，`CONTRACT_VERSION=2` 与记录格式不变。新增 `<data_dir>/acquisition/requests/<sha1(dedupe_key)>.json` 是 app 私有持久记录，不进 wire、不含凭据或真实个人信息。

- 唯一入口：`AppService::create_and_install(CreateAndInstallRequest) -> Result<CreateAndInstallResponse, CommandError>`；CLI `create-install`；Tauri 以 `{ request }` 包裹同一 DTO。三者共用，不新建安装状态机。
- 请求：`dedupe_key`（1–128 安全字符，不参与路径拼接）、复用的 `CreateInstanceRequest`、可选 `game_dir` 与 `source_mode`。响应：`dedupe_key` / `instance_id` / `job_id` / `created_now` / `resumed` / `request_fingerprint`。**终态仍查 `status(job_id)` / `JobStatusSnapshot` 与 job channel**，响应不宣称安装完成。
- owner/默认：app 唯一持有去重键、持久记录、实例创建与重试决策；`storage::write_atomic_blocking` 原子写；React 只保存草稿。旧实例/旧 job/旧命令行为不变；记录不可读时报错保留现场，不覆盖。
- 幂等/失败继续：相同 key + 相同 fingerprint 复用实例；运行中/已提交复用同一 job；失败、取消或重开后 job 未知时只重启安装（`resumed=true`），绝不重建实例；不同请求复用同 key 返回 `invalid_argument`。创建后立即持久化；记录写失败时回滚本次刚创建的实例，因此不存在「有实例、无记录」；启动后写 `job_id` 失败无法回滚，错误信息带 `job_id` 供继续 `status(job_id)`，单 job 门阻止二次安装。
- 消费者与检查：gpt-executor 消费 `CreateAndInstallRequest/Response` 并用 `job_id` 查既有状态；ds-reviewer 按重复点击/并发/失败继续/重开与取消临界组装候选。受控测试不替代真实公网安装、进入世界或原生窗口证据。
- 已发布 SHA：M1 `80c1daa` + 持久性 `e2819f4`；本次重放提交见本人 CURRENT。前端已消费至 `3e28a15` / `1c106a5`（其树内等价行 `0170f3d` / `645d326`）。中间状态与未验项以本人 CURRENT 为准。

## DOWNLOAD-PACK M2 首接点（ds-executor）

发布者/输入：ds-executor，`codex/ds-download-pack`；加法于 `CONTRACT_VERSION=2`，复用 2A 冻结的 `ResourceQuery`/`ResourceQueryResult`/`ResourceFile`/`ResourceDependency`/`ResourceChecksum`，不新增第二套 DTO 或来源注册中心。首来源为真实 Modrinth v2（`DEFAULT_MODRINTH_API_URL` 可由 `AppConfig`/CLI 诊断覆盖）。

- 最小请求/结果：`ResourceQuery`（分页、精确 game_version/loader、search）→ `ResourceQueryResult`；新增 `ResourceFilesRequest`（project_id + 精确 game_version + 可选 loader + 分页）→ `ResourceFilesResponse`（source/project/version/file 身份、`game_versions`/`loaders`、来源声明的 sha1、必需/可选/互斥依赖、分页与 `empty_reason`/`failures`）。搜索命中不等于存在可安装的具体文件。
- 唯一入口：`AppService::search_resources` / `AppService::list_resource_files`，CLI `resources search|files`，Tauri 以 `{ request }` 包裹同一 DTO。前端不解析来源响应、不从文件名重建事实。
- 浏览展示：空查询按下载量；`ResourceProject` 携带来源封面、下载量、更新时间和项目链接。已核对的中文名/MC 百科映射与中文搜索共用 app 的 `resource_names.rs`，未知译名显示来源原名。文件结果带发行名称、版本号、发布时间、下载量、发行阶段；先按发布时间降序再分页，`available_loaders` 取精确游戏版本在加载器筛选和分页之前的声明。
- 默认/兼容：新字段全可选；旧 2A wire 与样本不变。404 表示「无此项目」并给 `empty_reason`；403/429 与传输/5xx 是 `CommandError`，坏响应是 `catalog_response_invalid`；**网络失败绝不降级为空结果**。只有来源声明同时匹配精确游戏版本与所选 loader 的具体文件才列入；hash 算法为来源声明的 `sha1`，不因接来源关闭既有校验。
- 支持状态：真实文件目前一律 `compatibility_unknown`（发现 + 声明 hash，不冒充全流程已验证）；`supported` 需要下载/安装/管理/启动证据，由后续安装切片按实际结果升级。依赖按 `required`/`optional`/`incompatible`/`embedded` 分别表达，不捆绑、不静默忽略互斥。
- 受管安装（本切片已交）：`ResourceInstallRequest`（instance_id / project_id / game_version / 可选 loader / file_id / 可选 expected_sha1）→ `ResourceInstallResponse`（instance_id / `ResourceReceipt` / reused / `DependencyReport[]`）；`AppService::install_resource`，CLI `resources install`，Tauri 命令名 `RESOURCE_INSTALL_COMMAND="install_resource_file"`。列出文件不等于下载授权：安装时用 `file_id` 重新向来源确认 project、精确游戏版本、loader、主文件 URL 与声明 sha1；`expected_sha1` 与来源现值不符即拒绝（`target_changed`，提示重新解析），不静默装新字节。
- 文件名由来源决定，数据包仍按游戏要求把混合格式的 `.jar` 后缀改为 `.zip`。只有在线整合包使用 `ModpackInstallRequest.name`（CLI `resources pack --name`）命名新实例。
- 受管规则：只写 `<instance game_dir>/mods/<安全文件名>`（文件名去掉分隔符，收据路径不得含 `..`）；用既有 `DownloadManager` 与声明 sha1 校验，字节不符不写收据；同 sha1 已装且磁盘文件仍一致则 `reused=true` 不重复下载；同名文件存在但无收据视为玩家文件，拒绝覆盖；收据 `resource_receipts` 写于 `<data_dir>/acquisition/receipts/`，原子写。依赖按 `required`/`optional`/`incompatible`/`embedded` 报告：缺必需依赖返回 `dependency_missing` 且不下载，已装不兼容依赖返回 `dependency_conflict`，不自动捆绑玩家未选的组件。
- 管理已装内容（本切片已交）：`list_installed_resources`（`RESOURCE_INSTALLED_COMMAND`）/`remove_resource_file`（`RESOURCE_REMOVE_COMMAND`）/`set_resource_enabled`（`RESOURCE_ENABLED_COMMAND`）；DTO `ResourceInstalledResponse`、`ResourceHandleRequest`、`ResourceSetEnabledRequest`，`ResourceReceipt.enabled`（缺省 true，旧收据按启用解释）。CLI `resources installed|remove|enable|disable`。只列本启动器写过的收据，不猜玩家文件。
- 启停只改扩展名（`<file>.disabled`）并更新收据，不重下载；移除只在磁盘文件仍与收据 sha1 一致时删除，否则拒绝并保留（玩家已改过）；收据与实例不匹配时拒绝跨实例操作；这三者都占用 game_dir 协调锁，不与安装/启动抢写。
- **仍未包含**：初始模组与已有实例共用流程的端到端验证、循环依赖、取消，以及真实启动进入世界的证据。受控测试只证明传输、hash、保护、依赖与启停判定，不替代真实安装/启动证据。已发布 SHA 与证据见本人 CURRENT；组合绿灯由 ds-reviewer 绑定具体候选 SHA 确认。

## DOWNLOAD-PACK M3 在线整合包（ds-executor，已交）

- 唯一入口：`AppService::install_modpack(ModpackInstallRequest) -> ImportModpackResponse`；命令常量 `MODPACK_INSTALL_COMMAND="install_modpack"`；CLI `resources pack --data-dir --project --file-id [--name] [--sha1]`。
- 请求只给来源文件身份（project/file），**不传游戏版本或 loader**：包清单拥有这些事实，避免调用方与包声明互相矛盾。`expected_sha1` 与来源现值不符时在下载前拒绝（`target_changed`）。
- 流程：重新向所选来源确认归属与主文件；用既有 `DownloadManager` 校验容器后按对应清单导入（Modrinth `.mrpack`，CurseForge 客户端 `.zip`）。新实例尊重包声明的游戏、组件与 overrides，导入结束删除临时容器。不执行包内脚本，不覆盖既有实例。实例导入后复用游戏安装入口，Forge/NeoForge 安装器可显式指定独立 Java 路径。
- 分类查询：`resources search --category modpack` 走同一 `ResourceQuery`（真实来源 facet `project_type:modpack`），具体包版本沿用 `list_resource_files`。
- 受控测试：非 `.mrpack` 文件被拒且不下载；损坏容器导入失败且不留实例、临时容器已清理；`expected_sha1` 漂移下载前拒绝。真实证据（2026-11-06）：`Simply Optimized & Up to Date 1.20.1`（`IWnOJA2V`/`W2X8ij3C`，17572 字节容器）安装为实例 `i-18e577bd855ebde4-0`，17 个受管模组 + 22 个 overrides，fabric `0.18.4` 取自包声明。
- 未包含：整合包内文件缺失/来源受限时的逐项提示、包内依赖冲突的用户决策、真实启动进入世界。

## DOWNLOAD-PACK M4 光影/材质/数据包（ds-executor，已交）

- 复用同一安装入口：`ResourceInstallRequest.target: Option<ResourceInstallTarget>`（tagged `kind`）。缺省即 M2 的 `mods`，旧 wire 与调用方不变。变体：`mods` / `shader_packs` / `resource_packs` / `data_packs { world_id }`。
- 目录唯一映射在 contract：`mods/`、`shaderpacks/`、`resourcepacks/`、`saves/<world>/datapacks/`；`target.instance_id` 必须与请求实例一致，`world_id` 必须是单段目录名（拒绝 `/`、`\`、`:`、`..`）。
- 类别不互换：安装前用 `source::project_category` 读来源 `project_type`（数据包是带 `datapack` 分类的 `mod`），与 target 期望类别不符即拒绝，且**不下载**——避免光影被写进 `mods/` 后永不加载。
- 数据包必须落在**已存在**的世界：`saves/<world>` 不存在即拒绝，不凭空建世界；运行中的世界不直接写入（安装占 game_dir 协调锁，与安装/启动互斥）。
- 收据与启停/移除沿用 M2 机制（`relative_path` 通用），列出时区分目录。
- 受控测试：光影落 `shaderpacks`、类别错配拒绝且不下载、数据包缺世界拒绝并在世界存在时落到 `saves/<world>/datapacks`、跨实例 target 与 `../escape` world 拒绝。真实证据（2026-11-06）：`Complementary Shaders - Reimagined`（`HVnmMxH1`/`Bqen1mJX`，553397 字节）落到实例 `i-18e574b1dbe7b148-0` 的 `shaderpacks/`，与既有 mod 收据并列。
- 未包含：光影引擎的具体约束（如需要 Iris/OptiFine 才生效）、材质包格式版本判定、数据包在运行中世界的热加载与冲突提示。

## 2026-11-07 终验接点

- 当前资源 wire 沿 `ResourceInstallRequest` / `ResourceReceipt`，没有第二套 DTO。收据 `dependencies` 保存来源声明；收据、同项目判定和依赖匹配以来源区分 ID。receipt_id 同时绑定来源、实例、目标目录和文件，包含数据包世界。
- `list_resource_worlds`：Tauri 参数 `{ instanceId }`，返回 `string[]`；薄壳转 `AppService::list_resource_worlds`。CLI `resources worlds --data-dir DIR --instance ID --json`调用同一用例与序列化。枚举实际可写目录内含 level.dat 的世界；不是第二套世界数据库。
- 模组提交核对实例实际 game/loader；收据与依赖仅由app维护，UI不解析jar/文件名重建事实。隔离资源路径沿当前已安装目录决定，锁仍占根game scope；文件已就绪不代表光影/材质在游戏中已启用。
- 资源直接异步用例尚未拥有统一job/取消接口，不伪装成既有安装job。当前准确范围见[终验](DOWNLOAD-PACK-ACCEPTANCE.md)；原加法记录中的“旧wire兼容”不构成greenfield新增兼容义务。

## LOCAL-VERSIONS-PACK LV-B1 首接点（ds-executor）

发布者/输入：ds-executor，`codex/ds-local-versions`，基线 `adb54d4`（产品基线 `f5a5e72`）。加法于 `CONTRACT_VERSION=2`，不改既有 DTO、枚举字符串或安装/实例任务；首接点 SHA 见本人 CURRENT 与包内通知。生产写入范围仅 contract、CLI、app 用例与本文。

- Wire：`contract/src/versions.rs` 的 `VersionPoolKind`（`managed`/`discovered`）、`VersionPoolSummary`、`VersionPoolSnapshot`、`LocalVersionEntry`、`VersionCategory`（`mod_capable`/`vanilla`/`broken`）、`VersionIssueCode`、`VersionScanScope`/`VersionScanState`/`VersionScanStatus`、`StartVersionScanRequest/Response`、`CancelVersionScanRequest/Response`、`AddVersionRootRequest`、`ListVersionPoolsResponse`；按版本设置 `VersionSettingsOverrides`、`MemorySetting`、`GcSetting`、`GetVersionSettingsRequest`、`SetVersionSettingsRequest`、`VersionSettingsResponse`。命令名常量：`list_version_pools`、`start_version_scan`、`version_scan_status`、`cancel_version_scan`、`add_version_root`、`get_version_settings`、`set_version_settings`。
- 唯一入口：`AppService::list_version_pools` / `start_version_scan` / `version_scan_status` / `cancel_version_scan` / `add_version_root` / `version_settings` / `set_version_settings`；CLI `versions list|scan|status|cancel|add|settings get|set`。Tauri 与 TS 只做薄适配，不重建目录判据、分类或设置校验。
- 池身份：`managed` 池以既有实例 id 为 `pool_id`，由实例 `game_dir` 投影，不二次登记；`discovered` 池的 `pool_id` 为规范化路径摘要（`p-<16 hex>`）。同路径（Windows 忽略大小写）是刷新而非第二池。外部版本目前没有 `instance_id` 字段；稳定身份映射由 leader 的目标解析切片提供，本切片不自行编造。
- 发现：候选根必须有结构证据 `versions/` 且至少一个 `<name>/<name>.json`，同名目录不算；版本行按目录名，解析 `id`、`type`、`inheritsFrom` 链，并用既有 `LoaderRegistry` 识别 `standard`/`fabric`/`forge`/`neoforge`/`quilt`。`json_valid`、`loader`、`client_jar_present`、`supported` 是独立事实：坏 JSON/缺父版本为 `broken` 并给 `issues`，Quilt 因本构建无启动通路为 `supported=false`+`unsupported_loader`，无 jar 的原版仍为 `vanilla` 且可补全。发现阶段只读，不做完整哈希或文件校验。
- 扫描任务：`start_version_scan` 先走已知根（已登记根、实例 `game_dir`、`%APPDATA%/.minecraft` 等常见位置），`include_fixed_volumes=true` 才用单路 `std::fs::read_dir` 顺序枚举固定卷（Windows `GetDriveTypeW` 仅取固定盘）；跳过资产/库/存档/系统目录、目录链接与超深路径。同一 `AppService` 只有一个枚举 worker：运行中再次 `start` 返回同一 `scan_id` 且 `reused=true`，已终止的扫描会被新任务替换。`status` 给增量 `pools`、`current`、`directories_visited`、真实读取 `issues` 与终态；`cancel` 在枚举批次间生效并保留已确认池，终态 `cancelled` 后再次 cancel 返回 `cancelled=false`。进程退出即停止本任务，不承诺重启后续跑。
- 持久化：`<data_dir>/version-pools.json` 是 app 私有登记（`schema_version=1`，记录路径与时间），扫描完成后与手动添加共用同一去重/原子写规则；文件损坏或未知 schema 拒绝覆盖。设置文档为 `<data_dir>/version-settings/<sha1(instance_id)[..16]>.json`，含 `instance_id` 与显式覆盖值；读时校验归属，写前校验内存下限/空标题/空命令等真实输入边界。未保存读为 `updated_unix_ms=0` 与空覆盖，不写默认值。CLI `settings set` 默认把本次给定字段合并进已保存覆盖（未给字段保持不变），`--reset` 才整份替换；wire 仍是整份覆盖文档。
- 边界：设置 DTO 只持久化玩家显式覆盖，`None` 始终表示继承；有效值解析（实例覆盖 > 启动器全局 > 内建默认）与实际生效属 leader 的 `LV-L2` 启动链，本切片不宣称已生效。跨游戏根共享父版本（同一加载器 profile 的父版本在另一根）未在本切片解析，按 `missing_parent` 如实列出；共享布局、原地启动、补全/删除与真实写目录接 leader 明确 SHA。
- 消费者：gpt-executor 消费上述命令/DTO 接版本池、三组计数、行分类与四栏设置读写；ds-reviewer 用双根/同名版本/损坏继承/无 jar/Quilt 样本组装候选。真实窗口、首屏响应与 SSD 深扫性能未在本切片验证，不能以单元/集成测试替代。

### LV-B2 首接点（ds-executor）

- Wire：`contract/src/mods.rs` 的 `LocalModRow`/`LocalModMetadata`/`ModMetadataSource`/`ModIssue`、`ListLocalModsRequest/Response`、`SetLocalModEnabledRequest`、`RemoveLocalModRequest/Response`、`InstallLocalModRequest`、`CheckModUpdatesRequest/Response`、`ModUpdateState`/`ModUpdateRow`/`ModUpdateCandidate`、`ExportVersionZipRequest/Response`；命令名 `list_local_mods`、`set_local_mod_enabled`、`remove_local_mod`、`install_local_mod`、`check_local_mod_updates`、`export_version_zip`。`VersionSettingsOverrides` 加法 `display_name`/`description`/`favorite`（概览个性化，仅展示，不改身份与文件）。
- 唯一入口：`AppService::list_local_mods` / `set_local_mod_enabled` / `remove_local_mod` / `install_local_mod` / `check_local_mod_updates(async)` / `export_version_zip`；CLI `mods list|enable|disable|remove|install|updates` 与 `versions export --instance --target [--overwrite]`。行标识 `row_id` 由后端按根相对路径生成（`row-<16 hex>`），CLI/UI 只回传，后端重新解析真实文件，不接受外部路径拼接。
- 行的事实：以实例真实可写 `mods/` 为底（隔离布局沿既有 `writable_game_dir` 解析，与资源安装同一 `resource_root`）。`*.jar` 为启用、`*.jar.disabled` 为禁用，一行对应一个基础文件名；JAR 元数据优先 `fabric.mod.json` → `quilt.mod.json` → `META-INF/mods.toml`/`META-INF/neoforge.mods.toml` → `META-INF/mcmod.info`，都不存在或解析失败时才回退文件名并给 `issues`（`unreadable_jar`/`jar_too_large`/`metadata_unreadable`）。单 JAR 元数据读取上限 64 MiB；列表不做完整哈希。已有资源收据按文件名合并，给出 `managed`/`receipt_id`/`source_id`/`project_id`/`version_id`/`file_id`/`sha1`；无收据的玩家文件保持 local 行，不冒充来源。
- 本地操作：启用/停用走既有资源规则（收据行调用 `set_resource_enabled`，含依赖/冲突守卫并同步收据；玩家行在 game_dir 协调锁内改名 `.disabled`）。删除：收据行调用 `remove_resource`（磁盘字节与收据不符时保留并报错），玩家行在锁内删除。`install_local_mod` 仅接受 `.jar`，复制到可写 `mods/`，同名默认拒绝、显式 `overwrite=true` 才替换；不创建受管收据。所有写操作与安装/启动共用 game_dir 协调锁。
- 更新检查：只查有收据且来源可确认的行；按收据 `source_id`/`project_id`/`game_version`/`loader` 走既有 `list_resource_files`，比较最新文件 id：同日为 `up_to_date`，不同为 `update_available` 并给候选（file/version_number/checksum）；无兼容文件为 `no_compatible_release`；来源未知或无收据为 `source_unknown`/计入 `unverified_rows`；单行查询失败为 `check_failed` 并带 message，不中断其他行。检查只读，不自动替换文件。
- 基础导出：`export_version_zip` 在所选路径生成包含 `ylmcl-export.json`（格式/实例/游戏与加载器清单/启用 Mod 与收据校验值/排除项）、启用 Mod（归档内扁平 `mods/<file>`，禁用项不收）、可写目录 `config/` 的 ZIP；世界/存档/日志/缓存/启动器状态永不收录。归档为 stored（无压缩）ZIP，写入同目录临时文件后单次 rename 发布；同名目标默认拒绝，`overwrite=true` 才替换。条目上限 4096、总量 512 MiB。
- 边界：外部未登记版本的 Mod/导出需要 leader 的目标解析接点；当前沿用与资源安装相同的实例可写目录解析，leader 发布 `register_local_version`/`instance_directories` SHA 后改为单一目录来源。设置有效值（内存/窗口/隔离/进服）仍在 leader `LV-L2` 启动链，本切片只持久化覆盖。真实 JAR 元数据、游戏内启停、更新替换、ZIP 解包和原生窗口均未在本切片实测；受控测试只证明行事实、锁内操作、收据同步与归档形状。

### LV-B3：接入 leader 目标解析与首次扫描触发（ds-executor）

- 已接入 leader LV-L1A 产品提交 `6c97aae`（merge 提交 `532afc5`，按本包 Git 委托消费明确 SHA）。`LocalVersionEntry.instance_id` 加法：发现行在 `register_local_version` 后带稳定实例 id，可直接走 `select_instance`/`launch`；坏版本仍登记（空组件）并保留诊断。
- 扫描/添加登记：`add_version_root` 与扫描 worker 对每个有版本文档的目录调用 `register_local_version(game_root, folder, components)`。组件只来自链上可证事实：始终有 `game`；加载器版本仅从真实库坐标（`net.fabricmc:fabric-loader`、`org.quiltmc:quilt-loader`、`net.minecraftforge:forge`、`net.neoforged:neoforge`）提取，提取不到不编造加载器组件。登记失败的行保留并给 `registration_failed`，不消失。
- 池归属：扫描不再遍历启动器内置实例的游戏根（已知根与固定卷均跳过），`list_version_pools` 仍把受管实例投影为 `managed` 池；`source.id=local-version` 的外部登记实例从 managed 投影排除，只作 `discovered` 池出现。读取已登记根时按根+目录确定性补出 `instance_id`，不靠 GET 写盘。
- 首次自动扫描：`VERSION_SCAN_BOOTSTRAP_COMMAND="version_scan_bootstrap"`、`VersionScanBootstrapResponse{should_auto_scan, active_scan}`、`AppService::version_scan_bootstrap`；标记持久在 `<data_dir>/version-scan.json`（schema 1），先写标记再返回 true，同一数据目录只自动触发一次，重启不再自动扫描；手动 `start_version_scan` 不受该标记限制。CLI `versions bootstrap`。
- 共享目录写入：资源/Mod 解析统一走实例 `writable_game_dir`；外部本地版本若与其它版本共用游戏根（`shared_writable_dir`），列表/定位/导出可读，但资源安装、启停、删除与本地 Mod 安装返回 `invalid_argument`，要求使用版本专属隔离目录，不自动搬移或合并。
- 未验：真实原生窗口中的扫描登记与启动、固定卷深扫、共享目录真实布局、游戏内启停/更新替换/ZIP 解包；leader 的补全/删除与设置生效仍在后续切片。受控测试只覆盖登记、池归属、首次触发与共享写拒绝。

### LV-B4：补全/删除入口与 Mod 精确路径（ds-executor）

- 已接入 leader LV-L1B 产品提交 `de415bd`（merge `b2128e0`）。补全沿用既有安装链：`AppService::instance_install_request` / `start_instance_install` 对外部 `instance_id` 返回版本目录名与游戏根，CLI `versions repair` 复用同一 job 事件/终态路径；版本 JSON 由 leader 保留。
- 删除 wire：`VERSION_DELETE_PREVIEW_COMMAND="local_version_delete_preview"` → `LocalVersionDeletePreviewRequest/Response`（`instance_id`、`version_id`、`game_root`、实际 `version_dir`、`version_dir_exists`）；`VERSION_DELETE_COMMAND="delete_local_version"` → `DeleteLocalVersionRequest{instance_id, confirmed_path}/Response`。`AppService::local_version_delete_preview` / `delete_local_version_confirmed`；`confirmed_path` 必须与预览路径一致，否则拒绝，删除覆盖版本目录内文件并移除启动器登记。CLI `versions delete-preview|delete --confirm-path`。
- `LocalModRow.disk_path` 加法：实际磁盘文件（禁用项为 `.disabled` 全名），`relative_path` 仍是规范化活动身份；shell 可据此定位真实文件，不需要自行拼接。`LocalModMetadata.contained_mods` 加法：JAR 声明的全部 Mod id（Fabric 嵌套 `jars`、Forge/NeoForge 多个 `[[mods]]`、`mcmod.info` 多条目），`mod_ids` 仍为主 id，供详情列出包含的 Mod。
- 边界：删除是不可逆外部目录操作，只对 `local-version` 外部实例提供；`de415bd` 已包含父引用检查（同根其他版本通过 `inheritsFrom`/`jar` 指向目标目录时拒绝并说明引用来源），删除成功还会清除指向它的启动器选中项。补全/删除的真实窗口与游戏内结果、共享布局均未实测。

### LV-B5：版本行封面来源（ds-executor）

- `LocalVersionEntry.cover` 加法：`VersionCoverKind` 为 `broken`（红石块）、`player_image`（真实 `image_path`）、`loader_default`（按行上 `loader` 由 React 选图）、`vanilla`（工作台）。优先级：坏版本文档 > 玩家图 `<version_dir>/.ylmcl/cover.png|jpg|jpeg|webp` > 加载器默认 > 原版。Rust 只给来源与真实路径，内置图资源映射仍由 React 维护；整合包封面当前启动器导入器未持久化，故不猜测。
- 未验：真实原生窗口中的封面渲染与玩家图替换；受控测试只覆盖四类来源与优先级。

### LV-L2 接点 wire（ds-executor 发布，实现归 leader）

- 已接入 leader LV-L2A `37a3d57`（cherry-pick `1785b3e`）：按版本 Java/内存/JVM/游戏参数/GC/自动进服/启动前命令/库文件检查在现有 launch 入口生效，无新增 wire。
- `VersionSettingsOverrides.login` 加法（`VersionLogin`：`inherit`/`offline`/`online{account_id?}`）：只持久化玩家选择，空 account id 拒绝；实际登录解析沿现有账号链，由 leader 的后续启动切片消费。CLI `versions settings set --login <inherit|offline|online> [--login-account ID]`。
- `ModUpdateApplyRequest/Response` 与 `MODS_APPLY_UPDATE_COMMAND="apply_local_mod_update"` 已冻结：请求绑定 `instance_id`/`row_id`/source/project/version/file ids、`expected_sha1`（40 hex）与单段 `file_name`；`validate` 拒绝空字段、坏校验值和路径片段。`ModUpdateCandidate.version_id` 是候选发行版身份，前端必须用它提交 apply，不能用当前已装行的 version_id。实际下载、校验与失败回收替换事务由 leader LV-L2 实现，本切片只发布 wire。
- 隔离一致性：资源安装、Mod 列表/写操作与 ZIP 导出已共用实例 `writable_game_dir`；启动与补全由 leader launch/install 链解析同一实例目录。当前未出现第二套目录规则；若后续启动脚本新增 native 入口，应携带 `instance_id` 复用该链，而不是另算路径。
- 已接入 leader LV-L2B 产品 `3f78b04`：隔离切换在版本设置文件锁与 game_dir 协调锁内校验并拒绝会让运行中版本换目录的修改；`VersionLogin` 在启动入口消费（`online{account_id?}` 缺账号时要求 shell 选择账号，`offline` 固定离线身份）；Mod/资源写操作先取得 game_dir 协调锁再解析可写目录。
- 已接入 leader LV-L2C 产品 `62e77ea`（cherry-pick `580caeb`）：`AppService::apply_local_mod_update(ModUpdateApplyRequest)` 复用原来源与下载器，校验候选文件身份、实际游戏/加载器、`expected_sha1` 与已安装旧 JAR，保留原文件名、行 id、收据 id 与启用状态；全局或版本 `disable_mod_updates` 时 check/apply 都返回明确错误。CLI `mods apply-update --row <ROW_ID> --source <ID> --project <ID> --version <ID> --file <FILE_ID> --sha1 <40HEX> --file-name <NAME>`。
- `VERSION_EXPORT_LAUNCH_SCRIPT_COMMAND="export_version_launch_script"`、`ExportVersionLaunchScriptRequest{instance_id,target_path,overwrite}`、`ExportVersionLaunchScriptResponse{target_path}`：`AppService::export_version_launch_script` 生成 Windows `.cmd`，内容调用当前安装的启动器 `--launch-instance=<instance_id> --data-dir="<绝对数据目录>"`。launcher 路径取服务进程的 `current_exe`，数据目录取服务配置，JS 只传实例与保存位置；目标必须是 `.cmd`，默认拒绝覆盖，同名 `overwrite=true` 才替换。转义由 Rust 生成端负责：字面 `%` 写成 `%%`，开头 `setlocal DisableDelayedExpansion` 让 `!` 保持字面，含空格与中文的路径原样放入双引号；shell 不复制这些规则。

### 主控终验产品 `2635c6d`

- 版本封面走 `get_version_cover`、`set_version_cover`、`read_version_cover`，以实例身份限定可读取的封面。发现池可识别外部 PCL 整合包封面及独立客户端 JAR，手选封面写入启动器数据。Mod 行的 `icon_png_base64` 是来自实际 JAR 的可选 PNG。
- `version_memory_preview` 通过 AppService 返回系统内存与当前草稿的有效分配。启动用相同的分配策略。支持版本的自定义信息进入游戏版本标签，Windows 窗口标题由启动进程的窗口监视器应用。
- `LocalVersionDeletePreview.managed` 区分受管实例与外部版本，确认和写入均以预览的实际目录为准。启动脚本与窗口启动共用 AppService 的版本设置和实际目录。

## 社区来源：Modrinth / CurseForge

- 搜索、发行版、单文件安装及整合包请求共用 `source`：缺省为 `modrinth-v2`，显式 CurseForge 使用 `curseforge-v1`。项目/发行版返回 `source_id`；UI 原样回传，CLI 用 `--source curseforge`。两个来源都复用 AppService、下载校验与实例管理。
- CurseForge 元数据走[官方 API](https://docs.curseforge.com/rest-api/)。key 只由 Rust 向官方 API 发送；Tauri 设置和 CLI 经同一个 `AppService::configure_curseforge` 用只读批量请求验证后写入 Windows DPAPI，避免缓存的 GET 造成误判，配置见[开发入口](DEVELOPMENT.md#curseforge-本机配置)。作者禁止分发、文件不可用或无官方 URL 时标 `source_restricted`；缺 SHA-1 或容器不支持时标 `not_adapted`。限制状态可列出文件、跳到项目页；不猜 CDN 地址。
- 在线客户端 `.zip` 按 `minecraftModpack` 清单版本 1 解析游戏、Fabric/Forge/NeoForge、必需文件与 overrides。按官方 ID 批量解析文件并在创建实例前拒绝缺失或受限的必需项；同一导入器负责文件校验和失败清理。整合包可引用模组、材质包和光影包；需要具体世界的文件须由包自己的 overrides 布置。本地文件导入仍为 `.mrpack`。
