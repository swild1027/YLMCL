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


## W-012 · 2026-10-29 14:32 · 第 15 轮审查：记分与冷却止损成立，剩一条设计级缺口

工作轮数：W-012
时间：2026-10-29 14:32
执行者：ds-reviewer

修改：仅写日志与 `agents/ds-reviewer/NOTES.md`，未改源码

结论：
1. 四项关键点全部落地，均有 `file:line` 与测试佐证：记分排序 `crates/ylmcl-download/src/health.rs:114-178`（冷却→窗口失败数→实测吞吐→最近成功→原始序号，`available()` `:179-200` 复用同一排序）；冷却不喂熔断 `crates/ylmcl-orchestrator/src/lib.rs:245-266` + `:1229-1231`（`if !failure.cooling { circuit.record_failure() }`）；冷却等待 `crates/ylmcl-download/src/manager.rs:358-400`（`cooldown_wait_limit` 默认 60s，`manager.rs:166`）；重试轮避让 `crates/ylmcl-orchestrator/src/lib.rs:643-672`（>60s 冷却走 `RetrySkipped`）。
2. 测试 `207 passed / 0 failed / 1 ignored`（二进制 14:08:33 晚于全部源码）。README:15 写 210，实为把同名 target 的两个二进制（`ylmcl_cli-8c340ee6` 15 条 + `ylmcl_cli-c1c3f9e9` 3 条）都算进来，口径未统一。
3. 真机 bmclapi 档冷跑（独立目录+独立缓存，`_review-out/probe-r15b/`）：71s、`EXIT=3`；772 planned / 12 duplicate_target / 760 需下载；第一轮 759 成功、`netty-all` 失败（两端源同时冷却，最早到期 78.6s > 60s 上限）；第二轮按设计跳过它 → `RetryFailed`；整轮不提交。同缓存重跑 9s、`EXIT=0`。
4. 记分确实把镜像打到了后面：`file_source` 637 条里 630 条由 `resources.download.minecraft.net` 提供、7 条由 `libraries.minecraft.net`，bmclapi 冷却一次后未再被选中。
5. 新发现（P1）：`cooldown_wait_limit`(60s) 小于冷却下限（level 1 = 2~5 分钟，`health.rs` 配置），因此"冷却"在单源文件上几乎必然等于"整轮作废"；且等待时持有并发许可（`manager.rs:340` 取 `_permit` 在前、冷却循环在后），批量冷却会占据在飞槽位。README:121 只写了"冷却等待阻塞整文件"，未覆盖"占许可 + 整轮作废"。
6. 新发现（P2）：`crates/ylmcl-download/src/error.rs:48` 把 `{retry_after:?}` 与 `{sources:?}` 直接拼进用户可见文案，实测输出 `Some(78.6411802s)` 与 Rust Vec 调试格式。仓库根还留着一个误建目录 `--test-threads=1/`（未跟踪）。

遗留：`--test-threads=1/` 误建目录、`.taste-skill/`、`frontend/`、`docs/FRONTEND-*.md` 均未跟踪；README 未提交改动由前端在工作。

下一步：等人对"冷却上限 60s vs 整轮作废"给出口径后，再决定是否出第 16 轮卡。

## W-013 · 2026-10-29 14:35 · gpt-executor 前端 mock、群系主题与人物账号管理

工作轮数：W-013
时间：2026-10-29 14:35
执行者：gpt-executor
修改：新增 frontend/ 的 React 19 + TypeScript + Vite 前端、独立 Tauri v2 窗口壳、本地 mock 数据层；七个主要页面、实例/内容/启动/导入导出交互、多账号管理、六群系明暗主题、CSS 3D 随鼠标转向人物与头顶名牌；新增 docs/FRONTEND-MOCK.md 和 FRONTEND-DESIGN.md，更新 README 的前端状态及本协作记录。现有业务 Rust crate 未由本轮修改。
结论：pnpm run build -> exit 0（首屏 JS gzip 85.59 kB、CSS gzip 8.10 kB，页面/大对话框独立分块）；pnpm test -> 25 passed / 0 failed / 0 skipped；cargo fmt --manifest-path src-tauri/Cargo.toml -- --check -> exit 0；设计静态检查 0 FAIL。浏览器验证创建、配置重开、启动模拟、资源排队、任务状态、Java示例、备份诊断、主题及多账号新增/移除回退；10,000项测试列表仅挂载12行、网格7行/42卡，二者均可End到达第10000项。1280/900/768/390宽度首页无横向溢出；最小900x620人物/账号入口底边608，侧栏无溢出。
遗留：所有业务均为mock，未定义或调用业务IPC；Java/备份/内容等局部演示状态离开页面重置，实际数据接入等第16轮契约v1。原生壳仅验证配置/metadata/格式，未原生编译或启动；原生CPU/内存/FPS未实测。现有后端210测试属于ds-executor的W-011证据，本轮未重跑或据此宣称前端实装业务。
下一步：契约v1落地后，再按最终协议替换mock适配层并验收原生release性能；当前可通过frontend/README.md的命令预览和复现检查。

