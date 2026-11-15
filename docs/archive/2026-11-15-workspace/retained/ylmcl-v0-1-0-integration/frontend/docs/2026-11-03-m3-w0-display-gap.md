# M3 W0 前端展示差距（2026-11-03，gpt-executor）

性质：W0 前端准备项的只读梳理，不修改页面与生产代码。冻结样例来自 M3-0 / M3-1（`fixtures/m3/`、`crates/ylmcl-core/tests/m3_samples.rs`）。目标不是新增版本/loader 专属页面，而是确定 M3-4 统一展示所需的最小改动。

## 1. 现有 DTO 已能表达的事实

- [instances.rs](../../crates/ylmcl-contract/src/instances.rs) 的 `InstanceSummary`（143-165）已带：
  - `source`：`InstanceSource { kind, id, adapter?, note? }`（61-69）；
  - `components`：`InstanceComponent { id, version, source? }`（86-92），基础版本固定为 `game`（167-175）；
  - `java`：`InstanceJava { path, major? }`（96-101），未观测到 major 时保持未知；
  - `identity`、`memory_mb`、`install_revision`、`installed`、`selected` 与时间戳。
- `ListInstancesResponse` 带 `issues: InstanceIssue[]`（180-193）；坏记录路径与消息可展示，原文件不重写。
- `CreateInstanceRequest`（112-124）只有 `name/version/source?/java?/player_name?/memory_mb?`，没有 loader 字段。
- 前端消费镜像 [nativeInstancesGateway.ts](../../frontend/src/lib/nativeInstancesGateway.ts) 与 contract 一致（18-38、71-94），命令面封闭（97-137），没有第二份 localStorage 业务真相。

## 2. 现有原生页面已覆盖的部分

- 列表行展示 `components` 的 `id: version` 与安装标记（[NativeInstances.tsx](../../frontend/src/pages/NativeInstances.tsx) 188-195）。
- 详情展示 `source.kind`/`source.id`、`java.path`/`java.major`、`schema_version`/`install_revision`（237-247）。
- 问题记录、创建、改名、选择、安装/校验、运行配置与运行观察均有入口（200-224、227-353）。
- 运行反馈与错误由 [NativeRuntime.tsx](../../frontend/src/components/NativeRuntime.tsx) 统一承担：会话状态、退出码、日志、启动错误（29-76、135-166）。

## 3. 立即能用现有 DTO 补的最小展示（不新增契约）

1. 详情区增加 `components` 列表（`id` / `version` / `source`）。现有列表行只显示拼接文本，详情没有组件区；数据已在 DTO 中。
2. 展示 `source.adapter` 与 `source.note`（当前只显示 `kind`/`id`）。这能让“官方/Fabric 适配器修订”可读，不需要前端推断。
3. 列表行可在不增加高度的前提下附 `source.kind` 或 Java 主版本；纯展示，仍以详情为准。
4. 创建表单可以显式传 `source`（DTO 已可选），但选择项与语义要等第 4 节冻结后再接入；本轮不先造 UI。

## 4. 必须等后端契约冻结后才能接的部分

1. **loader/source 选择**：`CreateInstanceRequest` 无 loader，`StartInstallRequest` 无 loader/source；app 安装请求只插入请求文档，实例拒绝非 `game` 组件（W-089，`crates/ylmcl-app/src/install.rs:235-252`、`crates/ylmcl-core/src/install_plan.rs:1392-1419`、`crates/ylmcl-app/src/launch.rs:105-130`）。前端不能按版本名推断 loader。
2. **支持状态与 Java 需求**：M3 支持矩阵当前只在 [support-matrix.json](../../fixtures/m3/support-matrix.json)（6-81），没有进入 contract。`InstanceSummary` 没有 required Java major 或 support stage；页面不能自算，也不能把 `java.major` 已观测值当作“支持通过”。需要后端显式字段或能力 DTO 后再展示。
3. **安装/导入的组件与冲突状态**：现有 job 反馈可用；M4-1/M4-3/M4-4 的组件升级、导入冲突与修订保留需要 contract 扩展后再接，不在前端另造状态机。
4. **读侧迁移**：R4 现状（W-090）表明列表读取仍可能迁移写盘。M3-4 的“列表只读 + 显式迁移”必须先由后端关闭，前端随后接坏记录诊断与导入，不能把读列表当迁移触发器。

