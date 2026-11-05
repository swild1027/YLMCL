# 可替换身份与协作交接协议 v1

本规则由用户要求的可替换 agent 协作机制建立。它允许共同方法/规矩写入 agents；不把执行指挥卡搬入 agents，不改变“个人表达不向其他 agent 发命令”的既有边界。

## 1. 一份信息一个职责

- 最新用户指令：确定授权、目标与身份；相冲突时优先，跨 agent 影响追加 H 记录。
- PROJECT.json：最短的方向/不变量/四身份与文档索引、当前分工允许范围；不重复维护阶段进度。
- docs/ROADMAP.md：唯一总体阶段计划；COMPATIBILITY 是专项架构约束。
- `<身份>/CURRENT.json`：该身份当前切片、盘面、边界、证据和下一步；可用带修订的方式更新，不承担历史全量。
- LOG.md / `<身份>/NOTES.md`：只追加的共享索引与公开工程表达；日期报告/专题文件保留具体证据，旧结论不静默改写。
- 实际 HEAD/diff/运行结果：决定代码现在是什么；它们不会自行改变用户想要什么。实施声明不等于独立验证，独立验证不等于最终集成。

身份可以轮换模型/会话；同一个身份同一时刻只登记一个写入 session。返回的旧会话是重新加入者，先读取现况，不天然拥有优先权。新指令变更分工时同步 PROJECT 允许范围与 CURRENT，并记录依据，不根据代号永久锁死角色。

## 2. CURRENT 必填内容

采用仓内四份 CURRENT 的现行 JSON 结构。工具检查 schema_version=1；破坏性字段变化先有迁移说明。快照保持短，只放能改变下一步判断的信息。

- role / revision / updated_at / baseline_commit：身份、递增修订、UTC 时间及观察/核对所依据的具体提交。
- session：当前登记的会话 ID、开始时间、替换来源；空值仅表示未登记，不能证明没有外部写入者。
- task.id / stage / status / objective：当前切片与所处总体阶段。status 为 planned/in_progress/implemented/needs_review/blocked/done；这是任务状态，不是全工程已集成状态。
- task.scope：此次实际可写的具体相对文件或目录/，不得用含糊的“全项目”。PROJECT allowed_scope 是当前分工上限；每次尽量缩到实际文件，工具拒绝越界和已登记的重叠写入。
- non_goals / completed / next_actions / blockers / dependencies：明确不做什么、已完成什么、马上可做什么、被什么阻挡、依赖谁的哪个接口/交付。未知写未知，不能伪造待办已派发。
- read_next：必要来源索引，优先短专题/具体验收入口；NOTES 中再按 W 编号定位。
- working_copy：未提交路径、归属、是否可继续、是否可构建、下一步修补动作。没有确认就写归属待确认；不能以 Git 未跟踪为由当成垃圾。
- evidence：每项含 kind/ref/summary；kind 只用 observed/reported/verified/unverified。验证项额外记录命令、提交或工作树状态、时间、完整统计/退出码、局限，或指向含这些信息的持久文件。
- handoff：当前总结、最近共享 W 编号、检查点是否本人确认；释放时自动记录上一会话。事实不明不能只写“继续上轮”。

CURRENT 不记录原始思考过程、长日志、密码/令牌、完整私密命令或虚构验证。需要保存的是决定、依据、失败尝试的具体条件和下一步。长探针过程留专题文件，摘要足以让接替者不用重做已排除的路线。

## 3. 确认与认领

先 brief，再核对任务授权、相关提交/diff、前任活动和 scope。若快照过期，重建到能回答方向/盘面/下一步/边界/证据后再开始写代码；缺一个局部事实只查对应来源，不默认全仓重审。

Git 是所有 AI 开发的强制底层流程。代码、测试、fixtures、配置或文档写入前必须完成 [GIT.md](GIT.md) §0 的分支、独立 worktree 和 scope 门禁；纯只读审查除外。开发交付必须由 owner 精确暂存、提交并报告 SHA，主控不接收只有未提交 diff 的完成声明。既有成果保留并按归属接续，不用 reset/stash/代提交伪造合规。产品 release 与协作 session release 严格区分，前者只由用户明确命令授权主控创建。

claim 使用刚读取的 revision：

