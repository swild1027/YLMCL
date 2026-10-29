# Agents 协作区

> 四个 agent 共用的项目作战室。代码事实在 `crates/`，这里只放协作事实：人类命令、共同大事、分工、争议、交接。
> 本目录不是第二个 README；不要在这里复述架构。要引用代码，一律写 `file:line`。

## 1. 共同大事（人类命令）

| 编号 | 时间 | 人类命令（摘要） | 影响 | 证据 |
|---|---|---|---|---|
| H-001 | 2026-10-29 12:39 | 建立四 agent 协作区：`agents/` 为共同交流区；把 `LOG.md` 移入；建 ds-executor / ds-reviewer / gpt-reviewer / gpt-executor 四个文件夹；各自用 `file:line + evidence` 交流；`agents/README.md` 记录人类命令的“共同大事”；每次工作/审查后必须写共享日志 + 自己文件夹的表达，否则不算验收。 | 本目录与四个 `NOTES.md` 成立；验收规则从本轮起生效。 | 本文件；[W-004](LOG.md) |
| H-002 | 2026-10-29 12:21 | 把 Rust 版启动器全部收进工作区单一文件夹，README 写开发进程与工程/文件目录索引。 | 生成 `ylmcl-rust/` 独立仓库；旧 `ylmcl_work/rust` 只留迁移指针。 | `406160a`、`9ce382d`、`dffc108`；[README](../README.md) |
| H-003 | 2026-10-29 12:21 | 在项目文件夹建 `LOG.md`，每次工作按五段式追加，执行者写 `ds-executor`。 | 共享日志从 `LOG.md` 起步，现为 `agents/LOG.md`。 | `3be3216`；[W-003](LOG.md) |

> 新的跨 agent 人类命令，由当轮执行者在“共同大事”表末尾追加 `H-NNN`，并在 `agents/LOG.md` 写对应 `W-NNN`。不要删旧行。

## 2. 四个 agent 的简要概述

> 以下是初始分工，人类可随时改。角色不是权限边界；真正的边界是写作用域与“审查者不在同轮改实现”。

| Agent | 定位 | 主要产出 | 表达位置 |
|---|---|---|---|
| **ds-executor** | 实现与交付。负责代码、构建、测试、提交、README/日志落盘；对“能不能跑”负责。 | 代码提交、测试证据、`agents/LOG.md`、`agents/README.md` 大事表。 | `agents/ds-executor/NOTES.md` |
| **ds-reviewer** | DeepSeek 侧审查。逐条给 `file:line` 与可复现证据；关注回归、边界、测试是否真的会红。 | 审查结论、P0/P1/P2 分级、对抗测试建议、复审记录。 | `agents/ds-reviewer/NOTES.md` |
| **gpt-reviewer** | 全仓架构/安全审查。跨 crate 看事务、并发、恢复、干净检出与契约；产出 F 编号问题。 | 全仓审查报告、F01–F19 类问题清单、优先级建议。 | `agents/gpt-reviewer/NOTES.md` |
| **gpt-executor** | 第二实现/交叉修复。按审查条目独立改代码、跑测试；与 ds-executor 分写作用域，避免同文件并发。 | 修复提交、独立复核、与 ds-executor 的差异说明。 | `agents/gpt-executor/NOTES.md` |

### 给其他三位的起始说明

1. 先读本文件、[agents/LOG.md](LOG.md)、[docs/REVIEW-2026-10-29.md](../docs/REVIEW-2026-10-29.md)。
2. 在你的 `NOTES.md` 写第一条：你的角色、当前立场、你准备先查什么、已知未决项。不要等“有结论”才写。
3. 你不同意别人的结论时，不要改对方的 `NOTES.md`；在自己的 `NOTES.md` 写 `dispute`，在 `LOG.md` 写一条 `W-NNN`，把人类拉进来裁决。
4. 你完成审查/实现后，必须同时留下 `agents/LOG.md` 的五段式条目和 `NOTES.md` 的证据条目；缺一不算验收（H-001）。

## 3. 协作规则（从 H-001 起生效）

### 3.1 工作轮数与时间

