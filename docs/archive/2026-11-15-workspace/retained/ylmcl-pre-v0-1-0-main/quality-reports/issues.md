# 问题登记表（issues.md）

> 单一事实源。只登记真实问题；同一问题换个位置出现合并到原条目，不重复开条目。
> 状态取值：`open` / `fixed-pending-verify` / `verified` / `withdrawn` / `resolved`（仅流程/登记类问题：缺口已闭合且经复核）。
> 基线 HEAD `7d91b66`（+ 未提交工作树）。登记基准日 2026-11-03。
> 合并说明：`quality-reports/` 在 20:08–20:10 曾被另一并行质量轮写入 P1-001…P3-001 体系；本表按用户要求统一为 Q 编号，原 P 编号保留为别名，内容未丢弃。

| ID | 严重度 | 状态 | 位置 | 现象 | 来源 | 别名 |
|----|--------|------|------|------|------|------|
| Q-01 | 环境 | withdrawn | `crates/*/tests/*`、`crates/ylmcl-app/src/credentials.rs` | 63 例全 workspace 失败均为删除/可见性断言（145/`!exists`），工具层删除被路由回收站 | B1 → [B1 报告](2026-11-03-B1-environment-attribution.md) | P2-003 |
| Q-02 | 高 | open | `frontend/src/components/NativeRuntime.tsx#L58-L68`、`crates/ylmcl-app/src/auth_service.rs#L355-L382` | 账号状态 loading/refreshing/**error** 时连离线启动一并阻断，错误无恢复路径 | B2 | — |
| Q-03 | 高 | open | `crates/ylmcl-app/src/auth_service.rs#L331`、`#L412-L429`、`crates/ylmcl-app/src/accounts.rs#L233` | `remove` 无条件 `generation+=1`；凭据删除失败时索引已删、提示"retry remove"但重试必报 no stored account | B3 | — |
| Q-04 | 中 | open | `crates/ylmcl-cli/src/main.rs#L489-L500`、`#L904-L912` | `instance launch` 不设置 `account_id`，CLI 对已安装实例无法用账号启动；version 启动路径却支持 `--account` | B4 | — |
| Q-05 | 中 | open | `crates/ylmcl-app/src/accounts.rs#L152-L160`、`#L421-L430` | 账户索引编码/写盘/读盘失败统一映射成 `invalid_argument`（应为存储类错误），UI/CLI 误报"参数错误" | B5 | — |
| Q-06 | 中 | open | `crates/ylmcl-app/src/runtime.rs#L1175-L1183`、`#L1269-L1280` | 会话期间每秒整文件读+改写脱敏，日志增长时 IO 放大；失败仅 eprintln | B6 | — |
| Q-07 | 低 | open | `crates/ylmcl-app/src/auth.rs#L226-L235`、`#L255` | 设备码响应的 `expires_in`/`interval` 仅有下界无上界；`Instant::now() + Duration::from_secs(expires_in)` 对超大值有溢出 panic 风险 | B7 | — |
| Q-08 | 低 | open | `frontend/src-tauri/src/accounts.rs#L24-L30` | `start_auth` 直接 `await`，未像其余账号命令走 `with_service`/`spawn_blocking`，阻塞点不一致 | B8 | — |
| Q-09 | 低 | open | `frontend/src/components/NativeRuntime.tsx#L67`、`frontend/src/lib/nativeAccountStore.ts#L63-L89` | 选中账号即隐式在线启动，无显式"离线启动"选择；错误重算后 `error` 常驻 | B9 | — |
| Q-10 | 低 | open | `crates/ylmcl-contract/src/lib.rs#L58`、`frontend/src/lib/nativeAccountsGateway.ts#L14-L35` | `CONTRACT_VERSION=2` 但前端无版本校验；TS 类型手写，契约漂移只能靠测试发现。R18：隔离 DTO/命令已由前端消费且逐字段一致；R19：appearance DTO 加法式入契约（版本仍 2）、前端六形状逐字段一致；主问题（无版本协商）仍 open | B10 | — |
| Q-11 | 高 | fixed-pending-verify | `frontend/src-tauri`、`scripts/stage-native.ps1`、`docs/NATIVE-COMPATIBILITY.md` | GamePP（GPP64.dll）共存崩溃：已定位为工作区 Low 完整性标签导致子进程继承 Low，无法写覆盖层 IPC；暂存到正常目录即 Medium 可共存 | 既有 W-080/H-028；R4 更新 | P1-001 |
| Q-12 | 中 | **resolved (R19)** | 工作树（`git status`）→ Git 分支拓扑 | 已验证候选仅存在于未提交工作树的风险**已闭合**：R19 时点工作树整体入库为保全分支 `codex/pre-v0-1-0-main` 检查点 `ff05d1b`（151 files、+21291/−932，内容等价重写自 21:39 检查点 `c90c394`），status 清零至 1 行（活跃登记）；main 另经集成线交付（`09dcc83`→`3691291` v0.1.0→`6d84ff9`）。未按主线拆分为一次性检查点（专用分支保全 + main 集成可接受）；残留远端分歧移交 Q-24 | R1；R19 闭合 | P2-001 |
| Q-13 | 中 | resolved (R17) | `crates/ylmcl-app/src/instances.rs` | R4 读侧迁移：R9 W-100 引入 RegistryWrite ReadOnly/Migrate；R10 W-105 修 sessions 残留；R13 W-110 复核 M3-4 导入无迁移语义问题；R17 W-117 确认 list/create_summary/instance/list_instance_sessions 全部 ReadOnly，install/launch/rename/set_isolation/set_loader 用 Migrate（拥有实例）。所有读路径零写副作用，关闭 | 既有 ds-executor W0 | P2-002 |
| Q-14 | 低 | open | 仓库根 `--help/` | 字面 `--help/` 目录被当作实例数据目录接受（CLI 未拒绝旗标形位置参数） | R1 | P3-001 |
| Q-15 | 低 | open | `crates/ylmcl-app/src/metadata.rs#L18`、`crates/ylmcl-core/src/install_plan.rs#L413` | 父链上限 16 在 app 与 core 各硬编码一份，无共享常量/锚定测试，任一侧调整会静默不一致 | R4（W-092 新代码） | — |
| Q-16 | 低 | open | `crates/ylmcl-core/tests/m3_samples.rs#L270-L299` | 矩阵守卫注释要求 download/install 标 `verified` 须有记录证据，但断言未校验 `evidence` 字段存在；未来无证据的 `verified` 可通过守卫 | R5（W-097 新代码） | — |
| Q-17 | 中 | resolved | `crates/ylmcl-app/src/source.rs`、`crates/ylmcl-contract/src/instances.rs`、`crates/ylmcl-app/src/{install,instances,runtime,lib}.rs`、`crates/ylmcl-cli/src/{main,instance}.rs` | M3-3 写入流（21:35–21:46，8 文件 +lib.rs 21:33）在四会话全部释放、无 CURRENT.json 认领、无 W-099 LOG 条目下进行，含契约 crate 变更。**R8：已补登记（W-099 + CURRENT rev 52），认领/归属/范围与改动一一对应，闭合** | R7 | — |
| Q-18 | 低 | open | `agents/LOG.md`（W-099）、`agents/ds-executor/CURRENT.json`、`agents/ds-executor/NOTES.md` | 补登记声明时间 22:25（CURRENT 14:25Z）与文件实际 mtime 22:16:42–22:17:54 不符，登记/释放时间失真约 8 分钟；手动记账无 coord 校验所致。R11：未来漂移复发（rev 63 声明 16:05Z 比 mtime 提前 ~23 分钟），另有 W-109 滞后补记 ~12 小时。R13：未来漂移再复发（W-110 声明 13:40 vs mtime 13:29:54，~10 分钟；rev 64 同批失真）；R17：W-117 声明 16:35 vs CURRENT mtime 16:39:27（~4 分钟）+ accounts.rs 未列 paths；R18：W-118（gpt）时间戳精确、未复发；R19：W-085/W-086（gpt-reviewer，main 工作树）声明与提交时序合理、本目录 CURRENT 重登记 mtime 精确，未复发（检查点提交内文件批量 mtime 为 checkout 物化时刻，不适用 mtime 时序审计） | R8 | — |
| Q-19 | 中 | resolved | `crates/ylmcl-contract/src/{commands,instances,lib}.rs`、`crates/ylmcl-cli/src/{lib,instance,main}.rs`、`crates/ylmcl-app/src/{lib,instances,source,modpack}.rs`、`crates/ylmcl-core/src/{lib,modrinth}.rs`、`crates/ylmcl-orchestrator/src/installer_run.rs` | 无认领写入窗口 12:25 起**持续 ≥40 分钟未闭合**（R12 时点仍活跃）：内容初与 ds M4-1 next_actions 吻合，后**越入 rev 63 声明 non_goal（M4-3 导入实现：ImportModpack DTO + core modrinth + app modpack.rs）**并新增 installer_sha1；无 LOG/CURRENT 认领；窗口内 3 个红色测试（冻结样本事实不符 ×2、文案断言 ×1，时点记录）；R11 的 E0308 已于 13:01 修复。**R13：W-110 补登记验证通过（CURRENT rev 64 + LOG，20 个窗口文件归属明确），窗口实际闭合于 13:29:54；3 红测全部转绿且 golden 未被动；残留偏差（paths 非穷举、时间漂移）归 Q-18** | R11（Q-17 同类复发升级）；R12 升级评估；R13 闭合 | — |
| Q-20 | 中 | **fixed-pending-verify（R19）** | `frontend/src/lib/nativeInstanceStore.ts#L56-L86`（原 `NativeInstances.tsx`，W-085 重构）、`crates/ylmcl-app/src/instances.rs#L981-L987`、`#L1023-L1062` | 实例页把 `list` 与 `launcherState` 并联且失败语义不对称，launcher.json 异常时整页不可用。**R19：修复在 W-085 重构后以 store `Promise.allSettled`+launcher 降级（launcherError 置位、策略控件禁用、列表保持可用）+ revision 守卫形态保留且强化，代码复核通过；真实窗口复验待** | R18（W-118 新代码）；R19 复核 | — |
| Q-21 | 低 | **fixed-pending-verify（R19）** | `frontend/src/pages/NativeSettings.tsx#L13-L16`、`#L36-L42`（原 `NativeInstances.tsx#L72/L98`，W-085 重构） | reload 覆盖未保存的启动器默认策略选择。**R19：以草稿优先新形态解决——`policy = editedPolicy ?? store.launcherPolicy`，仅保存成功清除草稿，后台刷新不再波及未保存选择；代码复核通过；真实窗口复验待** | R18（W-118 新代码）；R19 复核 | — |
| Q-22 | 低 | open | `frontend/src/lib/nativeAppearanceStore.ts#L57-L122`、`frontend/src/components/NativePlayer.tsx#L30`、`frontend/src/components/NativePlayerPreview.tsx#L22` | 外观 store 为全局单例（revision last-load-wins），`NativePlayer`（工作区常驻）与 `NativePlayerPreview`（对话框）共用；两者目标分歧且同时挂载时，任一 `load(target)` 都会使对方显示转向新目标数据，出现"显示与编辑目标错位"。现实可达性受限（对话框打开期间后台选择不可交互、初始同源目标），评低 | R19（W-085 新代码） | — |
| Q-23 | 中 | open | 本地标签 `v0.1.0`→`3691291`（21:18）、main `6d84ff9`（W-085）、`docs/RELEASE-V0.1.0.md` | v0.1.0 标签制品滞后于 W-085 修复：gpt-reviewer W-085 自曝旧完成口径实际缺口（真实路由大量被 NativeUnavailable 替代、皮肤仅 preview store、dragDropEnabled=false），已在 main 修复并更正 RELEASE-V0.1.0.md，但明确"不替换旧 v0.1.0 制品"——已生成 Release 成品的真实能力低于修正后文档口径；是否重出制品需用户决策 | R19 | — |
| Q-24 | 低 | open | `origin/main=db24e53`（11-01）、`origin/codex/pre-v0-1-0-main=c90c394`、本地 `codex/pre-v0-1-0-main=ff05d1b`、本地标签 `v0.1.0` | 远端引用与重写后本地历史分歧：检查点 `c90c394` 曾推送远端，随后本地内容等价重写为 `ff05d1b`（父链 re-hash 至 `ac18fa0…`）；origin/main 严重滞后（11-01）；v0.1.0 标签仅本地。直接 push 将被拒或需 force（覆盖远端历史风险），推送/标签发布需显式对账决策 | R19 | — |
| Q-25 | 低 | open | `scripts/worktree-bootstrap.test.mjs`（`coordinator.workspace().root` 断言） | worktree-bootstrap 测试基线失败：断言得 undefined；W-086 披露在干净 main（43b0a21）同样失败，非 W-085 引入；需独立切片定位。node 侧脚本测试，本审查环境无 node 无法独立复跑 | R19（W-086 披露） | — |

---

## 明细

### Q-01 · 删除/可见性断言在本机系统性失败（环境，已 withdrawn）

- 证据：[B1 环境归因报告](2026-11-03-B1-environment-attribution.md)。63 → 21（仓库外 target + 单线程）→ 0 业务断言失败。
- 结论：不作为产品缺陷；不得为变绿改断言。需要在非工具会话的干净 Windows 上复跑才算证据。

### Q-02 · 账号错误态阻断离线启动

- [NativeRuntime.tsx](../frontend/src/components/NativeRuntime.tsx#L58-L68)：`accountUnavailable = loading || refreshing || Boolean(error)`，命中即抛"账号状态尚未确认"。
- 影响：账号接口任一失败后，未选账号的离线启动也永久不可用，直到某次 `refresh` 成功清空 error。
- 下一步：把"账号不可用"降级为"仅禁止在线启动"，离线路径不受影响；错误态提供显式重试/清除。

### Q-03 · 删除账号的失败态与 generation 语义

- [auth_service.rs](../crates/ylmcl-app/src/auth_service.rs#L331)：`remove` 无论 `Ok(true)/Ok(false)/Err` 都 `generation += 1`。
- 失败时索引条目已删、凭据文件残留，错误文案要求"retry remove"，但重试必然命中 `no stored account matches`（`invalid_argument`）。
- 下一步：只在索引真正变化时递增；凭据残留交给 reopen 对账或在同租约内补偿删除；错误文案与真实可行动作一致。

### Q-04 · CLI 实例启动缺账号

- [main.rs](../crates/ylmcl-cli/src/main.rs#L489-L500) 用 `LaunchRequest::for_instance(instance_id)`，未写 `account_id`；[run_launch](../crates/ylmcl-cli/src/main.rs#L904-L912) 则设置 `args.account`。CLI 与 Tauri 业务能力不对等。

### Q-05 · 索引错误码映射

- [accounts.rs](../crates/ylmcl-app/src/accounts.rs#L152-L160)：编码/发布失败走 `invalid(...)`；[L421-L430](../crates/ylmcl-app/src/accounts.rs#L421-L430) 的 `invalid` 同样用于 IO 失败。磁盘故障被表述为参数错误，误导排障与重试策略。

### Q-06 · 会话日志脱敏的 IO 放大

- [runtime.rs](../crates/ylmcl-app/src/runtime.rs#L1175-L1183)：每秒 `cap_session_log` + `redact_session_log`；后者整文件读入，R7 复核（M3-3 写入流后的版本）为**同长度原位重写**且仅在内容变化时回写，但每 tick O(size) 读仍在，长会话日志 IO 放大与同文件争用问题不变；失败仅 eprintln。

### Q-07 · 设备码参数无上界

- [auth.rs](../crates/ylmcl-app/src/auth.rs#L226-L235)：`interval.max(1)`、`expires_in.max(60)`，无上限；[L255](../crates/ylmcl-app/src/auth.rs#L255) `Instant::now() + Duration::from_secs(...)`。恶意/异常服务端可给超大 `expires_in` 触发溢出 panic 或让轮询跨越截止时间。建议夹取到合理区间（如 expires_in ≤ 3600、interval ≤ 60）。

### Q-08 · start_auth 未走统一阻塞模型

- [accounts.rs](../frontend/src-tauri/src/accounts.rs#L24-L30) 直接 `AppService::start_auth(request).await`，与文件内 `with_service(...spawn_blocking...)` 的其余命令不一致。若 `start_auth` 内部有同步文件/DPAPI 操作，会占用 async worker。

### Q-09 · 选中即在线、无显式离线开关

- [NativeRuntime.tsx](../frontend/src/components/NativeRuntime.tsx#L67) `accounts.selectedAccountId || undefined`：有选中就必然在线；用户想"先用离线身份玩"只能先清除选择。
- [nativeAccountStore.ts](../frontend/src/lib/nativeAccountStore.ts#L63-L89)：`mutate` 失败且 `reconcileOnError` 时先 `apply` 再发布 error，错误会一直挂到下一次成功操作。

### Q-10 · 契约版本与前端类型

- [lib.rs](../crates/ylmcl-contract/src/lib.rs#L58) `CONTRACT_VERSION = 2`，但前端网关手写接口，未读取/校验 `contract_version`；壳与前端版本错配时只能表现为字段缺失或运行期错误。
- R7 追加：契约 `CreateInstanceRequest` 新增可选 `components`（serde default，向后兼容，未 bump 版本可接受），但 [nativeInstancesGateway.ts](../frontend/src/lib/nativeInstancesGateway.ts#L10-L17) 手写 TS 类型未跟进——前端创建路径无法传 loader（读侧 `InstanceSummary.components` 已有，仅创建侧缺口）。与 gpt-executor blocker「契约未冻结」互证。
- R9 追加：创建侧缺口已闭合——W-102 在 gateway TS 增加 `components?`（[nativeInstancesGateway.ts#L17-L18](../frontend/src/lib/nativeInstancesGateway.ts#L17-L18)）并转发精确组件，创建表单支持可选附加组件；契约 crate 未再变、未 bump 版本。**主问题仍 open**：前端仍无 `contract_version` 校验，TS 手写类型的漂移检测仍只靠测试。
- R11 追加：漂移面扩大——工作树新增 `InstallEvent::InstallerStep`（wire JSON 事件）、`ErrorCode::AuthFailed`、`SetInstanceLoaderRequest` 新命令、`StartInstallRequest.installer_java` 可选字段，`CONTRACT_VERSION` 仍为 2；前端 TS 类型均未跟进（W-109 明确等 M4-1 冻结再消费，暂无读侧暴露）。新增事件/错误码变体与新命令是否需 bump 由契约所有者裁定；风险不变：错配只能靠测试发现。
- R12 追加：漂移面继续扩大——`StartInstallRequest.installer_sha1`、`ImportModpackRequest/Response`（M4-3 导入 DTO）入契约，版本仍为 2；前端仍未跟进（无读侧暴露）。components 创建侧新增向后兼容测试（旧 JSON 缺省解析）。
- R13 追加：契约冻结声明落地——ds rev 64 明确"后端不再改契约形态"，漂移面从"持续扩张"转为"待前端收敛"；前端 TS 类型仍未跟进（W-109 等冻结的前置条件现已满足，下次 gpt 会话须重新 brief——其 blockers 仍写 M4-1/2/3 未交付，已被 W-110 超越）。主问题不变：无 `contract_version` 校验、漂移检测只靠测试；新增形状是否需 bump 版本由契约所有者裁定。
- R15 追加：**前端消费收敛完成**——W-114（gpt rev 171）消费全部已冻结 DTO（SetInstanceLoader/ImportModpack/InstallOptions/installer_java+sha1/installer_step 事件文本），壳为纯适配（新命令直接委托 AppService）；R15 逐字段比对 TS 手写类型与 contract Rust 形状**全部一致**（6 形状，含 serde 可选语义）。漂移面转为"已收敛"；主问题仍 open：无 `contract_version` 校验、TS 手写类型漂移检测只靠测试，新增形状是否 bump 由契约所有者裁定。
- R17 追加：**漂移面再扩大（M4-4B 隔离 DTO）**——W-117（ds rev 66）加法式新增 `InstanceSummary.isolation_policy`/`effective_isolation`、`LauncherStateDto.isolation_policy`、`SetInstanceIsolationRequest`、`SetLauncherIsolationRequest`（`IsolationPolicy` 从 core 重导出，serde default/skip_if_none，向后兼容），`CONTRACT_VERSION` 仍为 2；前端 `frontend/src` 与壳 `frontend/src-tauri/src` 均未消费（grep `isolation` 仅命中 CSS/host_compatibility，无 TS 类型或命令接入）。W-117 next_actions 明确 gpt-executor 待按冻结 DTO 接实例设置与隔离恢复展示。主问题不变：无 `contract_version` 校验、漂移检测只靠测试；新增形状是否 bump 由契约所有者裁定。

- R19 追加：**appearance DTO 加法式入契约（W-085，main `6d84ff9`）**——contract 新模块 `appearance.rs`（`AppearanceTarget` tagged enum、`SkinModel`、`AppearanceSource`、`AppearanceSnapshot`、`UpdateAppearanceRequest`），`CONTRACT_VERSION` 仍为 2；前端 [nativeAppearanceGateway.ts](../frontend/src/lib/nativeAppearanceGateway.ts) 六形状逐字段一致，壳命令 `get_appearance`/`update_appearance` 已注册消费。漂移面继续收敛；主问题（无版本协商）仍 open。

### Q-11 · GamePP 共存崩溃（原 P1-001）→ fixed-pending-verify

- **定位（已有，R4 复核）**：`docs/NATIVE-COMPATIBILITY.md`（mtime 13:55，20:26 后无更新）记录——同 SHA-256 的 exe 在 `target\`（Low 完整性标签）下直启 exit -1073741819，子进程继承 Low、无法完成覆盖层 IPC；暂存到正常目录（Medium）后 GamePP（GPP64/GamePP2）在，运行 45s、`gpp64.dll` 已加载、exit 0。崩溃点 `GPP64+0x9abb6` 空指针。
- **修复（已在 HEAD `7d91b66`）**：`scripts/windows-integrity.cs` + `scripts/stage-native.ps1` 把 exe 暂存到 Medium 目录；属验收/暂存修复，**不是产品源码修复**——从 Low 标签构建目录直启仍会崩。
- **仍待验证**：干净 Windows、第二用户、真实游戏/账号、更多覆盖层版本；"宿主进程隔离"旧扩展点方案可作旁路但不可作为默认通过条件。
- 依据：`agents/ds-reviewer/M2-NATIVE-REVIEW-2026-11-03.md`、`frontend/NATIVE-PERFORMANCE.md`；不得以关闭第三方进程作为通过条件。

### Q-15 · 父链上限两处硬编码

- [metadata.rs](../crates/ylmcl-app/src/metadata.rs#L18) `MAX_VERSION_DOCUMENTS = 16`；[install_plan.rs](../crates/ylmcl-core/src/install_plan.rs#L413) `if result.len() >= 16`。语义目前一致（均最多 16 份文档），但注释宣称的"与 core 上限一致"只是文字约定，任一侧改动不会被另一侧测试发现。
- 建议：由 `ylmcl-core` 公开唯一常量或提供 `chain_limit()`，app 引用；新增两侧同值断言。

### Q-16 · 矩阵守卫不强制 verified 附带证据（R5）

- [m3_samples.rs](../crates/ylmcl-core/tests/m3_samples.rs#L270-L299)：`the_support_matrix_claims_no_unproven_runtime_stage` 的文档注释称 "download/install verified only with recorded evidence"，但断言只检查状态字符串白名单与非空 gaps，未校验 `evidence` 对象中存在对应条目。
- 现状不夸大（三个 `verified` 组合均有 evidence.install 数字，与 W-096 LOG 一致，R5 复核通过）；风险在未来：某组合改 `verified` 而删掉/漏写 evidence 时守卫仍绿。
- 建议：对 `verified` 的 download/install 增加 `evidence.{stage}` 非空断言，使注释承诺落到断言。


### Q-17 · M3-3 写入流未登记（R7）→ resolved（R8）

- 证据：源文件 mtime 21:35:18–21:46:21（runtime/main/contract/instance/source/install/fixtures README/instances）+ lib.rs 21:33:26；四身份 CURRENT.json 均 `session: null`（ds-executor 20:59、gpt-executor 21:14 释放），coord.mjs 会话状态即存于 CURRENT.json（已核实无其他状态文件），LOG.md 止于 W-098（21:14）。
- 内容：M3-3 Fabric 来源适配器（与 W-097 next_actions 一致），改动均落在 ds-executor 声明 scope 内，代码与测试质量经 R7 复核良好（app 77+23+20、contract/cli 全过、fmt 0）。
- 风险：无认领的并发写入可与其他身份/审查轮冲突；契约 crate 变更不登记会让前端冻结判断失真；审查轮无法归因改动归属。
- **R8 闭合**：写入者 22:16–22:18 补登记——LOG 追加 W-099、CURRENT rev 52 认领 `backend-W2-M3-2-M3-3`（scope crates/、fixtures/），`working_copy.paths` 与 9 个源文件一一对应；登记滞后 30–50 分钟，属事后补登记；LOG 主动披露 coord 不可用（node 不在 PATH）、手动写入未走乐观锁。残留过程偏差见 Q-18。

### Q-18 · 补登记声明时间与实际写入不符（R8；R9 复发）

- 证据（R8）：`agents/LOG.md`（mtime 22:16:42）、`agents/ds-executor/NOTES.md`（22:17:11）、`agents/ds-executor/CURRENT.json`（22:17:54）内 W-099/CURRENT 声明时间均为 22:25（CURRENT `updated_at`/`released_at` = 14:25Z），声明比实际落笔晚约 8 分钟。
- 证据（R9 复发，漂移扩大）：LOG W-100/W-101 声明 23:05/23:25、CURRENT rev 54 声明 `15:25:00Z`（=23:25 本地），而 LOG.md 落笔 mtime 22:53:12、CURRENT mtime 22:52:47——声明比实际提前约 12–32 分钟（W-101 声明时间晚于本轮开始时刻，属未来时间）。gpt-executor 同期 CURRENT rev 147 声明 `14:53:24.673Z` 与 mtime 精确一致，对照说明失真仅出现在手动记账路径。
- 影响：仅交接时序审计失真，不影响产品代码与改动归属（R9 已按文件与内容逐项核对）。
- 复查（R10）：未来时间漂移**未复发**——ds CURRENT rev 62 声明与 mtime 精确一致；W-103 声明 23:40 比落笔（23:06–23:08）晚约 32 分钟，属滞后补记（诚实方向，非失真）。手动记账根因未除，条目维持 open。
- 复查（R11）：未来漂移**复发**——ds CURRENT rev 63（mtime 23:42:10 = 15:42:10Z）声明 `updated_at`/`released_at` = 16:05:00Z（=00:05 本地），声明比实际写入提前 ~23 分钟（R9 模式）。另 W-109 实际写入 23:50–00:06 而 LOG 声明 12:26（次日），滞后补记约 12 小时（诚实方向但幅度远超 W-103）。gpt CURRENT rev 167 声明与 mtime 精确一致，失真仍仅出现在 ds 手动记账路径。
- 根因：coord 不可用（node 不在 PATH），手动记账无乐观锁/时间校验。
- 复查（R13）：未来漂移**复发**——W-110 LOG 声明 13:40 vs mtime 13:29:54（~10 分钟）；CURRENT rev 64 `updated_at: 13:40:00Z` 与 mtime 13:29:27 同批失真（字面 UTC 解读则偏差更大）。gpt-executor 时间戳仍精确。手动记账根因未除，条目维持 open。
- 复查（R14）：未来漂移**未复发**——gpt-reviewer W-112 LOG 声明 13:57 与 mtime 13:57:00 一致；CURRENT rev 115 声明 `05:57:16.622Z` 与 mtime 13:57:16（本地 UTC+8）精确对应（正确 UTC 记法）；W-111 声明 13:42 与实际工作时刻（M3-M4-PLAN mtime 13:41:16）一致，LOG 批量补记属诚实方向。失真仍仅出现在 ds 手动记账路径。
- 复查（R15）：偏差**收敛**——ds CURRENT rev 65 声明 `06:22:00Z`（=14:22）vs mtime 14:23:55，仅 ~2 分钟（此前 8–23 分钟）；gpt rev 171（`06:26:33.416Z` vs mtime 14:26:33）与 rev 175（`06:38:01.023Z` vs 14:38:01）精确。手动记账根因未除，维持 open。
- 复查（R17）：ds W-117 未来漂移 ~4 分钟——CURRENT rev 66 声明 `updated_at: 08:35:00Z`（=16:35）vs mtime 16:39:27，LOG W-117 声明 16:35 vs mtime 16:39:49；源码实际写入窗口 16:20:51–16:37:41（accounts.rs），声明落在窗口中段偏前。gpt W-116 精确（CURRENT `08:24:53.867Z` vs mtime 16:24:53）。另 **paths 非穷举复发**：W-117 working_copy.paths 列 17 项但缺 `crates/ylmcl-app/src/accounts.rs`（mtime 16:37:41，LOG 提及"accounts reconciliation 时序测试"修复），与 R13 同类弱于一一对应标准。手动记账根因未除，维持 open。
- 复查（R19）：未来漂移**未复发**——W-085/W-086（gpt-reviewer，main 工作树）声明 23:14/23:16 与提交时刻（23:17）时序合理；本目录 `agents/gpt-reviewer/CURRENT.json` 23:33:53 会话重登记 mtime 精确。检查点提交（c90c394/ff05d1b）内文件的批量 mtime 23:17:26 为 checkout 物化时刻，不适用 mtime 时序审计（已记录）。手动记账根因未除，维持 open。
- 建议：登记/释放时间取实际写入时刻；coord 恢复可用后不再手写 CURRENT。

### Q-19 · 无认领写入窗口复发（R11，Q-17 同类）

- 证据：12:25:48–12:45:42（R11 结束时窗口仍活跃）对契约 `commands.rs`/`instances.rs`/`lib.rs`、CLI `lib.rs`/`instance.rs`/`main.rs`、app `lib.rs`/`instances.rs`/`source.rs`、orchestrator `installer_run.rs` 持续写入；期间 ds-executor CURRENT（rev 63，mtime 23:42:10，声明释放 00:05、session null）**无新认领**，LOG 止于 W-109（gpt，前端 scope）。
- 内容归属指向 ds-executor：与 CURRENT rev 63 `next_actions` 逐项吻合——`StartInstallRequest.installer_java`（显式安装器 Java）、`InstallEvent::InstallerStep`（步骤事件 DTO）、`SetInstanceLoaderRequest` + app `set_loader` + CLI `instance loader`（组件修订写路径）、`AppConfig.installer_java_candidates/installer_timeout/installer_output_limit`、CLI `--installer-java`。归属判断依据内容连续性，非认领记录（与 Q-17 场景同类）。
- 窗口内 12:43 时点树不编译：`cargo test -p ylmcl-app --lib` E0308（[source.rs:274](../crates/ylmcl-app/src/source.rs#L274) `SourceMode` vs `DownloadSourceMode`）；12:45 写入恢复，疑似修复中。属进行中状态的时点记录。
- 风险：同 Q-17——无认领并发写入可与其他身份/审查轮冲突；契约 crate 变更不登记会让前端冻结判断失真（Q-10 互证）。
- 处置：按 R10 预定规则（"下一轮无补登记则按 Q-17 同类复发升级"）登记。Q-17 先例显示滞后 30–50 分钟补登记可能；下一轮若补登记（W-11x LOG + CURRENT 认领且与文件一一对应），按 Q-17 模式闭合，残留过程偏差并入 Q-18。
- **R12 升级评估（窗口未闭合且扩张）**：预期补登记**未发生**，窗口延续至 13:04+（≥40 分钟，R12 结束时仍活跃）；写入范围**越入 rev 63 声明 non_goal（"M4-3 导入实现"）**——新增 `ImportModpackRequest/Response`（contract）、core `modrinth` 模块（mrpack 纯解析 + 路径逃逸检查）、app `modpack.rs`（导入文件层：容器读取/建实例/托管下载/overrides 复制/失败回滚）与 `StartInstallRequest.installer_sha1`。R11 的 E0308 已由 13:01:30 写入修复（app 可编译），但窗口内出现 3 个红色测试（时点记录）：
  1. `modrinth::tests::the_frozen_fabulously_optimized_pack_parses`（[modrinth.rs#L318](../crates/ylmcl-core/src/modrinth.rs#L318)）：期望 48（注释称"3 个 server-only"），实际 51——冻结样本 `fo-5.4.1-index.json` 与真实 mrpack 内嵌 index 均为 51 文件、0 个 server-only，测试期望与冻结样本事实不符；解析器 env 过滤本身正确（注入 `client: unsupported` 后正确排除）。
  2. `modrinth::tests::a_server_only_file_is_not_installed_on_the_client`（[modrinth.rs#L389](../crates/ylmcl-core/src/modrinth.rs#L389)）：同源算术（期望 47，实际 50）。
  3. `instances::tests::a_conflicting_source_record_is_refused_for_a_fabric_component`（[instances.rs#L1720](../crates/ylmcl-app/src/instances.rs#L1720)）：断言文案含 "fabric-meta"，实现文案为 "loader fabric comes from a different source than…"；instances.rs 测试后（13:04:30）又被改写，可能已在修。
  - 红色测试若下轮（窗口闭合/归属明确后）仍红，另立条目。**修法关注**：样本为 M4-0 冻结验证件，凑绿不得改写 `fo-5.4.1-index.json`（"不为测试通过改写 golden"）。
- **R13 闭合（resolved）**：补登记已发生且验证通过——LOG 追加 W-110、CURRENT **rev 64**（13:29:27）认领 `backend-W4-M4-1-3`（implemented）、NOTES 同步；窗口实际闭合于 13:29:54（此后源码零写入）。窗口全文件集 20 个后端文件归属明确：13 个路径逐项列出（含更早 W-108 批次），其余 10 个（instance_service/app_service 测试/cli lib+main/app lib+install+metadata/contract lib/core lib+install_plan）在声明 scope（`crates/`、`fixtures/`）内且 diff 内容与描述工作一致。3 红测全部转绿且修法合规（期望改 51/50 对齐冻结事实、文案实现补期望来源 id "fabric-meta"；`fo-5.4.1-index.json` mtime 仍 2023-10-15 未被动）。残留偏差：paths 非穷举（弱于 R8 一一对应标准）+ 时间戳未来漂移 ~10 分钟（归 Q-18）。rev 64 同时声明"后端不再改契约形态"（契约冻结）。

### Q-12 · 已验证候选未提交（原 P2-001）→ resolved（R19）

- 49 个跟踪文件（R10 时点 56 个，+3761/−776；R11 时点 62 个，+4539/−796；R12 时点 101 行、+4589/−796；R13 时点 102 行、+4767/−825；R14 时点 103 行、+4834/−826；R15 时点 107 行、+5395/−911；R16 时点 107 行不变、+5454/−911；R17 时点 108 行、+6062/−919；R18 时点 108 行、+6337/−923）+ 大量未跟踪文件承载 M2 账号/M3 父链/M3-3 适配器/M3-4 结构门/M4-0 样本/M4-1 安装器计划层与执行器/M4-1 app 接入/M4-3 导入与 W-110/W-113/W-117/W-118 候选。
- **R19 闭合**：工作树整体入库——21:39 检查点提交 `c90c394`（151 files、+21291/−932，author contributor-02@ylmcl.invalid）覆盖 R18 全部未提交内容 + agents 登记体系/docs/scripts/.gitignore/Cargo.lock；随后内容等价重写为 `ff05d1b` 落位保全分支 `codex/pre-v0-1-0-main`（父链 re-hash 至 `ac18fa0…`），status 清零至 1 行（活跃登记）。main 另经集成线交付（`09dcc83`→`3691291` v0.1.0 标签→`6d84ff9`）。未按主线拆分为一次性检查点：专用分支整体保全 + main 集成线双轨可接受，风险闭合；残留远端分歧移交 **Q-24**。

### Q-13 · R4 读侧迁移（原 P2-002）→ resolved（R17）

- 原状：[instances.rs](../crates/ylmcl-app/src/instances.rs) 读路径 `migrate_schema_zero` 有写副作用；M3-4 导入前必须改为显式事务、列表只读。
- **R9（W-100 结构门）**：引入 `RegistryWrite::{ReadOnly, Migrate}`；`ReadOnly` 走纯解析 `read_schema_zero` 且不 rename（[instances.rs#L648-L673](../crates/ylmcl-app/src/instances.rs#L648-L673)）；`list`、`create_instance` 选中读取与实例详情用只读入口（[instance_service.rs#L20](../crates/ylmcl-app/src/instance_service.rs#L20)、[#L32](../crates/ylmcl-app/src/instance_service.rs#L32)）；install/launch/rename/config 保留写前迁移。无 id 旧文档改用目录名+名称+版本派生稳定 id。代码经 R9 逐项复核，app lib 77/0 通过；gpt-executor 真实实例联调中 instance.json/launcher.json SHA-256 前后不变，互证读侧无写回。待 M3-4 导入集成时对写前迁移语义做最终确认。
- **R10（W-105）**：W-100 只读清单存在残留路径——`list_instance_sessions`（会话观察）仍走 `Migrate`，前端真实 UI 回归（W-104）捕获"选中 legacy 详情即迁移"。已改用 `find_read_only` + 回归测试（[runtime.rs#L1431-L1443](../crates/ylmcl-app/src/runtime.rs#L1431-L1443)），定向 9/0 通过，真实窗口复验目录/散列不变。列表/详情/会话观察三路径均只读；install/launch/rename/config 写前迁移保留，语义待 M3-4 集成最终确认（不变）。
- **R17（W-117）关闭**：M3-4 导入（W-110，R13 复核）写前迁移语义无问题；W-117 再次确认全量读路径（`list`、`create` 后 summary、`instance` 详情、`list_instance_sessions`）全部走 `RegistryWrite::ReadOnly`/`find_read_only`，install/launch/rename/`set_isolation`/`set_loader` 用 `Migrate`（拥有实例、有写意图）。所有读路径零写副作用，P2-002 关闭。

### Q-14 · 根目录 `--help/`（原 P3-001）

- 真实实例数据目录（hardlink/natives/recovery），说明旗标形字符串被当目录名接受。目录处置需用户决定，不得当垃圾清理。

### Q-20 · 实例页把 list 与 launcherState 并联，launcher 文档损坏时整页不可用（R18 新增）

- 前端：[NativeInstances.tsx#L64-L74](../frontend/src/pages/NativeInstances.tsx#L64-L74)（`reload`）与 [#L90-L112](../frontend/src/pages/NativeInstances.tsx#L90-L112)（首次加载）均用 `Promise.all([list(), launcherState()])`，任一 reject 即整体失败。
- 后端差异：`list` 读 launcher 失败时**降级为 issues 继续返回实例**（[instances.rs#L981-L987](../crates/ylmcl-app/src/instances.rs#L981-L987)）；`launcher_state` 走 `load_launcher_state` → `read_launcher_document`，对无效 JSON/不支持的 schema/未知形状直接返回 `InvalidArgument`（[instances.rs#L1023-L1062](../crates/ylmcl-app/src/instances.rs#L1023-L1062)）。
- 影响：launcher.json 异常（损坏、旧 schema、手工编辑）时页面只剩"未能读取实例，请刷新重试"，实例列表、选择、启动入口全部不可达；恰恰是用户最需要降级查看实例的场景，且刷新无法自愈。
- 建议（不代改）：默认策略读取降级为可选（`launcherState()` 失败时保留列表并显示提示，策略控件禁用），或先渲染 `list()` 结果再异步补默认策略；不要因附属状态失败阻断主列表。
- **R19 复核（fixed-pending-verify）**：W-085 重构后修复落在 [nativeInstanceStore.ts#L56-L86](../frontend/src/lib/nativeInstanceStore.ts#L56-L86)——`refresh()` 用 `Promise.allSettled([list, launcherState])`：list 失败走主错误路径，launcher 失败降级（`launcherError` 置位、策略控件禁用、实例列表保持可用），另有 revision 守卫防过期响应覆盖；即 R18 建议的修复形态。代码复核通过，真实窗口复验待。

### Q-21 · reload 覆盖未保存的启动器默认策略选择（R18 新增）→ fixed-pending-verify（R19）

- [NativeInstances.tsx#L72](../frontend/src/pages/NativeInstances.tsx#L72)、[#L98](../frontend/src/pages/NativeInstances.tsx#L98)：`reload` 成功路径无条件 `setLauncherPolicy(launcher.isolation_policy)`。
- 影响：用户在下拉中选择新的默认策略但尚未保存时，任何触发 `reload()` 的其他操作（改名、设为当前、声明/清除组件、导入整合包、手动刷新）都会把选择重置为服务端旧值，用户需重选；不会写入错误值（未保存即未发送）。
- 实例级选择未受影响：`useEffect` 有 `editorInstance.current !== focused` 守卫（[#L126-L141](../frontend/src/pages/NativeInstances.tsx#L126-L141)）。
- **R19 复核（fixed-pending-verify）**：W-085 将 NativeInstances 页整体重构拆分（store + Editor/Settings/Workspace），启动器默认策略表单迁至 [NativeSettings.tsx](../frontend/src/pages/NativeSettings.tsx)——`policy = editedPolicy ?? store.launcherPolicy` 草稿优先，仅保存成功清除草稿（[#L36-L42](../frontend/src/pages/NativeSettings.tsx#L36-L42)），后台刷新覆盖 store 值不再波及未保存选择；launcherError 降级时控件禁用与 Q-20 一致。代码复核通过，真实窗口复验待。

### Q-22 · 外观 store 全局单例目标互踩（R19 新增）

- [nativeAppearanceStore.ts](../frontend/src/lib/nativeAppearanceStore.ts) 为模块级单例 + revision 守卫 last-load-wins；[NativePlayer.tsx#L30](../frontend/src/components/NativePlayer.tsx#L30)（工作区常驻）与 [NativePlayerPreview.tsx#L22](../frontend/src/components/NativePlayerPreview.tsx#L22)（对话框）共用同一 store。
- 影响：两组件挂载且 `AppearanceTarget` 分歧时，任一 `load(target)` 都 `revision++`，另一组件随后渲染新目标的数据（显示与编辑目标错位；preview 的编辑闭包仍绑原 target）。同目标场景（preview 由 NativePlayer 以当前 target 打开）无影响。
- 缓解现状：对话框打开期间后台选择不可交互、双方初始同源，现实可达性低，评低。建议方向（不代改）：按 target 分桶缓存或消费方局部 store。
- 注意：`update()` 来源白名单（仅本地 data:PNG/内置默认）与后端 PNG 校验不受此问题影响。

### Q-23 · v0.1.0 标签制品滞后于 W-085 修复（R19 新增，需用户决策）

- 时间线：`v0.1.0` → `3691291`（21:18 合并基线）；W-085（gpt-reviewer，23:17 `6d84ff9`）自曝"人物代码未丢失但 App 仅 preview 渲染，真实路由大量被 NativeUnavailable 替代，皮肤仍只在 preview store，dragDropEnabled=false"，**定性为旧完成口径的实际缺口**；随后在 main 修复（NativeWorkspace 接管真实模式、WebGL 人物恢复、contract/app/Tauri 外观持久化、拖放启用）并更正 RELEASE-V0.1.0.md。
- 现状：已生成的 v0.1.0 Release 成品（标签 + 制品）能力低于修正后文档口径；W-085 明确"不替换旧 v0.1.0 制品"。
- 处置：是否随 main 当前状态重打标签/重出制品由用户决策；在决策前，RELEASE-V0.1.0.md 的更正记录是该差异的披露载体。

### Q-24 · 远端引用与重写后本地历史分歧（R19 新增，需用户决策）

- 事实（R19 时点）：`origin/main=db24e53`（11-01，严重滞后）；`origin/codex/pre-v0-1-0-main=c90c394`（21:39 检查点，重写前散列）；本地 `codex/pre-v0-1-0-main=ff05d1b`（内容等价重写：同为 151 files +21291/−932，父链 re-hash 至 `ac18fa0…`）；`v0.1.0` 标签仅本地。
- 风险：直接 push 本地分支会被拒（非 fast-forward）或诱导 force push（覆盖远端历史）；`docs/GITHUB-UPLOAD.md`（21:27）描述的上传流程未覆盖"推送后重写"场景。
- 处置：推送/标签发布前需显式对账（删除远端旧分支重推 / force-with-lease / 保留旧散列为归档分支），由用户决策；本跟踪不代执行任何 Git 写操作。

### Q-25 · worktree-bootstrap 基线测试失败（R19 新增）

- [scripts/worktree-bootstrap.test.mjs](../scripts/worktree-bootstrap.test.mjs)：`coordinator.workspace().root` 断言得 undefined（W-086 披露）；在干净 main（43b0a21，重写前散列口径）同样失败，**非 W-085 引入**。
- 处置：独立切片定位；不得由 UI 交付宣称已修复。本审查环境无 node/pnpm（Q-18/D4 同源环境限制），无法独立复跑，登记依据为 W-086 披露 + 文件在库（ff05d1b）。