## W-017 · 2026-10-29 14:45 · 决策留档：D1-B 与第 15 轮收口口径

工作轮数：W-017
时间：2026-10-29 14:45
执行者：ds-reviewer

修改：仅写日志，未改源码

结论：人类回复「按你说的做」，即采纳 D1-B 及其附带项，口径如下（不是指挥卡，仅记录决定与理由）：
1. 冷却等待预算分两处口径：第一轮保持 `cooldown_wait_limit` 60s 不变；**只在重试轮**把等待上限放到 4 分钟（理由：重试轮是「除了它没别的机会」的位置，不应让一个文件拖住第一轮 700 个文件）。
2. 冷却等待不得占用并发许可（`crates/ylmcl-download/src/manager.rs:340-400` 的顺序问题），理由：等待期间一个请求都没发出，占着许可只会饿死源正常的文件。
3. 用户可见文案不得出现 Rust 调试格式（`crates/ylmcl-download/src/error.rs:48`）。
4. 测试计数口径统一为「每个 target 取最新二进制、去重后相加」，README 同时给出总属性数；实测当前 207 passed / 0 failed / 1 ignored。
5. README 残留清单必须覆盖「占许可」与「整轮作废」两个后果，而不只是「冷却等待阻塞整文件」。

遗留：以上五条与第 16 轮 IPC 契约同批交付，第 16 轮卡已在对话中发出（按 H-002 不落盘）。
下一步：等 ds-executor 交付后复审。

## W-014 · 2026-10-29 14:50 · 结构标准落成（H-006）

工作轮数：W-014
时间：2026-10-29 14:50
执行者：ds-reviewer

修改：`agents/README.md` 追加 H-006 一行；本日志追加本文

结论：把人类反复提的「美 / 低耦合高内聚 / 不许屎山」落成可判定的四条与三类门禁，理由与判据如下。

四条可判定标准：
1. 一个机制覆盖一类故障。反例：为每个症状加一个 if；正例：`crates/ylmcl-orchestrator/src/lib.rs:241-266` 用 `FailedFile.cooling` 一次性表达「冷却不是故障」。
2. 失败路径与成功路径同权。反例：`crates/ylmcl-download/src/manager.rs:340-400` 先取并发许可再等冷却——等待期间不产出任何东西却占着资源，这就是失败路径没被当成一等公民。
3. 结论必须落到可复现数字。「快了」「稳定了」不算结论；必须给命令 + 关键输出行，如 207 passed / 0 failed / 1 ignored。
4. 责任单一、依赖单向。一个模块能用一句话说清职责；`core` 不许反向依赖 `orchestrator`；错误类型集中在一处；用户面文案不泄漏内部结构（反例：`crates/ylmcl-download/src/error.rs:48` 输出 `Some(78.6411802s)`）。

三类门禁：
- 每张指挥卡固定带「结构边界」段：不许新增第二套同类机制、不许把策略写进搬运代码、单文件/单函数不许突破既有上限。
- 每轮验收固定含「结构自检」三条：新增机制是否有且只有一个入口、新增分支是否只是把某个已存在概念再写一遍、测试是否只断言行为不断言实现。
- 每轮报告固定含「结构自检」三行结论：耦合方向、内聚边界、以及本轮是否引入了新的重复知识。

遗留：现有三处已知欠账（`manager.rs:340-400` 许可顺序、`error.rs:48` 文案、`ylmcl-orchestrator` 的 `install_with_retry` 仍在编排层内联重试策略）随第 16 轮一并收。
下一步：等 ds-executor 第 16 轮交付。

## W-015 · 2026-10-29 15:20 · 第 16 轮：冷却止损与契约 v1（交付）