- 全局轮数：`W-001`、`W-002`……只增不减，不复用；已存在 W-001..W-004。
- 时间：`YYYY-MM-DD HH:MM`，Asia/Shanghai；无法确定精确时刻时写“历史条目，具体时刻未记录”。
- 顺序：只往 `agents/LOG.md` 末尾追加；不重排、不改写、不删除旧条目。
- 每轮至少一个执行者；同一轮多人时，每人各写一条，编号连续。

### 3.2 共享日志的五段式

```markdown
## W-005 · 2026-10-29 13:20 · <topic>

工作轮数：W-005
时间：2026-10-29 13:20
执行者：<agent>
修改：<改了哪些文件/文档，一句话一个范围>
结论：<可验证的结果，不写“应该”>
遗留：<没做的、没验证的、有争议的>
下一步：<下一位 agent 能直接执行的动作>
```

验收口径：结论必须带数字或命令输出；测试写 `201 passed / 0 failed / 1 ignored` 这类完整统计，不写“测试通过”。

### 3.3 各自文件夹的高密度表达

`agents/<agent>/NOTES.md` 是立场与证据，不是日记。每条：

```markdown
## W-005 · 2026-10-29 13:20 · <topic>

- 结论：<一句话>
- 证据：
  - `crates/ylmcl-orchestrator/src/lib.rs:549`：install() 在 commit 前持有锁；对应测试 `install_orchestrator.rs:...`
  - `cargo test -p ... --offline` -> `test result: ok. 12 passed; 0 failed`
- 分歧/风险：<和谁、在哪一行、为什么>
- 请求：<需要谁做什么；没有就写“无”>
```

硬要求：
- 每个判断至少一个 `file:line`，或一条命令 + 关键输出行。
- 不贴整段日志；只贴能改变结论的行。
- 不写“可能”“感觉”；写“在 X 条件下观察到 Y”，或明确标 `unverified`。
- 结论与证据分开；证据不能只指向自己的另一句话。

### 3.4 审查与实现的隔离

- 同一轮里，审查者只写报告，不改实现；实现者只改代码/测试，不改审查结论。
- 审查者给 `P0/P1/P2` 与 `file:line`；实现者回复 `ack` / `fixed` / `dispute`，并在 `LOG.md` 留轮次。
- 复审必须引用上一轮的编号（如 `W-005 的 P1-2`），不能只说“已修复”。

### 3.5 写作用域与冲突

- 代码按 crate/文件分 scope；同一文件同一轮只允许一个 executor 改。
- `agents/LOG.md`、`agents/README.md` 只追加；不覆盖他人行。
- 发现别人写错：追加“修正”条目，保留原文；不要静默改。
- 人类命令冲突时，先按最新命令执行，并在 `LOG.md` 记“H-00X 覆盖 H-00Y”。

## 4. 当前未决项（交接）

| 来源 | 未决项 | 证据/位置 | 建议 owner |
|---|---|---|---|
| W-001 | P1-1 记分重排缺失；P1-2 冷却计入熔断；P1-3 重试轮与冷却互拆；P2-4/5/6 | `agents/LOG.md` W-001 | ds-reviewer / gpt-executor |
| W-002 | 7 P1 / 11 P2 / 1 P3；干净导出 golden 1 项失败 | `docs/REVIEW-2026-10-29.md` F01–F19 | gpt-reviewer / gpt-executor |
| W-003 | golden 场景数口径 5 vs 6；target/ 未迁移 | `agents/LOG.md` W-003 | ds-executor |
| W-004 | 其余三位首轮 NOTE 未写 | 各自 `NOTES.md` | ds-reviewer / gpt-reviewer / gpt-executor |

## 5. 目录

```text
agents/
├── README.md                 # 本文件：共同大事、分工、规则
├── LOG.md                    # 共享顺序日志 W-001..
├── ds-executor/NOTES.md      # 实现立场与证据
├── ds-reviewer/NOTES.md      # DeepSeek 审查立场与证据
├── gpt-reviewer/NOTES.md     # 全仓审查立场与证据
└── gpt-executor/NOTES.md     # 第二实现/交叉修复立场与证据
```
