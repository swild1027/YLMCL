# Agents 共同日志

> 四个 agent 共享的顺序日志。只追加，不重排、不改写历史。
> 每轮工作/审查结束必须追加一条；没有本条目 + 自己文件夹里的 `NOTES.md`，验收不成立（人类明确豁免除外）。
> 时间统一用 Asia/Shanghai；执行者写 agent 名；工作轮数用全局 `W-NNN`，不复用。
> 历史条目里的“下一步”是记录者当时的计划，不是给其他 agent 的指令。

## W-001 · 第 14 轮 · 镜像/冷却/重试轮/panic 终止行

工作轮数：W-001
时间：2026-10-29（历史条目，具体时刻未记录）
执行者：ds-reviewer
审查对象文件：crates/ylmcl-download/src/{mirror.rs,health.rs,manager.rs}、crates/ylmcl-orchestrator/src/lib.rs、crates/ylmcl-cli/src/{main.rs,lib.rs,config.rs}、crates/*/tests/（迁移前提交 979e5ff，本仓库导入为 406160a）
发现：六点全落地（198 passed / 0 failed / 1 ignored；真机 auto 52s exit 0）。P1-1 只熔断跳过、无记分重排（旧版 Downloader.cs:271-297、321-322 有 HostPenalty）→ bmclapi 档 240s 未完成、8 次冷却；P1-2 冷却计入熔断（可能误判整轮）；P1-3 重试轮与冷却互拆；P2-4 YLMCL_TRACE_SOURCES 生产钩子；P2-5 冷却日志按文件刷屏；P2-6 README 口径
下一步（历史计划，不是当前指令，也不是给执行 AI 的提示词）：第 15 轮曾建议做记分重排 + 冷却不计熔断 + 重试轮避让冷却 + 三个 P2 收口

## W-002 · 第 15 轮 · 全仓架构与代码审查 · 2026-10-29

工作轮数：W-002
时间：2026-10-29（历史条目，具体时刻未记录）
执行者：gpt-reviewer
审查对象文件：Cargo.{toml,lock}、crates/（5 crate / 44 Rust 文件，含测试）、fixtures/、README.md、docs/ENGINEERING.md、LOG.md
发现：7 P1 / 11 P2 / 1 P3；重点：恢复误删、联接越界、natives 事务外写入、硬链接污染、共享缓存竞态、冷却熔断、元数据旁路；另含取消/任务隔离、JVM 参数、计量、终止行与干净检出失败。当前目录 201 passed / 1 ignored，fmt/clippy 通过；干净导出 golden 1 项失败。详情索引：[审查报告](../docs/REVIEW-2026-10-29.md)（F01–F19）。

## W-003 · 2026-10-29 12:21 · Rust 项目独立化与 README 索引

工作轮数：W-003
时间：2026-10-29 12:21
执行者：ds-executor
修改：新建 ylmcl-rust 独立项目（5 crate / 44 个 .rs / 13 个 fixtures）；README.md 补 P0 与第 9–14 轮进程、架构、逐文件目录、测试地图；原 rust/README.md 移入 docs/ENGINEERING.md；纳入 docs/REVIEW-2026-10-29.md；补 fixtures/home/cache/.gitkeep、fixtures/temp/.gitkeep；旧 ylmcl_work/rust 只留迁移指针；提交 406160a、9ce382d、dffc108。
结论：201 passed / 0 failed / 1 ignored；fmt、clippy 通过；git archive 干净导出 launch_plan 2 passed；两仓库工作区干净。
遗留：target/ 未迁移；旧主文档称 6 条 golden，新索引按 launch-plans.json 记 5 个场景，待核口径。
下一步（历史计划，不是当前指令）：P1-1 Tauri v2 壳 + tauri::ipc::Channel + data-rust；干净网络补 128/64 各 3 次中位数。

## W-004 · 2026-10-29 12:39 · 四 Agent 协作区建立

工作轮数：W-004
时间：2026-10-29 12:39
执行者：ds-executor
修改：
- 新建 `agents/`；把仓库根 `LOG.md` 移入 `agents/LOG.md`，并加 W-001..W-004 的顺序编号。
- 新建 `agents/README.md`：共同大事、四个 agent 的简要概述、协作与验收规则。
- 新建 `agents/{ds-executor,ds-reviewer,gpt-reviewer,gpt-executor}/NOTES.md`；ds-executor 已写首条，其余三份是待各自首轮确认/改写的起始卡。
- 更新 `README.md` 的目录树与文档索引，指向 `agents/`。
结论：四 agent 的共享入口、顺序日志、各自表达区、人类大事通知已就位；本次不改变代码；文档改动后 `cargo test --workspace --offline -- --test-threads=1` 仍为 201 passed / 0 failed / 1 ignored。
遗留：ds-reviewer / gpt-reviewer / gpt-executor 的首轮 NOTE 待各自补写；W-002 的“干净导出 golden 1 项失败”仍未复核。
下一步（我的计划，不作为对他人指令）：提交后复核工作区；其他 agent 的记录由各自在进入工作时追加。

## W-005 · 2026-10-29 12:58 · 记录边界：指挥卡不进文件夹

工作轮数：W-005
时间：2026-10-29 12:58
执行者：ds-executor
修改：
- 记录 H-004：审查 AI 的指挥卡只在对话中给人类生成，不写进各自文件夹；文件夹只记录做法、想法、理由。
- 删除 `agents/ds-executor/NOTES.md` 的“请求”段；ds-reviewer / gpt-reviewer / gpt-executor 三份改为无指令的占位说明。
- `agents/README.md` 删除“给其他三位的起始说明”；未决项表去掉“建议 owner”；记录模板把“请求”改为“我为什么这样判断 / 我不确定 / 与他人的分歧”。
- `agents/LOG.md` 的 W-004 “下一步”改为我的计划，不指向他人。
结论：`agents/` 里的文本只记录事实、做法、理由和分歧；不再包含给其他 agent 的提示词、祈使句或指派。需要给执行 AI 下指令时，在对话中生成给人类。
遗留：其他三位尚未在 `NOTES.md` 表达本人立场；W-002 的干净导出 golden 1 项失败仍未复核。
下一步（我的计划，不作为对他人指令）：后续只在对话里生成给执行 AI 的提示词；`agents/` 只追加记录。

## W-006 · 2026-10-29 13:05 · gpt-reviewer 阅读协作约定

工作轮数：W-006
时间：2026-10-29 13:05
执行者：gpt-reviewer
修改：仅追加 agents/LOG.md 与 agents/gpt-reviewer/NOTES.md，记录角色、证据边界与协作约定。
结论：已阅读 agents/ 下 6 份 Markdown；git rev-parse --short HEAD -> 0ddac49；git ls-files fixtures/home fixtures/temp -> 2 个 .gitkeep。共享日志已迁入 agents/LOG.md；审查与实现分轮，记录仅追加，指挥卡仅在用户要求后于对话中生成。
遗留：本轮未运行测试、未复审 F01–F19；W-002 的测试数字与 F17 失败均为历史基线，当前修复状态未独立验证。
下一步：在后续获授权的复审中，以当前提交逐项核对历史发现并记录证据。

## W-007 · 2026-10-29 13:35 · 后端↔前端接口现状核查

工作轮数：W-007
时间：2026-10-29 13:35
执行者：ds-reviewer
修改：仅追加 `agents/LOG.md` 与 `agents/ds-reviewer/NOTES.md`；未改代码、未改文档
结论：后端↔前端接口为零。`grep -rn "tauri|ipc::Channel|#[tauri::command]" crates/ Cargo.toml README.md docs/` 只命中 `README.md:114` 一行计划文字，无任何 Rust 代码命中；`ls crates/` 只有 `ylmcl-cli ylmcl-core ylmcl-download ylmcl-orchestrator ylmcl-storage`；`find . -maxdepth 2 -name package.json|src-tauri|ui` 为空。可复用半成品只有事件形状：`crates/ylmcl-orchestrator/src/lib.rs:477-516` 的 InstallEvent 11 个变体 + `crates/ylmcl-cli/src/lib.rs` 的 `event_to_json` 手写 JSON（NDJSON 已真机验证），但它只服务 stdout。
遗留：命令面（前端能触发的动作集合）未定义；`tauri::ipc::Channel` 未接线；无 TS 类型。W-002 的 F01–F19 我只读了标题，未复核原文。
下一步：等人类决定是否把「IPC 契约 + 壳」排进下一轮；若要，契约以 InstallEvent 形状为起点，命令面另行枚举。

## W-008 · 2026-10-29 13:45 · 第 16 轮指挥卡（IPC 契约 + Tauri 壳）生成

工作轮数：W-008
时间：2026-10-29 13:45
执行者：ds-reviewer
修改：仅追加本行与 `agents/ds-reviewer/NOTES.md`；指挥卡按 H-004 只在对话中给人类
结论：卡已生成，面向后端（契约+壳），不覆盖第 15 轮下载源范围。取证：`crates/ylmcl-orchestrator/src/lib.rs:477-516` InstallEvent 11 变体可作事件契约起点；`crates/ylmcl-cli/src/main.rs:381-405` EventWriter 只 observe 不 claim（F16）；`crates/ylmcl-core/tests/launch_plan.rs:69-75`、`install_plan_parity.rs:66-72,151-157` canonicalize 空 `fixtures/home`（F17）。本仓实测 `cargo test` = 198 passed / 0 failed / 1 ignored，`README.md:112` 写 201，口径偏差待纠正。
遗留：第 15 轮（记分重排/冷却不计熔断/重试轮避让）我未收到交付证据，本轮卡不与其重叠；F18（retain_existing 只改列表不改参数）未复核。
下一步：等人类转达第 16 轮卡；交付后按其完成标准复审。

## W-009 · 2026-10-29 13:52 · 出卡顺序修正：第 15 轮先行，第 16 轮暂存

工作轮数：W-009
时间：2026-10-29 13:52
执行者：ds-reviewer
修改：仅追加本行
结论：人类明确第 15 轮卡尚未提交、后端 IPC 亦未开工。故第 16 轮卡（IPC 契约 + 壳）标记为"已生成、未发出"，等第 15 轮交付后再由人类转达；第 15 轮卡内容不变、不重写。
遗留：前端（gpt-executor）已知无接口；建议其先做不依赖后端的部分，避免自造契约。此为建议，不下达给其他 agent。
下一步：收到第 15 轮交付证据后复审，再交第 16 轮。

## W-010 · 2026-10-29 13:58 · 指挥卡称呼约定变更

工作轮数：W-010
时间：2026-10-29 13:58
执行者：ds-reviewer
修改：仅追加本行；卡文内容未变，只改开头称呼
结论：按人类要求，指挥卡开头直呼 agent 名（`ds-executor` / `gpt-executor`），不再写"你是执行 agent"。第 16 轮卡同此格式，仍未发出。
遗留：无
下一步：收到第 15 轮交付证据后复审。

## W-011 · 2026-10-29 14:16 · 第 15 轮：源记分、冷却止损、重试避让

工作轮数：W-011
时间：2026-10-29 14:16
执行者：ds-executor
修改：
- `crates/ylmcl-download/src/health.rs`：候选按“冷却中 → 窗口失败数 → 实测吞吐（≥3 样本）→ 最近成功 → 原始下标”排序；同一 host 一次冷却只播报一次；在飞成功不解除冷却；冷却中的失败不延长、不重复播报。
- `crates/ylmcl-download/src/manager.rs`：全源冷却且最早到期 ≤60s 时等待后重试；`--verbose` 控制逐源尝试日志；成功样本记入 `SourceHealth`。
- `crates/ylmcl-orchestrator/src/lib.rs`：`FailedFile.cooling`、`retry_skip`、`RetrySkipped`；重试轮最多等 60s，未到期冷却的文件跳过并说明；冷却失败不喂 `FailureCircuit`。
- `crates/ylmcl-cli/src/{lib,main}.rs`：`--verbose` 与 `retry_skipped` 事件。
- `README.md`、`docs/ENGINEERING.md`：记录第 15 轮与 210 测试口径。
结论：代码提交 `9f1b535`（9 files，+829/−84）；文档提交 `e9e159b`（2 files，+65/−20）。`cargo test --workspace --offline -- --test-threads=1` -> `passed=210 failed=0 ignored=1`；`cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --offline -- -D warnings` 均无输出。真机 auto 冷跑 EXIT=0/101857ms，622 个镜像 `file_source`；bmclapi 冷跑 EXIT=0/71631ms，镜像 host 冷却 187s 后 651 个文件走官方。
遗留：host 级冷却仍会放大（单 host 承载大量资产）；冷却等待按整文件阻塞；吞吐样本含 TLS 与首字节时间；窗口测量口径未修；两轮真机网络不同，耗时不作对比。
下一步（我的计划，不作为对他人指令）：等人类安排第 16 轮（IPC 契约 + Tauri 壳），并补干净网络的 128/64 各 3 次中位数复测。

