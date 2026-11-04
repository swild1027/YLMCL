# COMMANDER-REPORT · 质量跟踪汇总

> 每轮同步更新，按严重度去重；明细见 [issues.md](issues.md) 与 [rounds/](rounds/)。
> 当前基线：HEAD `7d91b66` + 未提交工作树（2026-11-03）。本文件为提交给总指挥的版本。

## 0. 结论

- **无新增阻断级代码缺陷**；曾阻断 GUI 验收的 Q-11 已定位并进入 `fixed-pending-verify`（暂存修复在 HEAD，非产品源码修复）。
- 高（3）：Q-02、Q-03、Q-11（其中 Q-11 已 fixed-pending-verify）。中（5 open + 3 resolved）：open=Q-04、Q-05、Q-06、Q-12、Q-20；resolved=Q-13、Q-17、Q-19。低（9）：Q-07…Q-10、Q-14…Q-16、Q-18、Q-21。
- Q-01（B1 删除类测试失败）已裁定为**环境**，withdrawn，不作为缺陷跟踪：[B1 环境归因报告](2026-11-03-B1-environment-attribution.md)。
- 本轮（R1）审查的 W-092 父链与 W-094 前端展示：**未发现新问题**，见 [round-1](rounds/2026-11-03-2025-round-1.md)。
- R6（21:31）复核 gpt-executor W-098 前端展示修复（Java 行状态前置 + 换行）：**未发现新问题**；Q-11 验证路径仍未闭合（W-098 证据不含 GamePP 共存运行），见 [round-6](rounds/2026-11-03-2026-round-6.md)。
- R7（22:02）发现 **M3-3 Fabric 来源适配器写入流未登记**（21:33–21:46，含契约 crate 变更，四会话均释放、无认领/无 LOG）→ 新增 **Q-17（中）**。代码质量本身经复核良好（fmt 0、contract/cli/app 定向测试全过）；Q-10 漂移面新增 `components` 创建侧缺口，Q-06 证据刷新（同长度原位重写、每 tick 整文件读仍在），见 [round-7](rounds/2026-11-03-2026-round-7.md)。
- R8（22:31）复核 W-099 补登记：**Q-17 闭合（resolved）**——CURRENT rev 52 认领、W-099 LOG、working_copy 与 9 个源文件一一对应，属事后补登记且披露 coord 不可用（node 不在 PATH）手动写入；新增 **Q-18（低）**：登记声明时间（22:25/14:25Z）比文件实际 mtime（22:16–22:18）晚约 8 分钟。R7 后生产代码零变化；support-matrix.json 更新（Fabric launch=failed-loader-remap-write）后守卫重跑 m3_samples 5/0、fmt 0，见 [round-8](rounds/2026-11-03-2026-round-8.md)。
- R9（23:01）复核 W-100/W-101/W-102（ds-executor W3 结构门 + M4-0 样本、gpt-executor W2 前端收尾）：**Q-13 → fixed-pending-verify**（RegistryWrite 只读/迁移分流经代码逐项核实，app 77/0、m4_samples 3/0 首跑通过；真实实例联调 SHA 前后不变互证）；Q-10 创建侧 components 缺口闭合（主问题仍 open）；Q-18 复发且漂移扩大到 ~12–32 分钟（仅手动记账路径，gpt-executor 时间戳精确）。两执行者并行写入文件集不相交，无越界、无无主写入。无新增问题、无阻断级、无新增 P2，见 [round-9](rounds/2026-11-03-2026-round-9.md)。
- R10（23:33）复核 W-103…W-107（M4-1 安装器计划层、W-105 会话列表只读修复、W-107 前端就绪梳理）：W-103 计划层纯函数、错误 Result 化、测试断言夹具事实，质量良好；W-105 经代码复核 + 定向 9/0 + 真实窗口复验，**Q-13 证据追加**（列表/详情/会话观察三路径均只读）；Q-18 未来漂移未复发（滞后补记仍在）。**观察项**：23:35 起 ds-executor 执行器写入（`installer_run.rs`）暂无认领，留观——下一轮无补登记则按 Q-17 同类复发升级；fmt EXIT=1 全部来自该进行中文件，非已完成工作缺陷。orchestrator 49+3、app runtime 9/0 通过。无新增问题、无阻断级、无新增 P2，见 [round-10](rounds/2026-11-03-2026-round-10.md)。
- R11（11-04 12:34）复核 W-108/W-109 并处理活跃无认领窗口：R10 观察项闭合（W-108 于 23:42:10 先认领后写入，M4-1 执行器原语，orchestrator 61+3 全过）；W-109 前端展示收尾与声明一致（scope 合规，83/0 自报）。**新增 Q-19（中，open）**：12:25–12:45 无认领写入窗口（契约/CLI/app/orchestrator，内容指向 ds M4-1 app 接入：installer_java、InstallerStep、SetInstanceLoader、CLI loader），按 R10 预定规则自 Q-17 同类升级；12:43 时点窗口内树不编译（source.rs:274 E0308，12:45 修复中）。Q-18 未来漂移复发（~23 分钟）+ W-109 滞后补记 ~12 小时；Q-10 漂移面扩大（新事件/命令/错误码，版本未 bump）。contract EXIT=0；app lib 编译失败为窗口时点记录；无阻断级，见 [round-11](rounds/2026-11-04-2026-round-11.md)。
- R12（11-04 13:06）复核 Q-19 窗口走向：**预期补登记未发生，窗口未闭合且扩张**——持续 ≥40 分钟（12:25→13:04+，本轮结束时仍活跃），并**越入 rev 63 声明 non_goal（M4-3 导入实现）**：新增 `ImportModpackRequest/Response` DTO、core `modrinth` 模块、app `modpack.rs` 与 `installer_sha1` 字段，全程无 LOG/CURRENT 认领（Q-19 证据升级，维持中）。窗口内 3 个红色测试（时点记录）：core modrinth 2 例期望与**冻结样本事实不符**（FO 5.4.1 实为 51 文件 0 server-only，解析器过滤本身正确；凑绿不得改写冻结样本）+ app 1 例文案断言；R11 的 E0308 已修复。Q-10 漂移面再扩大。contract EXIT=0、orchestrator 61+3、core 17/2、app 86/1（隔离 target，移动树时点）；无阻断级，**窗口扩张+越界+冻结样本红测为本轮新增实质，已通知用户**，见 [round-12](rounds/2026-11-04-2026-round-12.md)。
- R13（11-04 13:44）复核 W-110 补登记：**Q-19 → resolved**——ds CURRENT rev 64 认领 `backend-W4-M4-1-3`（M4-1 安装器 Java/发布、M4-2 Forge/NeoForge 真实安装、M4-3 mrpack 导入、M4-4 组件修订），窗口 20 个文件归属明确（13 逐项列出 + 其余在声明 scope 内内容一致），窗口实际闭合于 13:29:54；**3 红测全部转绿且修法合规**（期望改 51/50 对齐冻结事实、实现文案补期望来源 id；golden `fo-5.4.1-index.json` mtime 仍 2023-10-15 未被动）；残留偏差归 Q-18（未来漂移 ~10 分钟复发）与 paths 非穷举备注。Q-10：契约冻结声明落地，前端待消费（gpt blockers 已过时，下次会话须重新 brief）。**fmt EXIT=0（连续三轮 EXIT=1 后首次全绿）**；contract 0、core 19/0、app 90/0、orchestrator 62/0（隔离 target，闭合后静态树）。无新增条目、无阻断级、无新增 P2，见 [round-13](rounds/2026-11-04-2026-round-13.md)。
- R14（11-04 14:02）复核 gpt-reviewer 双规划轮 W-111/W-112（M4-4B 版本隔离策略、M5 下载/社区/辅助体验计划）：scope（docs/ + agents README + 本人目录）与 7 个写入文件一一吻合，agents README H-030→H-035 追加式无改写；**crates/frontend/fixtures 自 13:29:54 源码零写入，无越界、无无主写入**（rev 115 干净释放）。时间戳精确（正确 UTC 记法），Q-18 未来漂移未复发、失真仍仅限 ds 手动记账路径。契约零变化（版本仍 2），前端待消费状态不变。fmt 0、contract 0、core 19/0、app 90/0、orchestrator 62/0（隔离 target，与 R13 一致）。无新增条目、无阻断级、无新增 P2，见 [round-14](rounds/2026-11-04-2026-round-14.md)。
- R15（11-04 14:45）复核三批：**ds W-113**（rev 65 在途）孤儿 natives 三态恢复——quarantine 只移动不删除证据、目标缺失恢复 previous 的保守判定正确、测试净增 1（orchestrator 62→63 吻合），属有声明有动机有测试的合规行为变更；支持矩阵 7 组合 evidence 与 W-110 互证、launch/management 全 unverified。**gpt W-114**（rev 171 已释放）前端消费全部冻结 DTO，R15 逐字段比对 TS 与 contract **6 形状全部一致**，壳为纯适配、contract 零写入；**W-115**（rev 175）r2-w5 证据波次归属确认，真实实例只读展示散列不变（Q-13 互证）。全部写入有主、无越界；R13 的"重新 brief"要求已兑现。Q-10 漂移面转为"已收敛"（主问题仍 open）；Q-18 偏差收敛至 ~2 分钟；Q-12 更新至 107 行、+5395/−911。fmt 0、contract 43/0、core 19/0、m3_samples 5/0、app 90/0、orchestrator 63/0（隔离 target）。无新增条目、无阻断级、无新增 P2，见 [round-15](rounds/2026-11-04-2026-round-15.md)。
- R16（11-04 15:05）**无实质变化轮**：HEAD/status（107 行 = 66 修改 + 41 未跟踪）与 R15 完全一致；diff +5454/−911 的 +59 增长全部归因 W-115 登记笔（LOG.md 14:37:56 + gpt CURRENT rev 175 14:38:01）落在 R15 diff 取样（14:32）之后，非新代码；14:38:30 后全仓库仅 quality-reports 自身四笔写入，源码自 14:19:43 起零写入。更正 R15 一处时点标注（"15:32 时点"实为 14:32，质量轮自身记录失真，不并入 Q-18）。两执行线均停滞（ds rev 65 在途未 release、gpt rev 175 已释放），W5 未收口（M4-4B 双侧未开始、游戏全链待授权、M4-5 未做），维持当前节奏；源码零变化故未重复跑校验（沿用 R15 全绿结果）。Q-12 数字更新；无新增条目、无状态翻转、无阻断级，见 [round-16](rounds/2026-11-04-2026-round-16.md)。
- R17（11-04）复核 **W-116**（gpt rev 179，W5 前端证据与报告收口，仅 frontend/docs/+test-results/+NATIVE-PERFORMANCE.md，无生产代码）与 **W-117**（ds rev 66，W5 后端完成：M4-4B 五种版本隔离策略 + 安装/启动共用布局）：14 个源码文件（16:20–16:37）全部落在 W-117 声明 scope（crates/ylmcl-core/contract/app + docs/INTERFACES.md），ds CURRENT rev 66 认领、LOG W-117 在案，无无认领窗口、无越界。W-117 代码质量良好——`isolation.rs` 纯函数决策（5 策略 + `IsolationUnknown::VersionType` 拒绝猜测）；app 安装按策略+事实解析（ad-hoc 不继承默认、未知类型→InvalidArgument）、`ensure_isolation_change` 遇用户文件拒绝布局切换；启动优先读 `resolved_isolation`（显式决策覆盖旧启发式）；`PreparedLaunch`/`LaunchOptions`/`LaunchPlan` 自定义 Debug 脱敏 access token/JVM/game args；会话日志同长度原位脱敏 token；accounts 引入 FileLease 跨进程锁 + generation 防过期写入（缓解 Q-03）。契约加法式新增隔离 DTO，`CONTRACT_VERSION` 仍 2，前端未消费（Q-10 漂移面扩大）。校验：fmt 0、clippy 0、contract 43/0、core lib 22/0（含 isolation）、core launch_plan 5/0、m3_samples 5/0、app 137/0（94+23+20）、orchestrator lib 63/0、Tauri check 0；orchestrator 集成 41/7 与 core classpath 1/1 均为事务目录清理残留（Q-01 环境类，recycle bin 重定向致 remove_dir_all 不彻底），非 W-117 回归（W-117 未触碰事务提交/回滚路径）。Q-10 漂移面扩大、Q-12 数字更新（108 行、+6062/−919）、Q-18 ds 未来漂移 ~4 分钟 + accounts.rs 未列 paths（paths 非穷举复发）；无新增条目、无阻断级、无新增 P2。W5 后端完成但整体未收口（前端隔离设置、R1/R2/R3 发布门开放），维持当前节奏，见 [round-17](rounds/2026-11-04-2026-round-17.md)。
- R18（11-04 19:35）复核 **W-118**（gpt rev 180，W5 前端接入 M4-4B 隔离策略）：6 个源码文件（19:23–19:26）全部落在声明 scope（frontend/ + 本人记录），**无越界、无无认领窗口**，gpt 时间戳精确（Q-18 未复发）；crates/ 自 16:37 起零写入。代码质量良好——壳为 `with_service` 薄适配、`instanceDisplay.ts` 展示纯函数"不按目录/版本名推断"、隔离 DTO 六形状与 contract 逐字段一致（`null`=继承）、`select` 复用 `LauncherStateDto`（超集兼容）。**新增 Q-20（中）**：实例页 `reload`/首次加载用 `Promise.all([list(), launcherState()])`，而 `list()` 对 launcher.json 损坏是降级返回、`launcher_state` 对同一文件直接报错，导致 launcher 文档异常时整页不可用（原列表/启动入口全部不可达，UI 无恢复路径）。**新增 Q-21（低）**：`reload` 无条件覆盖未保存的启动器默认策略选择（实例级有 `editorInstance` 守卫，不受影响）。校验：根 fmt 0、Tauri fmt 0、Tauri `cargo check --locked` 0（隔离 target）；crates 未变沿用 R17 全绿；TS 测试/构建因无 node/pnpm 未跑。Q-10 漂移面收敛（隔离 DTO 已被消费，主问题仍 open）、Q-12 更新（108 行、+6337/−923）、Q-18 追加（W-118 未复发）；无阻断级、无新增 P2。W5 代码面双侧完成，剩余为验证/环境项；**转入低频触发式巡检**（新源码/证据落地或阻断级才开轮，不结束跟踪），见 [round-18](rounds/2026-11-04-2026-round-18.md)。