## 5. 建议的最小改动顺序

1. 先做第 3 节的纯展示项（详情组件、source.adapter/note），不触碰契约。
2. contract 冻结 loader/source 引用与 required Java/support 状态后，再接创建、安装选择与状态展示。
3. M3-4 再统一来源、组件、Java、支持状态与错误反馈，并做迁移/重开回归；保持现有页面为唯一入口，不新增版本或 loader 专属页面。

## 6. 边界

- 不恢复已被 H-027 撤销的视觉方案，不改页面布局/主题/人物。
- 不把 preview 的 mock `loader/version` 当作业务真相；原生页面只消费 Gateway → AppService。
- 不让 UI 推断 loader、Java 匹配或支持状态；未冻结的能力明确显示“未知/未提供”。
- 不在本切片实现导入或安装器页面分支。

## 7. 2026-11-03 W1 进展

- 已实现第 3 节第 1-2 项的纯展示：详情区组件行（`id` / `version` / `source`）、`source.adapter` / `note`，以及 Java 主版本未观测时的显式文案。格式化集中在 [instanceDisplay.ts](../src/lib/instanceDisplay.ts)，页面只消费该结果。
- 测试：[instanceDisplay.test.ts](../tests/instanceDisplay.test.ts) 3 passed / 0 failed，覆盖来源可选字段、vanilla/Fabric 组件形状与未知 major；前端全量 82 passed / 0 failed；tsc、native 与 preview 构建通过。
- 未实现 loader/source 选择、required Java/支持状态与导入；仍等 contract/AppService 冻结和 R4 读侧迁移关闭。

## 8. 2026-11-03 W2 前端结构门核查

核查范围：原生模式页面、Native 网关与展示格式化；目标是确认“无版本/loader 专属页面、无第二业务真相、刷新重读权威快照、坏记录可诊断”。未接 M3-2/M3-3，也未做真实窗口回归。

| 检查项 | 结果 | 依据 |
| --- | --- | --- |
| 原生路由无版本/loader 专属页面 | 通过。原生模式只接 `home/instances/downloads`，其余路由显式不可用。 | `frontend/src/App.tsx:402-421` |
| 原生页面/网关无版本名或 loader 分支 | 通过。`frontend/src/**/Native*.{ts,tsx}` 未出现 `1.20.1`、`1.21.1`、`1.8.9`、`fabric`、`loader` 分支。 | 定向搜索 |
| 无第二份业务真相 | 通过。原生页只读 Native Gateway；`localStorage` 仅在 preview gateway 的预览存储。 | `frontend/src/lib/nativeInstancesGateway.ts:1-3`、`frontend/src/lib/gateway.ts:19,280-285` |
| 刷新重读权威快照 | 通过。实例页每次 `list()` 读取服务结果，展示使用该快照；没有本地落盘再回写。 | `frontend/src/pages/NativeInstances.tsx:41-81` |
| 坏记录可诊断 | 通过。`issues` 的路径与消息直接展示，原文件保留语义在契约注释中。 | `NativeInstances.tsx:200-224`、`crates/ylmcl-contract/src/instances.rs:180-184` |
| Java 页面文案与现有能力一致 | 不通过 → 已修正。旧文案称“Java 检测、选择及实例绑定服务尚未接入”，与实例运行配置可指定 Java 路径矛盾；改为“独立 Java 环境页尚未接入；当前可在实例运行配置中指定 Java 路径，实例详情展示已观测主版本”。 | `frontend/src/components/NativeUnavailable.tsx:8` |
| 支持状态/required Java | 阻塞。契约无字段，前端不自算。 | 第 4 节 |
| 列表读取不再迁移写盘 | 阻塞。属后端 instances 读取路径（W-090/R4），前端无法验证通过。 | W-090 |