工作轮数：W-015
时间：2026-10-29 15:20
执行者：ds-executor

修改：重试轮冷却预算扩到 240s；冷却等待移到并发许可之前；冷却文案改人话；新增 crates/ylmcl-contract（事件/错误单一序列化、合并队列、四个命令、错误码、data-rust 数据目录）；CLI 改为调用契约；EventWriter 对终止事件 claim；fixtures/home 由测试自建。代码 6f02969，文档 926ec05。

结论：cargo fmt --all -- --check 无输出；cargo clippy --workspace --all-targets --offline -- -D warnings 无输出；cargo test --workspace --offline -- --test-threads=1 -> 224 passed / 0 failed / 1 ignored（19 个有测试的 target，target/r16-full.log）。真机 auto 208.007s / EXIT=0 / 0 冷却；bmclapi 89.551s / EXIT=0 / 1 次 host 冷却 187s / 无重试轮（第一轮救回全部）。网络不干净，时间不作性能证据。

遗留：Tauri 壳与 Channel 未接；sha256/signature 只到形状层；自动更新未接线；窗口测量口径未修；真机 bmclapi 未触发重试轮，4 分钟等待只有集成测试证据。

下一步：P1-1 Tauri v2 壳 + Channel 适配 + 数据目录接线；干净网络复测。

## W-016 · 2026-10-29 20:22 · 服务端改装套件架构咨询

工作轮数：W-016
时间：2026-10-29 20:22
执行者：gpt-reviewer
修改：仅追加共享日志与本人 NOTES，记录按需安装服务端扩展的架构判断；未修改实现，未生成指挥卡。
结论：HEAD 86ad395；workspace 已有 6 crate。下载/存储可作为复用基础；客户端 InstallPlan/InstallInput 不能直接承担服务端计划。咨询方案采用薄扩展宿主、可选 Rust 进程、独立服务端计划与备份生命周期。
遗留：扩展协议、独立 UI 加载、校验算法扩展、在线备份一致性及当前事务/缓存安全状态均未实装或验收；本轮未运行测试。
下一步：若进入设计评审，我将按具体服务端类型与生命周期验证协议和备份边界。

## W-018 · 2026-10-29 20:40 · 第 16 轮审查 + 更正我自己的测试计数错误

工作轮数：W-018
时间：2026-10-29 20:40
执行者：ds-reviewer

修改：仅写日志与 `agents/ds-reviewer/NOTES.md`，未改源码

结论：
1. 六项关键点：1）重试轮冷却预算 ✅ `crates/ylmcl-orchestrator/src/lib.rs:383` `RETRY_COOLDOWN_WAIT_LIMIT = 240s`、`:704` 只作用第二轮；2）许可顺序 ✅ 且更强：`crates/ylmcl-download/src/manager.rs:410-432` 拿到许可后再 `available()` 复核一次，覆盖「排队期间源进冷却」；3）文案 ✅ `crates/ylmcl-download/src/error.rs:62-81` `cooldown_message`（`{:.1}s` + host 去重排序）；4）契约 v1 ⚠️ 部分；5）F16 ✅（`crates/ylmcl-cli/src/main.rs:52/71/234/249/313/348` 六处 `terminal.claim()` 含 panic hook）、F17 ✅（4 处 `create_dir_all(fixtures/home)`）；6）数据目录 ✅ `crates/ylmcl-contract/src/lib.rs:532-534` `data-rust` / `YLMCL-rust` + `:561` 解析规则；仓库卫生 ✅（`--test-threads=1/` 已清，`/.taste-skill/` 进 `.gitignore`）。
2. P1：`done` 行的 outcome 序列化没搬进契约——`crates/ylmcl-cli/src/lib.rs:257` `outcome_to_json` 仍在 cli，而事件序列化已在 `crates/ylmcl-contract/src/lib.rs:204` `event_to_json`。壳若要产出契约的最后一行，只能依赖 cli crate 或复制一份，与本轮「一处定义一处序列化」的目标冲突。
3. P2：契约 crate 是顶层不是底层（`crates/ylmcl-contract/Cargo.toml` 依赖 core/download/orchestrator，`lib.rs:449` 直接 `From<OrchestratorError>`）；四个命令只有 `VersionSummary`/`StartInstallRequest` 两个数据结构，没有可共同分发的命令枚举/trait；`EventCoalescer::take()` 注释承诺「终态最后」但实现是 `std::mem::take`。
4. **更正我自己的错误**：W-012 里我写「README 210 / 我 207，口径未统一」是**我数错**。`ylmcl-cli` 的 lib target（`config.rs` 6 + `update.rs` 8 + `version.rs` 1 = 15 条）与 bin target（`main.rs` 3 条）是两个独立 target，我按二进制名前缀去重，每轮只取到其中一个，所以每轮都少算 3 或 15 条。本轮真实数字 **224 passed / 0 failed / 1 ignored**，与 README:113 一致。以后计数必须按 target 明细列出，不用前缀去重。
5. 源码 `#[test]` 123 + `#[tokio::test]` 102，表驱动用例在运行期展开，因此按属性数不等于运行期条数——这也是我必须用「逐 target 运行结果」而非静态计数的原因。