## 1. 高

| ID | 标题 | 位置 | 状态 | 证据 |
|----|------|------|------|------|
| Q-02 | 账号 loading/refreshing/error 时连离线启动一并阻断，且错误无恢复路径 | [NativeRuntime.tsx#L58-L68](../frontend/src/components/NativeRuntime.tsx#L58-L68)、[auth_service.rs#L355-L382](../crates/ylmcl-app/src/auth_service.rs#L355-L382) | open | R1 issues 明细 |
| Q-11 | GamePP（GPP64.dll）共存时原生窗口崩溃（已定位 Low 完整性标签；暂存修复在 HEAD） | `scripts/stage-native.ps1`、[docs/NATIVE-COMPATIBILITY.md](../docs/NATIVE-COMPATIBILITY.md) | **fixed-pending-verify** | R4 + 既有 M2 原生审查 |
| Q-03 | 删除账号无条件递增 generation；凭据删除失败后索引已删、提示"retry remove"但重试必失败 | [auth_service.rs#L331](../crates/ylmcl-app/src/auth_service.rs#L331)、[#L412-L429](../crates/ylmcl-app/src/auth_service.rs#L412-L429)、[accounts.rs#L233](../crates/ylmcl-app/src/accounts.rs#L233) | open | R1 issues 明细 |

## 2. 中

| ID | 标题 | 位置 | 状态 |
|----|------|------|------|
| Q-04 | CLI `instance launch` 未传 `account_id`，已安装实例无法用账号启动 | [main.rs#L489-L500](../crates/ylmcl-cli/src/main.rs#L489-L500)、[#L904-L912](../crates/ylmcl-cli/src/main.rs#L904-L912) | open |
| Q-05 | 账户索引 IO/编码失败映射为 `invalid_argument`，磁盘故障被表述为参数错误 | [accounts.rs#L152-L160](../crates/ylmcl-app/src/accounts.rs#L152-L160) | open |
| Q-06 | 会话日志每秒整文件读改写脱敏，长会话 IO 放大且与游戏进程争用同一文件 | [runtime.rs#L1175-L1183](../crates/ylmcl-app/src/runtime.rs#L1175-L1183)、[#L1269-L1280](../crates/ylmcl-app/src/runtime.rs#L1269-L1280) | open |
| Q-12 | 已验证的 M2/M3/M4 候选仅存在于未提交工作树（R18 时点 status 108 行、+6337/−923；增量 = W-118 前端隔离接入 +275/−4，全部有主） | `git status` | open |
| Q-13 | R4 读侧迁移（**R17 关闭**：list/status/sessions 全 ReadOnly，install/launch/rename 用 Migrate，M3-4 导入语义 R13 已复核无问题） | [instances.rs](../crates/ylmcl-app/src/instances.rs) | **resolved（R17）** |
| Q-17 | M3-3 Fabric 来源适配器写入流未登记：四会话均释放、无 CURRENT.json 认领、无 W-099 LOG 条目，含契约 crate 变更 | [source.rs](../crates/ylmcl-app/src/source.rs)、[contract/instances.rs](../crates/ylmcl-contract/src/instances.rs) 等 9 文件 | **resolved（R8 补登记闭合）** |
| Q-19 | 无认领写入窗口（R11 登记 12:25–12:45；R12：未闭合且越入 rev 63 声明 non_goal；**R13：W-110 补登记验证通过——rev 64 认领 M4-1/2/3/4 后端收口，20 个窗口文件归属明确，3 红测全绿且 golden 未被动，窗口闭合于 13:29:54**） | [contract/commands.rs](../crates/ylmcl-contract/src/commands.rs)、[contract/instances.rs](../crates/ylmcl-contract/src/instances.rs)、[core/modrinth.rs](../crates/ylmcl-core/src/modrinth.rs)、[app/modpack.rs](../crates/ylmcl-app/src/modpack.rs) 等 | **resolved（R13 补登记闭合）** |
| Q-20 | 实例页把 `list` 与 `launcherState` 并联；launcher.json 损坏/旧 schema 时整页不可用（list 本可降级返回），UI 无恢复路径 | [NativeInstances.tsx#L64-L74](../frontend/src/pages/NativeInstances.tsx#L64-L74)、[#L90-L112](../frontend/src/pages/NativeInstances.tsx#L90-L112)、[instances.rs#L1023-L1062](../crates/ylmcl-app/src/instances.rs#L1023-L1062) | open（R18 新增） |

## 3. 低

| ID | 标题 | 位置 | 状态 |
|----|------|------|------|
| Q-07 | 设备码 `expires_in`/`interval` 无上界，超大值有 `Instant` 溢出 panic 风险 | [auth.rs#L226-L235](../crates/ylmcl-app/src/auth.rs#L226-L235)、[#L255](../crates/ylmcl-app/src/auth.rs#L255) | open |
| Q-08 | `start_auth` 未走 `with_service`/`spawn_blocking`，阻塞模型不一致 | [src-tauri/accounts.rs#L24-L30](../frontend/src-tauri/src/accounts.rs#L24-L30) | open |
| Q-09 | 选中账号即隐式在线启动，无显式离线选项；错误重算后 error 常驻 | [NativeRuntime.tsx#L67](../frontend/src/components/NativeRuntime.tsx#L67)、[nativeAccountStore.ts#L63-L89](../frontend/src/lib/nativeAccountStore.ts#L63-L89) | open |
| Q-10 | `CONTRACT_VERSION=2` 但前端无版本校验；TS 类型手写存在漂移风险（R15 消费全部冻结 DTO、R18 隔离 DTO 六形状逐字段一致，漂移面收敛；主问题 open） | [contract/lib.rs#L58](../crates/ylmcl-contract/src/lib.rs#L58)、[nativeAccountsGateway.ts#L14-L35](../frontend/src/lib/nativeAccountsGateway.ts#L14-L35) | open |
| Q-14 | 根目录字面 `--help/` 实例数据目录（CLI 未拒绝旗标形参数） | 仓库根 | open |
| Q-15 | 父链上限 16 在 `metadata.rs` 与 `install_plan.rs` 各硬编码一份，无共享常量/锚定测试 | [metadata.rs#L18](../crates/ylmcl-app/src/metadata.rs#L18)、[install_plan.rs#L413](../crates/ylmcl-core/src/install_plan.rs#L413) | open |
| Q-16 | M3 支持矩阵守卫不强制 `verified` 附带 evidence，注释承诺未落断言 | [m3_samples.rs#L270-L299](../crates/ylmcl-core/tests/m3_samples.rs#L270-L299) | open |
| Q-18 | W-099/CURRENT 补登记声明时间与实际 mtime 不符（R8 ~8 分钟；R9 复发漂移 ~12–32 分钟；R10 未复发；R11 复发 ~23 分钟 + W-109 滞后补记 ~12 小时；R13 再复发 ~10 分钟；R14 未复发；R15 偏差收敛至 ~2 分钟；R17 ds ~4 分钟 + paths 非穷举；R18 W-118 精确、未复发，仅 ds 手动记账路径） | [agents/LOG.md](../agents/LOG.md)、[ds-executor/CURRENT.json](../agents/ds-executor/CURRENT.json) | open |
| Q-21 | 每次 `reload()` 无条件覆盖未保存的启动器默认策略选择（实例级选择有守卫，不受影响） | [NativeInstances.tsx#L72](../frontend/src/pages/NativeInstances.tsx#L72)、[#L98](../frontend/src/pages/NativeInstances.tsx#L98) | open（R18 新增） |

## 4. 已裁定/不跟踪

| ID | 标题 | 状态 | 依据 |
|----|------|------|------|
| Q-01 | 63 例删除/可见性断言失败 | withdrawn（环境） | [B1 报告](2026-11-03-B1-environment-attribution.md)：外部 target + 单线程降为 21 例，仍 0 业务断言失败；同一 exe 换目录即改变结果 |

## 5. 校验能力现状

- 可跑：`cargo fmt --all -- --check`；定向 `cargo test`（R9：fmt 0、m3_samples 5/0、m4_samples 3/0、app lib 77/0）。
- 受限：前端 `pnpm test` 本机不可运行（Node/pnpm 全路径不存在，非沙箱 PATH）；workspace 全量测试受本机删除语义干扰（结论见 Q-01）。
- 全套重跑：`CARGO_TARGET_DIR` 与 `TEMP/TMP` 均指向 `%LOCALAPPDATA%\Temp\ylmcl-quality` 的非工具会话下执行，才可作为证据。

## 6. 轮次索引

- R1（20:25）：[rounds/2026-11-03-2025-round-1.md](rounds/2026-11-03-2025-round-1.md) — W-092 父链 + W-094 前端展示，审后无新增问题；fmt 0、metadata 9/0、m3_samples 5/0。
- R2（20:26）：[rounds/2026-11-03-2026-round-2.md](rounds/2026-11-03-2026-round-2.md) — NativeUnavailable 文案修正，无新增。
- R3（20:26）：[rounds/2026-11-03-2026-round-3.md](rounds/2026-11-03-2026-round-3.md) — 仅记录/文档，无新增；R2+R3 连续无实质变化，自检间隔拉长。
- R4（20:26）：[rounds/2026-11-03-2026-round-4.md](rounds/2026-11-03-2026-round-4.md) — M3 两条线无新代码；追加边界验证（父链 id 校验、fixtures 不夸大）；Q-11 更新为 fixed-pending-verify；新增 Q-15。
- R5（21:01）：[rounds/2026-11-03-2026-round-5.md](rounds/2026-11-03-2026-round-5.md) — W-096/097 M3-2 真实安装验证与矩阵同步（无生产代码改动）、gpt-executor W2 认领；矩阵声明与证据逐项一致；新增 Q-16（低）；fmt 0、m3_samples 5/0（外部 target）。开始前确认无并发审查轮，gpt-executor 执行会话活跃故用隔离 target。
- R6（21:31）：[rounds/2026-11-03-2026-round-6.md](rounds/2026-11-03-2026-round-6.md) — gpt-executor W-098 展示修复复核（instanceDisplay Java 行 + NativeInstances 换行），scope/边界/类型一致，无新增问题；更正 R5"前端源码零变化"记录时点偏差；fmt 0、m3_samples 5/0（外部 target）；Node 不可用，前端 82/0 沿用自报。
- R7（22:02）：[rounds/2026-11-03-2026-round-7.md](rounds/2026-11-03-2026-round-7.md) — M3-3 Fabric 来源适配器写入流复核（source.rs/契约 components/CLI --loader/runtime_version/同长度脱敏），代码与测试质量良好，但**未登记**（Q-17 新增，中）；Q-10 证据追加（创建侧 TS 缺 components）、Q-06 证据刷新；fmt 0、contract/cli EXIT=0、app 77+23+20 全过（外部 target）；更正 R6 一处记录时点偏差（lib.rs 21:33:26）。
- R8（22:31）：[rounds/2026-11-03-2026-round-8.md](rounds/2026-11-03-2026-round-8.md) — W-099 补登记复核：**Q-17 → resolved**（认领/LOG/范围与 9 文件一一对应，事后补登记、手动写入披露在案）；新增 Q-18（低，登记时间戳失真 ~8 分钟）；R7 后生产代码零变化，support-matrix.json 更新后 m3_samples 守卫重跑 5/0、fmt 0（隔离 target）；无阻断级问题、无新增 P2。
- R9（23:01）：[rounds/2026-11-03-2026-round-9.md](rounds/2026-11-03-2026-round-9.md) — W-100/W-101/W-102 复核（M3-4 结构门 + M4-0 样本 + 前端 components 创建）：**Q-13 → fixed-pending-verify**；Q-10 创建侧缺口闭合；Q-18 复发（漂移 ~12–32 分钟）更新既有条目；fmt 0、m3_samples 5/0、m4_samples 3/0 首跑、app 77/0（隔离 target）；无越界、无无主写入、无新增问题。
- R10（23:33）：[rounds/2026-11-03-2026-round-10.md](rounds/2026-11-03-2026-round-10.md) — W-103…W-107 复核：M4-1 计划层质量良好；W-105 关闭会话观察残留迁移路径（**Q-13 证据追加**）；Q-18 未来漂移未复发；**观察项**：执行器写入（installer_run.rs 23:35+）暂无认领，下轮未补登记则升级 Q-17 同类；fmt EXIT=1 仅因进行中文件；orchestrator 49+3、app runtime 9/0（隔离 target）；无新增问题、无新增 P2。
- R11（11-04 12:34）：[rounds/2026-11-04-2026-round-11.md](rounds/2026-11-04-2026-round-11.md) — W-108/W-109 复核：R10 观察项闭合（W-108 先认领后写入）；**新增 Q-19（中，open）**：12:25–12:45 无认领写入窗口（含契约 crate，内容指向 ds M4-1 app 接入），12:43 时点树不编译（E0308，修复中）；Q-18 复发（~23 分钟）+ W-109 滞后补记 ~12 小时；Q-10 漂移面扩大；contract EXIT=0、orchestrator 61+3、app lib 编译失败为窗口时点记录；无阻断级。
- R12（11-04 13:06）：[rounds/2026-11-04-2026-round-12.md](rounds/2026-11-04-2026-round-12.md) — Q-19 窗口走向复核：**补登记未发生，窗口未闭合且扩张（≥40 分钟）并越入 rev 63 声明 non_goal（M4-3 导入：ImportModpack DTO + core modrinth + app modpack.rs + installer_sha1）**，Q-19 证据升级（维持中）；窗口内 3 红测（冻结样本事实不符 ×2、文案断言 ×1，时点记录；凑绿不得改写冻结样本）；E0308 已修复；Q-10 漂移面再扩大；contract 0、orchestrator 61+3、core 17/2、app 86/1（隔离 target 时点）；无阻断级，新增实质已通知用户。
- R13（11-04 13:44）：[rounds/2026-11-04-2026-round-13.md](rounds/2026-11-04-2026-round-13.md) — W-110 补登记复核：**Q-19 → resolved**（rev 64 认领 M4-1/2/3/4，20 窗口文件归属明确，窗口闭合 13:29:54）；3 红测全绿且修法合规（golden 未被动）；Q-18 未来漂移 ~10 分钟复发；Q-10 契约冻结落地、前端待消费（gpt blockers 过时须重新 brief）；**fmt 0（三轮 EXIT=1 后首次全绿）**、contract 0、core 19/0、app 90/0、orchestrator 62/0（隔离 target）；无新增条目、无阻断级、无新增 P2。
- R14（11-04 14:02）：[rounds/2026-11-04-2026-round-14.md](rounds/2026-11-04-2026-round-14.md) — gpt-reviewer W-111/W-112 双规划轮复核（M4-4B 版本隔离、M5 下载/社区计划）：scope 与写入一一吻合、追加式无改写、源码零变化、无越界无无主写入；Q-18 未复发（gpt 时间戳精确）；Q-12 数字更新（103 行、+4834/−826）；fmt 0、contract 0、core 19/0、app 90/0、orchestrator 62/0；无新增条目、无阻断级、无新增 P2。
- R15（11-04 14:45）：[rounds/2026-11-04-2026-round-15.md](rounds/2026-11-04-2026-round-15.md) — W-113/W-114/W-115 三批复核：孤儿 natives 三态恢复合规（quarantine 只移证据不删树、测试净增 1 吻合）；前端消费全部冻结 DTO 且 TS 与 contract 6 形状逐字段一致；r2-w5 证据波次归属确认、真实实例只读散列不变；Q-10 漂移面"已收敛"、Q-18 偏差收敛 ~2 分钟、Q-12 更新（107 行、+5395/−911）；fmt 0、contract 43/0、core 19/0、m3_samples 5/0、app 90/0、orchestrator 63/0（隔离 target）；无新增条目、无阻断级、无新增 P2。
- R16（11-04 15:05）：[rounds/2026-11-04-2026-round-16.md](rounds/2026-11-04-2026-round-16.md) — 无实质变化轮：status 107 行不变，diff +59 增长全部归因 W-115 登记笔时序（非新代码），14:38:30 后仅 quality-reports 自身写入；更正 R15"15:32 时点"标注（实为 14:32）；Q-12 数字更新（+5454/−911）；源码零变化未重复跑校验；W5 未收口维持当前节奏；无新增条目、无状态翻转、无阻断级。
- R17（11-04）：[rounds/2026-11-04-2026-round-17.md](rounds/2026-11-04-2026-round-17.md) — W-116 前端证据报告（无生产代码）+ W-117 M4-4B 后端隔离策略复核：14 源码文件全部有主、无越界；isolation 纯决策、安装/启动共用 resolved 事实、用户文件守卫拒绝隐式布局切换、Debug/日志脱敏 token、accounts FileLease+generation；契约加法式隔离 DTO 前端未消费（Q-10 漂移面扩大）；fmt/clippy 0、contract 43/0、core 22/0+launch_plan 5/0、m3_samples 5/0、app 137/0、orchestrator lib 63/0、Tauri check 0；orchestrator 集成 41/7 + core classpath 1/1 为 Q-01 环境类（事务目录清理残留），非 W-117 回归；Q-18 ds 漂移 ~4 分钟 + paths 非穷举；无新增条目、无阻断级、无新增 P2。
- R18（11-04 19:35）：[rounds/2026-11-04-2026-round-18.md](rounds/2026-11-04-2026-round-18.md) — W-118 前端 M4-4B 隔离接入复核：6 源码文件全部有主、无越界，壳薄适配、展示纯函数不推断、契约六形状一致、`null`=继承；**新增 Q-20（中，launcher 文档损坏时列表与 launcherState 并联致整页不可用）与 Q-21（低，reload 覆盖未保存默认策略选择）**；fmt 0（根/Tauri）、Tauri check 0（隔离 target）、crates 未变沿用 R17 全绿、TS 因无 node 未跑；Q-10 漂移面收敛、Q-12 更新（108 行、+6337/−923）、Q-18 未复发；无阻断级、无新增 P2；W5 代码面双侧完成，转入低频触发式巡检。
- 并行轮快照：[rounds/2026-11-03-round-01.md](rounds/2026-11-03-round-01.md)（P 编号体系，内容已并入 issues.md）。