结论：M3-4 的前端结构门在当前契约下没有发现第二状态或版本分叉；唯一实际缺陷是 Java 不可用页的误导文案，已按现有能力修正。支持状态、真实组合与读侧迁移仍等后端。

## 9. 2026-11-03 W2 真实窗口展示回归

- 候选：`production_sha256=700c65a1…`（143 文件），release SHA-256 `1AE38758D4409400C5250D1D1812D69E540046629540F46EA840422DC9D9738D`；工作区 exe 为 Low（RID 4096），暂存到正常目录后运行时 RID 8192。
- 测试数据：隔离数据目录 `target/w2-window-data/20261103T130051Z/`，实例 `W2 Display`；`components` 为 `game: 1.20.1（create-instance）` 与手工加入的 `fabric-loader: 0.20.1（fabric）`（镜像冻结样例形状，不代表后端已安装 Fabric）；来源 `official · mojang · 适配器 mojang-version-manifest-v2`；Java 路径存在但 `major` 未观测。
- 结果：窗口首屏 949ms；实例列表行显示 `game: 1.20.1 · fabric-loader: 0.20.1`；详情区显示组件、`Java：主版本未观测 · <path>` 与来源 adapter。截图见 `frontend/test-results/w2-window/20261103T130051Z/window-print.png`。
- 回归中发现并修复：原先 Java 行把长路径放在前面且缺换行，主版本状态被截出可视区；现改为状态在前、路径在后，并给组件/Java/来源三行统一换行。修复后重截确认。
- 限制：只验证已有 DTO 字段的渲染与上述文案；未做安装、账号、游戏或交互；手工加入的 Fabric 组件是展示夹具，不是 M3-3 真实安装证据。

## 10. 2026-11-03 W2 收尾：附加组件创建与真实 Fabric 实例联调

- 后端 W2 已 implemented，contract 新增 `CreateInstanceRequest.components`（`Vec<InstanceComponent>`）；后端只接受单个精确 `fabric` 组件，`source` 缺省时按 loader 推断 `third_party/fabric-meta`（`crates/ylmcl-contract/src/instances.rs:111-129`、`crates/ylmcl-app/src/instances.rs:948-1020`）。
- 前端消费：`CreateInstanceRequest` 增加可选 `components`；创建表单增加可选“附加组件 ID / 精确版本”，两者必须同时填写，留空创建纯原版；不新增 Fabric 专属页面或分支。
- 真实实例联调：读取 ds-executor 的 `target/m3-e2e-fabric/data`（只读），实例 `fabric-1201` 为 `components=game 1.20.1 + fabric 0.20.1`、`source=third_party/fabric-meta/fabric-loader-profile-v2`、`installed=true`、`install_revision=1`。
  - 首次窗口首屏 1633ms，列表显示 `game: 1.20.1 · fabric: 0.20.1`，详情显示组件、`Java：主版本未观测 · <path>`、来源 adapter、安装修订 1。
  - 同一数据目录重开一次，首屏 1937ms，组件/来源/修订一致；`instance.json` 与 `launcher.json` 前后 SHA-256 不变（`CF4759EE…` / `F8CBD84B…`），本轮列表读取未写回。
- 构建事故记录：本轮曾在同一次构建中先 `vite build --mode native`、后 `vite build`（preview），Tauri 把 preview 资源嵌入 release，窗口显示 mock 首页且没有 startup 指标。必须以 native 构建最后落地再编壳；`candidate-final.json`/`staging-final.json` 记录最终 exe `4FE879B6…`。
- 限制：创建表单的真实点击流程未做（WebView 内容不暴露给 UIA）；支持状态/required Java 仍未进入 contract；legacy schema 0 的读侧迁移仍是后端开放项（本轮只证明 schema v1 只读）；Fabric 启动在 remap 阶段失败，本窗口证据不构成 M3-3 启动或可玩性验收。