```powershell
node agents/coord.mjs claim ds-executor --expect 1
```

保存输出的 session.id；这是协作代次标识，不是安全凭据。脚本拒绝重复认领和旧 revision。任务状态为 done 或范围已变化时，先按已有授权重新明确切片，不把旧 objective 继续当新指令。

若用户明确替换且已确认旧写入者停止，可以替换活跃登记：

```powershell
node agents/coord.mjs takeover ds-executor --expect 4 --previous OLD_SESSION_ID --previous-stopped --reason '用户替换；旧会话已停止，已核对工作树'
```

`--previous-stopped` 是调用者对实际事实的确认，不是脚本能终止旧 agent 的证明。仅说“我是某身份”、时间久、PID 消失或无响应都不能证明生产文件不再被修改。有明确替换但停止情况不明时，只读核查/推进无冲突任务；必要时简短向用户说明只缺“旧写入者是否已停止”。不要重复索要已有授权。

替换会产生新 token；旧 token 的 checkpoint、record、release 都被拒绝。旧 agent 返回先 brief；不能复制新 token 冒充当前会话，也不能凭旧记忆覆盖 CURRENT 或前任代码。

## 4. 检查点与释放

每个有意义的小步骤前写意图，完成后写事实；接口/范围/阻塞变化、失败后改策略、长命令开始/结束、上下文压缩前或轮次结束都更新。无需按固定分钟空写心跳。

patch 文件放 target（Node JSON 写文件或安全编辑器保存），只包含要替换的顶层字段：baseline_commit、task、read_next、working_copy、evidence、handoff。嵌套对象整体替换，所以先读现值再构造，不提交旧副本。role/session/revision 不允许通过 patch 改写。

```powershell
node agents/coord.mjs checkpoint ds-executor --session SESSION_ID --expect 2 --patch target/checkpoint-ds-executor.json
```

一次 checkpoint 的最小 patch 示例：

```json
{
  "handoff": {
    "summary": "缓存交错测试已完成；未提交改动仅属当前切片，尚缺独立复核。下一步补指定恢复窗口证据。",
    "last_log": "W-040"
  }
}
```

示例 W 编号不是保留号。真正变更 baseline 时填写刚核对的真实 SHA；不为了消除过期警告而盲改。task/working_copy/evidence 也要在相应事实变化时补齐。工具的 CAS 修订检查失败后重新读状态、比较双方修改，再构造新 patch，不能只把 expect 数字改大重放旧内容。

让位或结束时先停所有可能继续写入 scope 的命令/异步进程；不能交接时后台仍改文件。记录构建/测试的 PID/输出位置与是否仍在运行，用户游戏进程按产品关闭策略单独处理，不误杀。

最终 record 后，用最新修订与完整接手快照释放：

```powershell
node agents/coord.mjs release ds-executor --session SESSION_ID --expect 5 --patch target/checkpoint-ds-executor.json
```

释放只变更该身份登记，不清理源码、不 reset/stash、不提交任何人的改动。新接替者继续采用新 token；原 agent 回来同样如此。

## 5. 记录与并发

同一文件同一时刻一个生产写入者；读取、独立探针不抢写锁。共享 LOG/本人 NOTES 用 record 自动取当下最大 W+1 并追加，避免四人手动竞争编号：

```powershell
node agents/coord.mjs record ds-executor --session SESSION_ID --expect 4 --entry target/record-ds-executor.json
```

entry 是短 JSON，必填 title、changes、findings、conclusion、remaining、next、impact、evidence；可选 types。conclusion 写本轮真实命令/数字，没测就写没测；引用旧结果时标时间/基线。输出新的 W 编号和 revision，record 不自动释放。

record 在同一短临界区内取号，写前保存 `.coord-record.json` 日志；中断后下次受保护操作按已捕获前缀补齐 LOG/NOTES/CURRENT，已写完整的不重复。出现不相符的外来追加就保留所有内容和恢复记录并报冲突，不截断别人的记录。修复后再恢复，不能删除恢复记录来假装成功。

H 表相对低频，仍按 agents README 的只追加/当前最大号/写后查重规则；同一时间由本次人类决定的记录者处理，其他人引用，不重复记同一决定。H 发生竞争时重新取号并只修正自己的新增行。不要把协调工具的 W 取号保证误称为所有手工追加也有锁。