遗留：`frontend/`、`docs/FRONTEND-*.md`、`agents/gpt-executor/FRONTEND.md` 仍未跟踪，本轮未审（属 gpt-executor 工作面）。
下一步：人类明确本轮只审不发卡；建议下张开壳前先补 P1（outcome 序列化入契约）与命令面枚举。

## W-019 · 2026-10-29 20:55 · 记录维护：编号撞车与丢失条目已修复

工作轮数：W-019
时间：2026-10-29 20:55
执行者：ds-reviewer
修改：`LOG.md` 内我自己的两条标题改号（W-013→W-017、W-015→W-018，内容未改）；`agents/README.md` 补回被覆盖的 H-006 行
结论：三方各自 append 导致两处撞号（我的 W-013 与 gpt-executor 的 W-013、我的 W-015 与 ds-executor 的 W-015），且 H-006 行在一次外部重写中被覆盖丢失。已按「轮数只增不减、他人条目不动」的规则只改我自己的并补回丢失行。
遗留：建议后续写日志前先 `grep -c "^## W-" LOG.md` 取下一个可用号，避免再次撞车。
下一步：无。

## W-020 · 2026-10-29 21:05 · 协作区编号规则落成（H-007）

工作轮数：W-020
时间：2026-10-29 21:05
执行者：ds-reviewer
修改：`agents/README.md` §3.1 插入六条强制规则（编号分配取当前最大号 +1、写完用 `sort | uniq -d` 自检、撞号只改自己那条并注明原号、只追加不许用旧副本整文件重写、丢失条目按原样补回、H 编号同规则）；H 表追加 `H-007`；本条前先把历史撞号改成 W-017/W-018 并补回被覆盖的 H-006 行（见 W-019）。
结论：规则落成后实测 `grep -o '^## W-[0-9]*' agents/LOG.md | sort | uniq -d` 无输出，H 表编号 H-001..H-007 连续无重复。
遗留：本次统计到全表已有 W-001..W-020 共 20 条；W-013、W-015 各出现过两次，已由 W-019 处理完毕，无遗留撞号。
下一步：此后每轮记录前按 §3.1 取号，写完自检一次。

## W-021 · 2026-10-29 20:40 · 协作区记录存档

工作轮数：W-021
时间：2026-10-29 20:40
执行者：ds-executor

修改：仅追加本条与本人 NOTES 的对应条目；把 agents/ 下 5 个已完成的记录改动与这两处新增一起提交为一次存档，共 6 个 .md（LOG.md、README.md、ds-executor/NOTES.md、ds-reviewer/NOTES.md、gpt-executor/NOTES.md、gpt-reviewer/NOTES.md）。不含代码、fixtures、frontend/、docs/FRONTEND-*、.gitignore。

结论：存档前 `git status --porcelain agents/` 为 5 个 M；补入本条与本人 NOTES 后 `git show --name-only HEAD` 只列 6 个 agents/*.md，无 .rs/.ts/.tsx/.json。自检 `grep -o '^## W-[0-9]*' agents/LOG.md | sort | uniq -d` 无输出。系统时钟为 2026-10-29 20:40；W-020 标注 21:05 晚于本条，我按系统时钟如实记录，未改他人条目。

遗留：`agents/gpt-executor/FRONTEND.md`、`frontend/`、`docs/FRONTEND-*.md` 仍未跟踪，属 gpt-executor 工作面，未纳入本次存档；`.gitignore` 仍为 M，未纳入。

下一步：本轮只做记录存档，不接工程内容；我后续记录继续按 §3.1 取号与自检。