## 11. 2026-11-03 W3 前端 M3 UI/迁移回归

候选：`production_sha256=37c03781…`（145 文件），release `E1E787D4CBC0AF50CA542F570DE4C377C3D2E88E0EBB77AA9469063080D86BBE`；工作区 exe Low，暂存后运行时 RID 8192。

| 场景 | 结果 | 证据 |
| --- | --- | --- |
| legacy schema 0，列表只读（无选中实例） | 通过。窗口首屏 1189ms；目录仍为 `legacy-1201`，`instance.json` / `launcher.json` 散列前后不变。 | `window-legacy-no-select.png`、`legacy-no-select-after.json` |
| legacy schema 0，选中实例打开详情 | **不通过 → 后端阻塞**。详情会出现会话观察 `NativeRuntime`，窗口启动后目录被改名为派生 id，旧文档被迁移。 | `legacy-selected-before.json`、`legacy-after-window.json`、`window-legacy.png` |
| 三个原版真实实例（m3-1201/m3-1211/m3-189） | 通过。首屏 1614ms；列表显示 `1.20.1` / `1.21.1` / `1.8.9` 与当前实例，详情来自权威快照；三份 `instance.json` 与 `launcher.json` 散列前后不变。 | `window-vanilla.png`、`vanilla-hashes-before/after.json` |

根因定位：`crates/ylmcl-app/src/runtime.rs:1424-1439` 的 `list_instance_sessions` 使用 `instances::find`，而 `instances.rs:1101-1103` 的 `find` 固定 `RegistryWrite::Migrate`；页面详情自动挂载会话观察，所以“选中即迁移”。`find_read_only`（`instances.rs:1107-1109`）已存在并注明“Show must not finish a migration”，会话列表应改用它；这是后端 owner 的小修，不应由前端绕过或移除会话观察。

附：本轮先用了 W-100 之前构建的 debug CLI 复现旧迁移，重建 `ylmcl-cli` 后才得到只读列表结果；native release 也必须在 W-100 之后重建。该过程证明不能用旧二进制判断当前结构门。

修复复验（W-105）：`runtime::list_instance_sessions` 已改用 `instances::find_read_only`；定向测试 `listing_instance_sessions_does_not_migrate_a_legacy_instance` 1 passed，fmt/clippy EXIT=0。重建 release `37F2850E…` 后，选中 legacy 实例首屏 1859ms，目录仍为 `legacy-1201`，`instance.json` / `launcher.json` 散列前后不变，详情正常显示（`legacy-fixed/window-print.png`）。

结论：修复后，列表、详情与会话观察路径均不再触发 legacy 迁移；M3-4 的读侧结构门在真实 UI 路径上通过。`install/launch/rename/config` 等拥有实例的显式操作仍保留 `Migrate`，符合计划边界。

## 12. 2026-11-03 W4 前端就绪差距（M4-4）

W4 前端是 M4-4“实例修订、组件变更与统一前端”。当前后端 M4-1 执行器尚未交付、M4-2/M4-3 未开始，contract 还没有导入/修订/组件变更 DTO，因此本轮只做接入差距梳理，不改生产页面。

**已有可复用的安装任务展示**
- `JobStatusSnapshot { status, progress?: {completed,total}, failed_files?, ... }` 与 `JobEventDto { progress | progress_dropped | finished }` 已存在（`crates/ylmcl-contract/src/commands.rs:333-390`）。
- 前端 `tauriGateway.ts:25-40` 映射这些类型；`NativeConnection` 已展示任务状态、事件、失败文件与取消，不需要第二套任务状态机。
- 安装器步骤进度可以复用 job progress/events，但需要后端先冻结“安装器步骤事件”的稳定语义；在此之前前端只显示现有事件，不猜步骤。

