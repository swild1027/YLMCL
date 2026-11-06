# M5 设置契约样例

M5-0 冻结的 `LauncherSettings` 样例，供 Rust serde 守卫、CLI 映射与前端/Tauri 消费共用。样例只描述 wire 形状，不代表功能已接入；真实下载、社区来源、展示与辅助行为在 M5-1 之后实现。

- `launcher-pre-m5.json`：M5 之前的 `launcher.json`，没有 `settings` 键；读取必须是旧缺省，且不得因读取而重写。
- `settings-defaults.json`：`LauncherSettings::default()` 的完整序列化结果（旧缺省）。
- `settings-full.json`：所有分组字段都非缺省的样例，用于逐字段对照 TS/Tauri 镜像。

约定：

- 三个来源族独立：`sources.file_downloads`、`sources.version_list`、`sources.community_resources`，值均为 `official_first` / `mirror_first` / `official_only`。
- 并发沿用 `ConcurrencyLimit` 的 `guarded` / `auto` / `fixed { level }`，后端范围 1–256。
- 限速为 `unlimited` 或 `bytes_per_second { bytes_per_second }`，0 不是合法限速。
- 目录为可选绝对路径；缺省表示沿用现有实例目录/缓存行为。
- 未知枚举字符串必须报错，不得猜测或回退到缺省。

## M5-2A 获取契约冻结样本

`acquisition-samples.json` 是统一下载中心的 wire 形状样本集（contract v2 加法），供 Rust serde 守卫、CLI/Tauri 与前端 TS 镜像共用；只描述形状，不代表功能已接入。全文为虚构值，不含真实来源、账号、路径或凭据。

- `contract_version`：样本冻结于 `CONTRACT_VERSION=2`，由 Rust 测试守卫。
- `catalog`：精确 `game_version` 下的六类 `CategoryCapability` 与动态发现组件。`game`/`mod` 为 `first_slice`，其余四类为 `extension_pending` 并带 `extension` 包号。组件 `id`/`group` 均为来源字符串；样例中的 OptiFine 等名称只是数据示例，**不构成白名单**。`availability` 六种状态分别表达"该版本未发布/尚未适配/来源受限/组合冲突/已支持/兼容未知"，目录中可见不等于可安装；改游戏版本必须重新求解。
- `query` / `query_result` / `empty_result`：分页（缺省 limit 20，最大 50）、搜索命中与空结果解释。网络或来源失败走 `CommandError`，不得伪装成空结果；命中项目不等于存在匹配的具体文件。
- `file`：project/version/file 三级 ID、来源声明的 hash 算法与值、必需/可选/互斥依赖及兼容状态；不为接新 hash 关闭既有校验。
- `preview`：安装目标（新实例/已有实例/世界/仅下载文件）、变更摘要、`fingerprint` 与 `status`。预览后目标或组件变化须重求解并拒绝提交；`files_only` 的结果不得记为已安装。
- `task`：复用既有 `StartInstallResponse.job_id`；`dedupe_key` 去重，`resume_of` 保留"创建成功/安装失败"的继续记录；状态仍查 status/`JobStatusSnapshot`，不新建任务系统。
- `errors`：无目标、目标变化、无兼容文件、四类可用性原因、依赖/校验失败、单安装忙碌、重复提交、创建成功安装失败与类别扩展待交的失败样例；`code` 沿用既有 `ErrorCode` 字符串，`reason` 是加法结构化原因，`retryable` 由原因唯一决定。

约定：所有可选字段有缺省；未知枚举字符串必须报错；2A 段落不实现真实查询、组件解析、一次安装或 M5-2B~2F 功能。

## M5-2B-1 目录接点样本（形状冻结）

`acquisition-samples.json` 新增段落仍是虚构 wire 形状，不代表功能已接入或真实来源已验：

- `game_catalog_request` / `game_catalog`：官方游戏版本目录的请求（`channel` 可选、`limit` 1–1000）与响应（`source_id`、来源新鲜度标记 `as_of`、`latest_release`/`latest_snapshot`、按来源 `released` 排序的 `versions`）。`channel` 为 `release`/`snapshot`/`historical`/`unknown`，来源出现新类型时标 `unknown` 而不猜成正式版；空 `versions` 不是合法目录结果，清单获取失败必须作为错误返回。
- `component_catalog_request` / `component_catalog`：按**精确** `game_version` 查询组件的请求与响应。响应复用 2A 的 `CatalogSnapshot`，加法字段 `failures` 逐来源记录机器可读失败、`empty_reason` 解释真正的空目录；`components` 与 `failures` 均为空且无 `empty_reason` 的形状被 `validate` 拒绝，网络失败不得伪装成「没有组件」。版本变化使整个快照失效（`selection_is_stale`），须重新查询而不是保留旧选择。
- `errors` 新增 `catalog_unavailable`（`network_failed`，可重试）与 `catalog_response_invalid`（`network_failed`，不可重试），以及 429 受限与兼容未知样例；它们与 `not_released_for_game_version`、`not_adapted` 及「无结果」互不等价。

两个目录命令名由 Rust contract 常量 `CATALOG_GAME_COMMAND` / `CATALOG_COMPONENT_COMMAND` 唯一给出；前端按这两个名字接 native/Tauri，不另猜 invoke 名。首接点 SHA 冻结可调用签名与形状；随后实现 SHA 已交真实官方清单、一个真实组件来源与 CLI `catalog` 调用。本节样本仍是虚构 wire 形状，不能当作真实来源或受控测试证据，两类证据在交付记录中分别报告。

## DOWNLOAD-PACK M0 样本加法

- `component_catalog`：`example-loader-a` 显式 `installable: true`；新增 `example-tryable` 为 `compatibility_unknown + installable: true`（可尝试但无全流程证据）；`example-unknown` 不带 `installable`，演示旧 wire 缺省的保守默认。负状态条目不带该字段，且不允许与 `installable=true` 并存。
- `CatalogSnapshot.installable_components()` 现在走 `can_try_install()` 集中判据；`GameCatalogSnapshot.empty_reason` 是合法空集标记，样本中缺省省略；服务返回的 `versions` 已按请求投影。
- `errors` 段的 `catalog_unavailable` / `catalog_response_invalid` 需前端 TS union、运行时守卫、展示与 retryable 规则同步；严格未知枚举拒绝与 Ready+conflicts 负例保留。
