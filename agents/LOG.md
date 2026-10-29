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