**必须等契约/能力冻结的部分**
1. 导入冲突：没有 `.mrpack` 导入请求/响应、冲突列表或 preview/commit DTO；M4-3 未开始，前端不做导入页面。
2. 组件升级/维修/修订：`InstanceSummary` 只有 `install_revision` 与 `components`，没有显式变更请求、目标修订或失败回滚信息；M4-2/M4-4 后端未交付。
3. 旧修订保留与失败回滚展示：没有修订历史/旧修订可用性字段，不能由前端推断。
4. 用户 mods/config 归属：没有可展示的受管/用户文件区分字段；恢复与维修逻辑应由后端拥有，前端只展示结果。
5. 安装器失败语义：现有 job 失败/事件可显示，但安装器步骤、安装器 Java、产物校验失败需要后端事件或错误码先冻结。

**建议的最小契约顺序**
1. 后端 M4-1 冻结安装器步骤事件（步骤 id/名称、阶段、工具、成功/失败摘要），复用 job channel。
2. M4-2 提供显式组件变更/维修请求与返回的新修订；前端展示“旧修订仍可启动/新修订失败保留旧”。
3. M4-3 提供本地 `.mrpack` preview/commit、冲突与必要依赖结果；前端只做统一展示与确认。
4. M4-4 按上述顺序接入，不新增 Forge/NeoForge/包来源专属页面。

**W4 前端当前可做/不可做**
- 可做：继续使用现有任务页；在契约冻结后补安装器步骤展示。
- 不可做：导入页、组件升级页、修订历史页、回滚操作；也不得在前端读 `.mrpack` 或推断安装器状态。
- 发布门 R2/R3 仍独立，不由 W4 功能完成抵消。

## 13. 2026-11-03 W4 前端展示收尾（M4-4 第一类，不新增契约）

候选：release `C01A7C55DD803DA4705E9340A1B195F5F73B81768FD26043B9CF335D14725AE4`（13,173,760 bytes）；工作区 exe 为 Low，暂存到 `%LOCALAPPDATA%\YLMCL\dev-builds\c01a7c55…` 后运行时 RID 8192。

**改动**
- 列表行组件文本改用 `describeInstanceComponents`，与详情一致显示 `id: version（source）`；原先列表只拼接 `id: version`，组件来源仅在详情可见。
- 新增 `describeInstanceInstallState`，统一输出 `后端检测到安装标记|尚无安装标记 · 安装修订 N`；列表行与详情共用，不再两处各写一遍安装状态文案。
- 测试新增 `install state reports the backend marker and revision separately`。
- 未新增导入/升级/修订/回滚页面；未改契约、Tauri 命令或业务 Rust；未在前端推断 loader、Java 匹配或安装器状态。

**验证**
- 前端：`pnpm test` 83 passed / 0 failed；`node scripts/check.mjs --scope frontend`（pnpm test + pnpm build）EXIT=0。
- 原生：`pnpm native:build` EXIT=0。`frontend/src-tauri/Cargo.lock` 仅新增 tokio → `signal-hook-registry` 一条依赖边；原因是从路径依赖引入的 tokio `process` feature 在壳 workspace 合并生效（W-108），未改依赖版本或新增 crate。
- 真实窗口：同一 release 启动首窗 982ms（1400×1040 采集）/ 2472ms（1600×1040、全新 WebView 目录）；DOM 与渲染确认列表行显示 `尚无安装标记 · 安装修订 0`，组件文本为 `game: 1.20.1（create-instance） · fabric-loader: 0.20.1（fabric）`。数据目录只读使用 `target/w2-window-data/20261103T130051Z`，实例为展示夹具，不代表后端已安装 Fabric。
- 证据：`frontend/test-results/w4-window/20261103T160213Z-wide/`（`cdp-page.png`、`window-print.png`、`window.png`、`uia-texts.txt`、`window-summary.json`）、`frontend/test-results/w4-window/20261103T155532Z/`（首轮 Win32 采集）。