`.coord.lock` 只保护工具的短读改写/记录，不在生产开发期间长期持有；活跃 session 和 scope 存在 CURRENT 中。工具锁存在时不按超时接管。命令崩溃遗留锁时，先读锁内容、确认前一个协调命令已终止且没有写入，再仅移除该确切锁文件；后续受保护操作先恢复 pending record。PID/时间仅作线索，不是活性证明。

工具是本地协作约束，不是 OS 文件权限、身份认证、跨机器锁或任意编辑器强制互斥。绕过协议的会话依然能写文件；发现这种变更先保留盘面、同步归属。跨机器/分离 worktree 接手需要把代码、未提交补丁和检查点一并交付，不能只复制 CURRENT 或聊天摘要。缺少前任未落盘内容时明确证据缺口。

## 6. 最小交付与独立验收

实施者交出：切片目标/状态、实际提交与未提交归属、接口/架构影响、验证命令与统计、未解决项、接续动作。质量面给 fixed/partial/unverified 与证据，不转贴长排查过程；总体面按边界/方向/状态资源所有权作最终裁定。接替前任不会把同一成果变成独立审查。

评审结论绑定具体提交/工作树；相关实现改变后重新判定，不改历史结论。测试通过不自动证明 UI 操作可达、真实窗口运行或进入世界。恢复/提交/取消/资源释放与成功路径同权。

本机制没有“所有人都批准才可修改”的流程。已授权范围内按两执行主线继续，ds-reviewer 辅助局部推进，leader 保持全局/最终验收。没有新用户指令时，不以接手为理由另起路线图、增加新身份目录或重做已完成工作。

### 计划表达与去重（2026-11-02 用户补充）

每个工作包只点明目标、唯一实施 owner、可写范围/关键边界、交付及可执行下一步；注明必要依赖即可，不预写内部实现步骤。共同接口明确谁定义、谁消费；同一问题由一位实施者修复，其他人复用证据。计划按当前交付状态接续，不把待复核成果重派为从零实现。详细排查和过程留对应工作面，方向/边界仍在 ROADMAP，执行指挥卡仍只在对话交付。

### 主控调度的落盘与直达（2026-11-05 用户补充）

- 主控每次分发任务、改变优先级、依赖或写入边界时，默认同步写入工作区。安排摘要只点明当前现状、唯一 owner、下一步、scope、先后/并行及等待条件、交付接点，不要求长篇步骤；不能仅在与用户的对话里解释。
- 现行安排优先更新 ROADMAP 对应工作包/当前调度；共同入口只链接，不新增第二份路线图，不把给执行者的逐字指挥卡堆入 agents。本人 CURRENT 只记录主控的接续状态，不能代替执行者可读的共同安排，也不代认领他人。
- **直接会话例外：** 能直接与目标 agent 会话交流时，可以直接发送清楚的安排，免重复落盘同一调度摘要。例外逐个对象适用：一位已直达，不代表其他对象也已收到。区分已发送、已接收和已开始，不把工具发送成功写成已开工；持久接口决定与完成状态仍按既有规则更新。
- 无直接会话通路时，主控负责提供目标 agent 可见的文件入口。独立工作树不会自动同步：须明确文档所在工作树/相对路径、提交 SHA 和读取或接入方式；仅写在本人尚未共享的分支不算已送达。需要用户转发时交付简短入口即可，不让执行者从旧 CURRENT 猜新任务。

## 7. 本轮启动与回归自检

四个 CURRENT 是 leader 按记录/HEAD 建立的 bootstrap，其他身份未被代认领，也未被宣布停止。首次采用后由实际接手者确认归属/证据。旧工具/会话未采用协议的过渡期，未提交改动不能推定无人所有。

```powershell
node agents/coord.mjs brief gpt-executor
node agents/coord.mjs check
node --test agents/coord.test.mjs
```

验收关注：新 agent 只凭身份能找出当前目标/下一步/边界；旧 agent 被替换后 token 不能写；过期 revision 不能覆盖；重叠 scope 被拒；日志中断可恢复而不吞外来内容；新 HEAD/脏工作区可见。脚本检查通过只说明协作机制通过相应验证，不宣称解决全部产品缺陷。