**采集限制（避免误判）**
- 125% DPI 下，Win32 `CopyFromScreen`/`PrintWindow` 截图的右侧状态文本没有进入画面，而 WebView2 CDP `Page.captureScreenshot` 与 DOM 文本均确认已渲染。原因指向窗口重设尺寸后 WebView 视口未同步，而不是页面缺内容；后续窗口证据需要同时保留 DOM/CDP 结果，不能只看 Win32 截图右缘。
- 本轮只验证既有 DTO 的展示；安装、启动、导入与修订仍未在真实 UI 执行。

## 14. 2026-11-04 W4 前端接入：安装器参数、组件声明与本地整合包导入

候选：release `e9b7ba44aad65e0244226cba5de912f1636ac66032560788508d1b121684dba1`（13,624,320 bytes）；暂存后运行时 RID 8192。

**已冻结契约与消费方式**
- `StartInstallRequest.installer_java` / `installer_sha1`（可选）：桌面壳的 `start_instance_install` 接收可选参数，用实例自己的安装请求覆盖这两项后调用 `start_install`；版本、目录与组件仍由实例文档拥有。
- `SetInstanceLoaderRequest { instance_id, loader?: InstanceComponent | null }`：声明/更新或清除唯一加载器组件；不清掉安装标记，也不声称已安装。
- `ImportModpackRequest { path, name?, java? }` / `ImportModpackResponse { instance, managed_files, overrides, loader? }`：导入本地 `.mrpack` 为新实例；不自动安装或启动。
- `InstallEvent::InstallerStep` 的 JSON `installer_step { index, total, tool, ran, outputs, output_truncated }`：只作为任务事件展示，未进入 `JobStatusSnapshot`。

**前端改动**
- 壳 [instances.rs](../../frontend/src-tauri/src/instances.rs)：新增 `set_instance_loader`、`import_modpack`；`start_instance_install` 增加可选安装器 Java/SHA-1，并在 [lib.rs](../../frontend/src-tauri/src/lib.rs) 注册；没有另造校验或安装状态机。
- 网关 [nativeInstancesGateway.ts](../src/lib/nativeInstancesGateway.ts)：新增 `InstanceComponent`、`SetInstanceLoaderRequest`、`ImportModpackRequest/Response`、`InstallOptions`；`install` 显式传 `installerJava/installerSha1`（空值为 `null`），新增 `setLoader`、`importModpack`。
- 实例页 [NativeInstances.tsx](../src/pages/NativeInstances.tsx)：安装器 Java/SHA-1 表单与“安装 / 校验”；组件声明/清除表单；`导入本地 Modrinth 整合包` 表单，成功后聚焦新实例并显示受管文件/覆盖文件数量。
- 任务页 [NativeConnection.tsx](../src/components/NativeConnection.tsx)：事件文本提取到 [jobEventText.ts](../src/lib/jobEventText.ts)，`installer_step` 显示 `步骤 N/M · 工具 · 已运行/已跳过 · 产物数`，截断时追加“输出已截断”。

**验证**
- 前端 `pnpm test` 86 passed / 0 failed；`node scripts/check.mjs --scope frontend` EXIT=0。
- 壳：`cargo fmt -- --check` EXIT=0；`cargo clippy --all-targets --offline --locked -- -D warnings` EXIT=0；`--lib` 4 passed（跳过本机环境受限的 `startup::tests::diagnostics_cannot_replace_a_file_created_after_validation`，该用例在启动目录替换时报 os error 5，与本次改动无关）；`--test account_verification` 2 passed。
- `pnpm native:build` EXIT=0；真实窗口在隔离数据副本 `target/w4-ui-data` 上通过 WebView2 CDP 调用页面同一 IPC：
  - 页面存在“安装器 Java 路径”“组件 ID”“导入本地 Modrinth”入口；
  - `set_instance_loader(forge, 47.2.0)` 返回 `game: 1.20.1（create-instance） · forge: 47.2.0`，`install_revision` 仍为 0；刷新后列表/详情同步显示 forge；
  - `loader: null` 清除后只剩 `game`，随后再声明 forge 成功。
- 证据：`frontend/test-results/w4-ui/20261104T062209Z/`（`ui-after-loader.png`、`ui-refreshed.png`、`checks.json`）。

**限制**
- 本轮没有通过 UI 运行真实 Forge/NeoForge 安装任务或真实 `.mrpack` 导入；后端已有真实安装/导入证据，前端只验证命令路径与展示。
- 安装器步骤文案只有单元测试；快照不含步骤，断线后重新订阅前无法从 `status` 恢复当前步骤。
- 生成按钮后必须最后执行 native 构建；本轮 `check.mjs` 的 preview 构建在 native 之后，但 release 已包含 native 资源。

## 15. 2026-11-04 仍缺的最小契约清单（阻断的界面动作）

以下不是“等整体里程碑”，而是当前页面已存在入口、但无法完整交互的具体字段。字段名/类型按现有 contract 风格给出，实际命名由后端 owner 定。

| 缺项 | 建议最小字段/类型 | 语义 | 没有它会卡住 |
| --- | --- | --- | --- |
| 导入预览 | `PreviewImportRequest { path }` → `ImportPreview { game_version, loader?, managed_files, overrides, conflicts: ImportConflict[], missing: string[] }`；`ImportConflict { path, kind, message }`、`kind: duplicate\|hash_mismatch\|path_escape\|unsupported` | commit 前只读分析，不创建实例、不下载受管文件 | 导入前显示包内容/依赖/冲突并让用户确认；当前只能提交后看计数 |
| 导入提交结果明细 | `ImportModpackResponse` 增加 `conflicts?: ImportConflict[]`、`missing?: string[]`、`files?: {path, sha1, source}[]`（可为空以保持旧义） | 失败/部分冲突的可展示原因；文件清单供审查 | 冲突列表、缺失依赖页面和逐文件核对 |
| 修订历史 | `InstanceRevision { revision: u64, installed: bool, marker?: string, created_unix_ms: u64, components: InstanceComponent[], source: InstanceSource }`；`InstanceSummary.revisions: InstanceRevision[]`（`default` 空） | 每成功安装提交一条；失败不新增，旧修订保持可启动 | 修订列表、“旧修订仍可启动”、失败后回滚依据 |
| 回滚请求 | `RollbackInstanceRequest { instance_id, revision: u64 }` → `InstanceSummary` | 仅切回已存在且可启动的旧修订；不重新下载 | 显式回滚按钮；当前只能重新安装覆盖 |
| 用户/受管文件归属 | `InstanceSummary.user_files?: { path, kind: mods\|config\|overrides\|saves }[]` 或汇总计数 `managed_files`/`user_files` | 维修/升级不得清理用户文件；页面只展示归属 | 维修/升级确认页显示“将保留哪些用户文件” |
| 任务快照中的安装器步骤 | `JobStatusSnapshot.installer_step?: { index, total, tool, ran, outputs, output_truncated }` | 快照恢复当前/最近步骤，事件仍传增量 | 断线重连或只查 `status` 时展示安装器步骤；当前只能靠事件流 |

**当前是否还有不依赖契约的可做项**：本轮接入后，导入、组件声明、安装器参数、步骤事件与修订标量展示均已有消费者；剩余可做的只有文案/布局微调，不再有可独立验证的功能项。因此当前结论是“无阻塞可做项”，上面六项是下一轮前端继续所需的契约。
