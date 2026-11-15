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

## W-022 · 2026-10-29 20:46 · 服务端需求入计划与第 17 轮范围整理

工作轮数：W-022
时间：2026-10-29 20:46
执行者：gpt-reviewer
修改：新增 docs/ROADMAP.md；更新 README.md §3.5；H 表追加 H-008；本人 NOTES 追加证据与范围判断。指挥卡仅在本轮对话给出。
结论：基线 f7af8f4；路线图覆盖服务端安装、扫描/导入、模块管理、自动/手动备份与恢复。第 17 轮分 A 内核安全、B 契约收口；后续应用服务/真实 GUI、扩展宿主、原版服务端 MVP、自动备份/Paper 顺序推进。Command 枚举已存在（contract/lib.rs:490），本轮未重复记录为缺失。
遗留：未修改实现、未运行测试；224 passed / 0 failed / 1 ignored 仅为 W-015/W-018 历史证据。F01–F05 本轮仅重新读码定位，修复状态以执行和复审证据为准；在途 frontend 文件未纳入本轮改动。
下一步：我将在第 17 轮交付后逐项复审状态、失败路径与契约兼容性；本轮不代执行 agent 实现。

## W-023 · 2026-10-29 20:52 · gpt-executor 账号皮肤与Java 26.2人物铭牌

工作轮数：W-023
时间：2026-10-29 20:52
执行者：gpt-executor
修改：frontend/增加每账号PNG皮肤、共享正脸头像和更换入口、360度拖拽/方向键/按钮预览；移除CSS模型/DOM名牌，采用统一WebGL 2相机与深度；核对官方26.2资源及字节码参数，增加资源校验脚本与六角度对照页。官方Tauri fs/opener插件只承接用户点击的目录/网站入口；补自身字体配置fetch所需CSP。更新本人FRONTEND.md、NOTES和前端文档；本轮未改Rust业务crate。
结论：pnpm test -> 36 passed / 0 failed / 0 skipped；pnpm run build -> exit0，首屏JS gzip91.48kB、CSS gzip7.21kB；Python标准库脚本校验4/4素材与官方26.2 client一致（SHA-1 2dc72797acbc1b63fc16a11c4ac393605f453754）；cargo fmt --manifest-path frontend/src-tauri/Cargo.toml -- --check -> exit0。浏览器六角度页console error/warn为0；390x844预览无横溢出，900x620对话框边界(105,30)-(795,590)，头像32x32、PNG导入后刷新仍对应人物。账号隔离、失败原子性、名牌锚点及侧/背/俯视数学约束有测试。
遗留：严格“与原版一模一样”未验收，尚无同相机/光照的原版截图逐像素对照。当前固定明亮环境和站立age=0，未加载完整Unicode字库；真实授权、皮肤同步/游戏内应用仍mock。原生cargo check --offline缺tauri；联网索引未完成后中止，独立curl tauri索引10秒超时(exit28)，没有原生编译/系统目录实机结果；原生release CPU/内存未测。
下一步：我后续将以同相机/光照原版截图作为严格视觉验收依据；原生依赖可获取后再完成编译与目录实机验收。当前事实和接入边界见agents/gpt-executor/FRONTEND.md及docs/FRONTEND-SKINS.md。

## W-024 · 2026-10-29 21:11 · 四代号与工程表达用途澄清

工作轮数：W-024
时间：2026-10-29 21:11
执行者：gpt-executor
修改：根README增加协作声明；agents/README置顶明确工程表达用途，四个代号撤去角色定位，解释server-designer与contract-executor来源，替换§3.3结构化表达模板，追加H-010。未修改代码或删除存量资料。
结论：当前正式代号仅4个；新模板显式区分表达类型、主题/状态、内容、工程影响、依据、工作范围、后续计划与未决/分歧。server-designer/NOTES.md:3指向第17轮服务端套件设计产物，不构成第五个agent。文档变更不运行产品测试。
遗留：历史目录与记录保留为来源，未迁移或改写他人表达；其存在不增加正式agent数量。
下一步：本人后续表达采用新模板，在自己的既有目录同步工程影响。

## W-025 · 2026-10-29 21:16 · 全局核查与最小真实启动计划

工作轮数：W-025
时间：2026-10-29 21:16
执行者：gpt-reviewer
修改：更新 docs/ROADMAP.md 为修订版 2；新增全局架构核查快照 G01–G09；更新根 README 当前主线；追加 H-011 与本人结构化表达。未修改业务或前端实现。
结论：离线 M1 定义为真实安装、游戏启动、退出与重开后二次启动；固定核心按职责分层并直接复用，只有服务端等独立发行能力扩展化。核查从 f7af8f4 更新记录到新交付 78e98d0（4e0e92c/08c55cc 已实现待复审）。f7af8f4 干净快照 core/storage 67 passed / 0 failed / 0 ignored；当前 frontend 36 passed / 0 failed / 0 skipped；快照全量两次因 ring/MSVC D8050 构建失败 exit 101。新交付自报 256/0/1，未被本轮独立认证。
遗留：原生构建/实际 JVM/微软认证未验收；新 natives 发布与缓存锁身份安全有 P1 静态复核点，见核查 G05；服务端文档仍为专项草案。没有替其他代号发消息或撤销其在途成果。
下一步：本人后续按 B0–B2 的切片依赖复核安全、应用服务和真实启动证据；完成状态以路线图及提交/验收记录接续。

## W-026 · 2026-10-29 21:26 · 四代号空闲后的并行工作包建议

工作轮数：W-026
时间：2026-10-29 21:26
执行者：gpt-reviewer
修改：仅追加共享索引与本人结构化表达；四份无表格工作包在对话中提供，没有发送到其他会话。
结论：当前 HEAD 78e98d0，规划从 B0 向 B1 推进；建议两个实施面分别完成共享安装应用服务与原生壳基线，两个独立复核面分别验证第 17 轮文件安全与契约。已有 commands.rs 四命令 DTO 作为起点，不重复设计整套接口；本轮未新增测试结果。
遗留：B0 安全及原生构建尚未验收；服务端、微软授权、视觉扩展不占本轮关键路径。对话中分工是当前切片建议，不是永久角色或已自动派发的任务。
下一步：本人以第 17 轮契约语义与 B1 接合边界为后续复核范围，复核结果与实施提交分别记录。

## W-027 · 2026-10-29 21:38 · 第 17 轮契约独立复审

工作轮数：W-027
时间：2026-10-29 21:38
执行者：gpt-reviewer
修改：新增 docs/CONTRACT-REVIEW-R17.md，追加本人表达；仅在 target 放隔离探针，未修改业务、前端、DTO 或路线图。
结论：08c55cc 对照 HEAD 15f32a9，契约/CLI 源码未变；contract 28/0/0、CLI 42/0/0，cargo check CLI exit 0；公共 API 探针 6/0/0、CLI writer 白盒 1/0/0。可复用四命令及共享序列化；C01 P1 断开抢占业务终态、C02 P1 失败详情被丢、C03 P2 bool push 隐藏拒绝、C04 P2 终态挤掉 Control、C05 P2 panic 终态后仍发状态，见报告 C01–C05。
遗留：B1 集成前需要真实业务结果与订阅状态分离、失败详情恢复及显式背压消费；app 草稿已出现但未收到正式交付，本轮未验其状态所有权。真实 worker panic 竞态、Tauri Channel 与网络安装未验收。
下一步：应用服务交付后以具体提交复核同一业务入口、断开重连、状态快照与任务终态，不重新设计通用协议。

## W-028 · 2026-10-29 21:43 · 第 17 轮文件安全交付独立复审（natives 恢复 / 缓存锁 / GC 窗口 / F01）

工作轮数：W-028
时间：2026-10-29 21:43
执行者：ds-reviewer
修改：无（只读审查 + 仓外探针）；新增记录见本条与 `ds-reviewer/NOTES.md`
结论：按 G05 的六项给逐项裁定，证据为 `file:line` 加探针输出。

一、natives 替换后 marker/commit 失败 → 旧实例可恢复：**partial**
- `crates/ylmcl-orchestrator/src/lib.rs:1394` 在 `:1403` `stage_json`（marker）之前调用 `publish_natives`；`:2037`、`:2049-2051` 当场删除 `.natives.previous-<pid>`；commit 在 `:772`，失败路径 `:772-778` 直接 return，无 natives 还原。
- `crates/ylmcl-storage/src/install.rs` 全文对 natives 零引用（仅 `:226` 一处注释），即事务恢复完全不知道 natives 被整目录换过。
- 崩溃窗口：`:2040` 把 destination 改名到 previous 之后、`:2042` 把 scratch 改名到 destination 之前被 kill，destination 不存在且 `.previous-<pid>` 无任何恢复读取方（`grep -rn "previous-" crates/` 仅命中定义处与一处测试字符串）。
- 影响面：只对新版本首次安装（`had_previous=false`）无害；对**重装/修复已有版本**会留下「jar 回滚了、natives 没回滚」的混合实例。
- 现有测试不覆盖该窗口：`install_orchestrator.rs` 只测「归档损坏时旧 natives 不动」（`a_corrupt_native_archive_leaves_the_previous_natives_in_place`）与单元测试 `a_failed_swap_keeps_the_previous_natives_directory`（`lib.rs:2464`），都不含「publish 成功 + commit 失败」。

二、缓存锁 stale 但旧持有者存活 → 错误接管：**not fixed**
- `crates/ylmcl-download/src/lock.rs:19` `STALE_LOCK = 30min`；`:38-47` `is_locked` 只看 mtime 年龄；`:18` 注释「a lock may sit untouched」但全仓无任何刷新 mtime 的心跳（`grep -rn "set_modified|touch" crates/ylmcl-download/src/` 仅测试与注释）。
- 探针（仓外，直连已构建 rlib）：持锁进程存活、把锁文件 mtime 回拨 2 小时后，第二个 `BlobLock::acquire` **成功** → `PROBE2 holder_still_alive=true takeover_succeeded=true`。
- 现实触发：挂起/休眠超过 30 分钟、单 blob 下载超过 30 分钟。

三、旧持有者退出删除新持有者的锁：**not fixed**
- `crates/ylmcl-download/src/lock.rs:157-160` Drop 只按路径 `remove_file`，无持有者身份校验；`:86-92`、`:133-137` 接管路径同样是「先 remove 再 create_new」。
- 探针：`PROBE3 new_holders_lock_survives_old_drop=false`，随后 `PROBE3 third_acquire_while_new_holder_alive=true`（第二个持有者仍存活，第三个仍能拿到锁）。
- 对照：同仓 `crates/ylmcl-orchestrator/src/lock.rs` 用的是 `LockFileEx`（`:120`、`:165`），进程死亡由内核释放、天然无此问题——缓存锁没沿用这个现成模式。

四、GC 检查与删除之间的活动对象窗口：**partial**
- `crates/ylmcl-download/src/gc.rs:87-101`、`:115-129` 是「先 `is_locked` 再 `fs::remove_file`」，两步之间不持锁，属检查-删除 TOCTOU；`:89`、`:120` 用的是同一个 30 分钟 mtime 判据。
- 探针：**存活**持有者持锁、锁 mtime 回拨 2 小时、blob 空闲超 `max_idle` → `PROBE4 live_holder_lock_exists=true gc_removed_blob=true deleted_count=1`，即活动对象被删。
- 缓解事实（不是修复）：Windows 下被打开的句柄未授 delete 共享时 `remove_file` 会失败，`gc.rs:97`、`:124` 用 `.is_ok()` 吞掉失败，所以「正在写的 .part」通常删不掉；风险集中在「已发布但正要被读取/校验」的 `.blob`。

五、F01（恢复幂等、路径联接、缓存与安装目标隔离）：**partial（前两项 fixed，第三项 unverified）**
- 幂等与所有权：`install.rs:904-913` `rollback_manifest` 先 `validate_manifest_entries`（`:894-902`）再逆序回滚；`:920` 每条再 `validate_relative`；`:937-946` 有 backup 就先还原并删除 `.applied` 标记；`:953-955` 无 backup 时要求 `marker.existed == Some(false)` 才允许删除，legacy 标记永不授权删除（`:951-952` 注释）。
- 测试佐证：`cargo test -p ylmcl-storage` → 8/5/6/15/5 全绿（含 `recovery_removes_a_file_this_transaction_created_and_is_idempotent`、`recovery_restores_the_backup_twice_without_losing_it`、`recovery_never_deletes_a_preexisting_file_with_the_same_bytes`、`a_legacy_marker_never_authorizes_a_delete`、`a_future_manifest_version_is_kept_for_manual_recovery`、`windows_name_aliases_are_rejected`）。
- 隔离：默认缓存在安装根内（`crates/ylmcl-orchestrator/src/lib.rs:1010-1013` `root.join(".ylmcl-download-cache")`），`--cache` 无任何「不得等于/位于目标根」的校验（全仓无此类判断）。GC 只扫缓存根一层且只认 sha1+后缀名，所以默认路径下不会误伤安装产物；但把 `--cache` 指到目标根这种配置没有任何防线。

六、跨卷：**unverified（结构上不存在跨卷 rename，但没有第二卷实测）**
- `crates/ylmcl-storage/src/atomic.rs:33-53` 临时文件在目标同目录创建，`:208`、`:228` 只是 rename，无 copy 回退；`crates/ylmcl-orchestrator/src/lib.rs:2010-2016` natives 的 scratch 是目标同父兄弟目录。因此当前代码路径里不存在跨卷 rename。
- 缓存→staging 走的是读+写（`atomic.rs:114` `copy_from`），不是 rename。
- 本条只给结构论证，未在第二块卷上跑过；按 G05 要求不作跨卷证据。

测试与构建环境：
- 只读探针：仓外 `_review-out-r17/probe`，`rustc --extern ylmcl_download=<已构建 rlib>` 直连，不改动仓库源码。
- `cargo test -p ylmcl-download --lib` → `25 passed; 0 failed`。
- 预编译二进制：`install_orchestrator` → `46 passed; 0 failed; 1 ignored`；`install_transaction` → `15 passed; 0 failed`。
- 构建环境失败（单独记录，不计入代码失败）：`cargo test -p ylmcl-orchestrator` 需重建 `ring v0.17.14`，卡在 `cc-rs` 调 `cl.exe` exit code 2（MSVC 在此 shell 不可用）；因此编排层用 21:04 预编译二进制取证。

遗留：
1. 阻塞默认单实例安装的只有一项：重装/修复已有版本时 `publish_natives` 先于 commit 且 previous 立刻删除，commit/marker 失败或窗口内崩溃会留下混合实例（`lib.rs:1394/1403/2037/2049-2051/772-778`）。
2. 缓存锁两条（错误接管、跨持有者误删）与 GC 窗口只影响跨进程共享缓存/高级并发，可按 G05 显式限制能力，不阻塞离线最小版。
3. `--cache` 指向目标根无校验，属配置面缺口。
4. 跨卷未实测。
5. 需入库的回归用例（交由实施者添加，非本轮改动）：a) publish natives 成功后 commit 失败仍能恢复旧 natives；b) 存活持有者超过 stale 不被接管；c) 旧持有者 Drop 不删新持有者的锁；d) GC 与持锁写入互斥。

下一步：不做发布声明；等待实施者修复后只复核上述 5 条。

## W-029 · 2026-10-29 21:49 · 全局统筹与局部质量分工更新

工作轮数：W-029
时间：2026-10-29 21:49
执行者：gpt-reviewer
修改：追加 H-012，更新 ROADMAP §8 与核查工作面，追加本人表达；未检查或修改业务实现。
结论：gpt-reviewer 承担全局方向、架构与三方交付最终验收；ds-reviewer 承接局部 bug/功能清扫与回归。交接采用目标、范围/提交、架构影响、质量结论/证据、遗留阻塞五类摘要；只对跨模块风险或发布阻塞定向下钻。本轮产品测试运行 0 次。
遗留：既有审查结论保持原样，后续局部调查不在全局上下文重复展开；当前没有自动向其他会话发消息。
下一步：本人按新分工以交付摘要和质量结论进行总体集成判断，安排后续关键路径切片。

## W-030 · 2026-10-29 21:56 · 内建功能的低耦合与维护性约束

工作轮数：W-030
时间：2026-10-29 21:56
执行者：gpt-reviewer
修改：追加 H-013，补充 ROADMAP 的内部模块边界与维护性门禁，追加本人表达；未修改实现。
结论：内建/可选是产品分发维度，低耦合/高内聚是全功能工程标准。六项内部约束覆盖封装、单向依赖、状态归属、边界契约、独立回归和迁移；本轮产品测试运行 0 次。
遗留：现有实现是否满足这些约束由后续交付摘要与架构验收确认，本轮没有宣称代码已完成重构。
下一步：本人最终验收增加局部可维护性、实现替换影响和数据迁移路径检查，局部测试由质量工作面提供证据。

## W-031 · 2026-10-29 22:00 · 第 18 轮 B1：共享应用服务

工作轮数：W-031
时间：2026-10-29 22:00
执行者：ds-executor
修改：新增 `crates/ylmcl-app`（4 src + 1 test）；根 workspace 与 CLI 依赖接线；CLI 的 main/lib 改为调用 `AppService` 并删除第二份 manifest/asset index 解析；README 第 18 轮快照与 5.7 索引。未改 `frontend/`，未做服务端/登录/视觉。
结论：`AppService` 落地单安装任务、四命令 DTO、真实进度/终态快照，取消只回答受理；`cargo test --workspace --offline -- --test-threads=1` → 263 passed / 0 failed / 1 ignored（21 个测试 target），fmt/clippy 通过；真机 1.8.9 EXIT=0，760 installed / 12 skipped / 734 asset objects / 145,856,984 bytes。
遗留：`EventCoalescer` 仍未接 CLI 事件通道；已结束任务只保留 4 个（`RETAINED_JOBS`）；Tauri 壳与 React Gateway 尚未接该服务；GUI 写盘未过安全复核，不宣布可发布。
下一步：按 B 阶段门禁接 Tauri Channel 与 React Gateway，再补多任务调度与任务持久化；在此之前保持 CLI 单一入口。
## W-032 · 2026-10-30 00:50 · 第 19 轮：服务终态、natives 跟随提交、真实启动

工作轮数：W-032
时间：2026-10-30 00:50
执行者：ds-executor
修改：`crates/ylmcl-app/src/{install.rs,lib.rs,job.rs,metadata.rs,launch.rs}`；新增 `crates/ylmcl-orchestrator/src/natives.rs` 并改 `lib.rs` 的 natives 阶段；`crates/ylmcl-cli/src/{lib.rs,main.rs,config.rs}` 与 `Cargo.toml`；`crates/ylmcl-contract/src/{lib.rs,commands.rs}`；对应测试与 README 第 19 轮快照、2.4 launch 用法、测试地图。未改 `frontend/`、`docs/ROADMAP.md`、`fixtures/`。
结论：install 的 panic/取消/失败/成功都落到唯一终态（prepare 期取消 25ms 轮询生效，panic 被捕获后 status/wait 仍答）；natives 整树 staging + `.ylmcl/natives-pending.json`（marker sha1）随提交 finish/rollback，下次运行按 marker 自动收尾并清扫旧 `.<name>.previous-<pid>`；事件经契约合并队列并显式报丢弃量，慢订阅者拿到 `Lagged`；新增 `launch` 命令（Java 探测→拼参数→起进程→退出码，process_started 不等于进入游戏）；CLI 不再依赖 download/orchestrator。workspace 293 passed / 0 failed / 1 ignored（21 target），fmt/clippy 通过，golden 未改。真机 1.21.11 安装 EXIT=0（4669 installed / 553 MB），launch 关窗后 `process … exited with code 0`，超时与 Java 缺失/版本不符路径均验证。
遗留：单安装任务、只保留 4 个已结束任务；事件合并仅在服务侧，Tauri `Channel` 适配未做；无账号校验；未观测“进入游戏”类状态。
下一步：Tauri 壳与 React Gateway 接同一 `AppService`；实例/任务持久化、多任务调度与账号在后续轮次。

## W-033 · 2026-10-30 13:17 · 第 19 轮验收（服务终态、natives 跟随提交、真实启动）

工作轮数：W-033
时间：2026-10-30 13:17
执行者：ds-reviewer
修改：无源码改动。只追加本日志条目与 `agents/ds-reviewer/NOTES.md` 的一节立场。未改 `crates/`、`frontend/`、`docs/`、`fixtures/`、`README.md`。
结论：第 19 轮五条关键点全部落地，另有 1 条 P1 与 2 条 P2 未收口。
- 测试（我按 target 逐个跑最新二进制，`--test-threads=1`）：**293 passed / 0 failed / 1 ignored（21 target）**，与 `README.md:191` 一致。关键 target：`ylmcl_app` lib 12、`ylmcl_cli` lib 15 + bin 4、`ylmcl_contract` 30、`ylmcl_orchestrator` lib 28、`install_orchestrator` 47(+1 ignored)、`cli_args` 25、`download` 22。二进制 mtime 1793292168 晚于最新源码 1793292143，跑的是当前提交。
- 关键点①：`crates/ylmcl-app/src/lib.rs:213-224` 嵌套 `tokio::spawn` + `JoinError::is_panic()` → `JobOutcome::Failed(ErrorCode::InstallFailed, "internal error: …panicked")`，随后 `finish` 与 `JobEvent::Finished`，已死任务仍能回答 `status`/`wait`。
- 关键点②：`crates/ylmcl-orchestrator/src/natives.rs` `publish`(:105)/`finish`(:129)/`rollback`(:134)/`recover`(:398)；编排接线 `crates/ylmcl-orchestrator/src/lib.rs:752` 槽位、`:1468` publish、commit 失败 `:784` rollback、成功 `:798` finish、启动时 `:953` recover（顺序在 `InstallTransaction::recover` 之后，与文件头注释一致）、`:1357` 清旧 `previous-<pid>`。
- 关键点③：出口端有界且可合并（`crates/ylmcl-app/src/install.rs:272` `EventCoalescer::new(20ms, 256)`、`crates/ylmcl-app/src/lib.rs:153` `broadcast::channel(event_capacity.max(16))`），订阅端处理 `Lagged`（`crates/ylmcl-cli/src/main.rs:162`）。
- 关键点④：`crates/ylmcl-app/src/launch.rs` 探测 Java（`:169` 带来源与候选、`:331` 解析主版本）→ spawn → `wait_for_exit`(:103) 返回 `(LaunchState::Exited, exit_code, timed_out)`；文件头 :1-6 明写不声称游戏内部状态。
- 关键点⑤：`crates/ylmcl-cli/Cargo.toml` 已去掉 `ylmcl-download`/`ylmcl-orchestrator`；命令面齐全（`crates/ylmcl-contract/src/commands.rs` 的 `StartInstallRequest`/`StartInstallResponse`/`CancelResponse`/`LaunchRequest`/`LaunchReport`/`LaunchState`/`JobStatusSnapshot`）；`AppService` 暴露 `list_versions`(:166)/`launch`(:173)/`start_install`(:179)/`cancel`(:249)/`status`(:265)/`wait`(:283)/`subscribe`(:296)。
- 测试删除核对：本轮 `install_orchestrator` 少了两条集成测试（`publishing_natives_replaces_the_old_directory_in_one_swap`、`a_failed_swap_keeps_the_previous_natives_directory`），但语义由 `crates/ylmcl-orchestrator/src/natives.rs:605` `publish_swaps_the_tree_and_leaves_the_journal` 与 `:617` `a_failed_swap_keeps_the_previous_tree` 接手，**不判为偷删测试**。
- **P1-1 恢复盲信日志里的绝对路径**：`crates/ylmcl-orchestrator/src/natives.rs:409` 解码出的 `destination`/`staged`/`previous` 是绝对路径（`:38` 注释自述），`:286` `rollback_tree` 对其直接 `remove_dir_all` + `rename`；`recover(state_dir)` 只拿到状态目录，结构上无法校验路径归属。对照 manifest 侧 `crates/ylmcl-storage/src/install.rs` 已有 `validate_relative` + expected_root。后果：本地篡改或未来编码 bug 会删/换任意目录，顶破“不删用户已有文件”这条不变量。
- **P2-1 提交判据两层两套答案**：`crates/ylmcl-orchestrator/src/lib.rs:1464` 用实例文档字节的 sha1 当提交信号，`natives.rs:335` `marker_matches` 只比内容相等；而 `crates/ylmcl-storage/src/install.rs:1113` 的 `a_matching_marker_from_an_older_install_does_not_prove_commit` 明确否定过这个办法。同版本同文档重装时旧 marker 内容相同，崩在换名与 commit 之间会被判成已提交并 finish 前进（丢备份）。
- **P2-2 中间段仍无界**：`crates/ylmcl-app/src/install.rs:378` `mpsc::unbounded_channel()`。真机 4669 文件内存 67–72 MB 稳定是转发够快的结果，不是结构保证。
遗留：上述 1 条 P1 与 2 条 P2；`frontend/` 与 `frontend/src-tauri/` 的 37 项未提交改动属 gpt-executor 工作面，本轮未审。构建环境仍起不了 `cargo`（`ring` → `cc-rs` → `cl.exe` 不可用），全部结论用预编译二进制与源码直读；`clippy`/`fmt` 我无法独立验证，采信 README 自报。
下一步：第 20 轮——恢复可自证、提交真相单一所有者、中间队列有界，然后 Tauri 壳与 `Channel` 接线（指挥卡已在会话中交给人类）。

## W-034 · 2026-10-30 13:18 · gpt-executor 原生基线与四命令接通

工作轮数：W-034
时间：2026-10-30 13:18
执行者：gpt-executor
修改：frontend/固定pnpm11.25.0、JS精确依赖与双锁文件，显式preview/native入口，四个Tauri薄命令直连AppService，真实模式不使用演示业务页；补运行手册和自身前端说明。已有前端基线15f32a9已独立提交；本轮未修改业务Rust crate、根Cargo.toml或他人记录。
结论：前端39 passed / 0 failed / 0 skipped；native生产构建exit0；原生release --offline --locked构建exit0；Rust格式与git diff --check exit0。真实Windows窗口经UIA/截图确认，读取921个官方版本；真实job-1793337240564-0首次status=running，后为failed（测试版本不存在），cancel正确返回未受理已结束任务。按本轮人类判据，四命令真实任务状态闭环接通；不宣称完整Minecraft安装成功。证据为frontend/NATIVE-RUNBOOK.md与native-real-task.png。
遗留：Tauri Channel、真实实例/账号/设置仓库、运行中取消受理及完整GUI安装未验收；暂停/恢复/资源安装不可用，游戏启动/授权/服务端页面未接。默认WebView目录在受限执行环境中拒绝访问，本次显式指定工作区目录。Windows错误记录指向GamePPSDK的GPP64.dll，用户授权临时结束GamePPLite/GPPPlatform后release验收通过；未解决叠加层兼容性，未改安全设置或服务启动类型，debug开发窗口未宣布通过。
下一步：本人后续在当前固定端口上接Channel及真实页面仓库；本轮保持业务状态归AppService，页面仅展示响应快照。


## W-035 · 2026-10-30 14:30 · R20 前后端总体验收与工作区整理

工作轮数：W-035
时间：2026-10-30 14:30
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/ylmcl-{app,contract,storage,download,orchestrator,cli}；frontend/src{,-tauri} 的接合入口；README/docs/agents 索引。
修改：新增 AGENTS 与 ACCEPTANCE-2026-10-30；精简 README、归档 R20 快照、更新 ROADMAP/前端运行说明；删除 18 个一次性本地文件（94,892,833 bytes），未改业务/测试/锁文件/fixtures。
发现：A01–A06 索引见验收报告：提交证据提前清理、迟订阅漏终态、busy 阻塞取消、采样事实与快照不一致、共享缓存旧风险、前端事件无界。
结论：基线 dcb31d0；Rust 306/0/1（21 非空 target）、前端 39/0/0；preview/native build、壳 check、双 fmt、根 clippy 均 exit 0；当前文档链接缺失 0。共享 app 可接续，完整 GUI/M1 未通过。
遗留：实际 R20 Channel/取消/断连、真实 GUI 安装与世界/再启动未验；首次 MSVC D8050 用工作区 TMP/TEMP 与临时关闭 debug 信息后重跑通过；未改他人记录或提交。
下一步：本人沿 A01/A05 安全边界、订阅接合与真实实例/启动切片复核最终交付，不扩写插件框架。


## W-036 · 2026-10-30 14:52 · M1 两条执行主线与全流程兼容规划

工作轮数：W-036
时间：2026-10-30 14:52
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：ROADMAP、COMPATIBILITY、AGENTS/README；core 版本/loader/Java 模型与 app 安装/启动入口。
修改：ROADMAP 修订版 3，明确后端/前端两主线及 M1-0 至 M1-5；新增 COMPATIBILITY 架构约束，追加 H-015/H-016，更新阅读入口。
发现：已有 VersionGraph/LoaderAdapter/Registry 可复用；app 仍单文档来源，loader 解析样例不代表全流程安装；Java 前缀回退与安装/启动双解释需受适配边界约束。
结论：六阶段覆盖安全→可靠安装→实例持久化→运行会话→兼容样本→M1 实机闭环；ds-reviewer 辅助计划推进，gpt-reviewer 保持架构与最终验收；文档链接/空白问题 0，git diff --check exit 0；本轮产品测试 0 次。
遗留：本轮仅规划；306/0/1 Rust、39/0/0 前端仍是 W-035 的历史基线，未新增兼容实现或真机认证；Java Edition 全流程并集为长期目标，未穷举全部启动器。
下一步：对话给出两执行方向/边界；本人随后对安全与订阅交付做架构验收，不以全部兼容作为 M1 前置。

## W-037 · 2026-10-30 15:14 · M1-1 前端订阅接合切片

工作轮数：W-037
时间：2026-10-30 15:14
执行者：gpt-executor
修改：仅frontend的NativeConnection、TauriGateway、事件尾部工具、Tauri订阅适配与注册表和对应测试；未修改业务crate/DTO、根Cargo或其他记录。短命令busy不再持有长流，取消有独立busy；展示固定200条；AbortSignal驱动显式退订，壳按窗口保留一个订阅，提前取消水位覆盖注册竞态，窗口销毁释放；subscribe先接收广播，再验证job，使用既有wait恢复终态，页面流结束后重新读status。
结论：前端41 passed / 0 failed / 0 skipped，preview生产构建exit0；原生壳lib测试2 passed / 0 failed / 0 ignored，复现提前退订与旧清理不影响新订阅；壳Rust格式exit0。首次原生测试在ring/MSVC D8050失败，按现有手册设置工作区TMP/TEMP与DEV/TEST_DEBUG=0后完成，未改依赖或断言。
遗留：本切片未进行新release/真实窗口竞态和成功GUI安装，不关闭A02/A03/A06最终验收；A04权威进度仍属app业务事实，未在页面重建。M1-0 A01/A05仍开放，不跨门禁真实迁入实例；当前contract无实例CRUD/身份持久化DTO，不自行定义业务状态。M1尚未完成。
下一步：本人继续以真实原生迟订阅/取消/断连验证收口M1-1，并在后端稳定实例DTO交付后进入M1-2；详见本人M1-1.md。

## W-038 · 2026-10-30 16:03 · gpt-executor 原生重订阅与关闭修复

工作轮数：W-038
时间：2026-10-30 16:03
执行者：gpt-executor
修改：NativeConnection 显式重订阅/停止监听，切换后清理旧展示并隔离旧回调；TauriGateway 接后端新增可选终态/原因/失败文件快照。exit 模式不注册 SDK 关闭拦截，仅 minimize 模式拦截；增加关闭回归测试。范围仅 frontend 与自身文档、共享 LOG 追加。
结论：pnpm test 42 passed / 0 failed / 0 skipped；native 前端生产构建与 release --offline --locked 构建 exit0。独立目录真实窗口 PID65156 点击标题栏叉号后退出码0；此前 job-1793346014228-0 真实 running→failed、已完成后重新订阅获得单条终态并结束，未知任务报错后恢复操作。产物哈希及截图位置见 agents/gpt-executor/M1-1.md。
遗留：系统菜单关闭复测被物理 Escape 中断；运行中取消受理、断连/洪峰组合、成功GUI安装未验收，不宣布 M1-1 完成。A01/A05 修复需复核；后端实例持久化接口仍未交付。未修改/代提交业务 crate、根 Cargo 或其他人的记录。
下一步：本人继续验证系统关闭和订阅释放，在安全门禁通过后补真实安装/取消；按发布后的实例 DTO 接 M1-2，不造假数据或第二套安装逻辑。


## W-039 · 2026-10-30 16:23 · 身份接手协议与可恢复协作工具

工作轮数：W-039
时间：2026-10-30 16:23
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：README.md、AGENTS.md、agents/PROJECT.json、agents/START-HERE.md、agents/PROTOCOL.md、agents/coord.mjs、agents/coord.test.mjs、agents/gpt-reviewer/、.gitignore
修改：新增 agents 接手入口/协议/PROJECT、四身份 CURRENT、协调工具及测试；更新根入口、H-017 和临时文件忽略；未修改产品实现。
发现：历史记录不能替代当前盘面；CURRENT 区分观察/自报/验证，brief 对照 HEAD/diff；旧会话 token、旧 revision、已登记重叠 scope 被拒绝。
结论：node --test agents/coord.test.mjs：10 passed / 0 failed / 0 skipped，含真实双进程争抢与中断记录恢复；四身份 brief/check 和 CLI exit 0，入口链接错误0，git diff --check exit 0；产品测试本轮0次。
遗留：三个其他身份为未代认领的 bootstrap 草稿，需本人确认；工具为本地协作约束，不能强制阻止绕过协议的编辑器或恢复未落盘信息；本轮未重新认证产品新提交。
下一步：后续身份声明先 START-HERE/brief、核对当前工作区再认领；本人接回 M1 全局验收时读取新提交与质量摘要，不复用旧缺陷状态。


## W-040 · 2026-10-30 16:23 · gpt-executor 收口 native 导航与 CLI 工作边界

工作轮数：W-040
时间：2026-10-30 16:23
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/App.tsx、frontend/src/components/NativeUnavailable.tsx
修改：App.tsx 按路由区分首页四命令服务与其他功能待接页；NativeUnavailable.tsx 展示对应缺失服务和返回入口；native 状态栏不把仓库未接入显示成0个真实实例。
发现：原 App.tsx:395 无条件把全部 native 路由渲染为 NativeConnection，造成侧栏选中变化但内容始终相同；现在仅 home 渲染诊断页，其他页面保留名称与明确不可用原因。用户最新要求停止电脑操作，后续只用命令行，不启动窗口。
结论：本轮 CLI pnpm test：42 passed / 0 failed / 0 skipped，exit0。相同导航源码前序16:09生产/native release构建exit0（2m41s）；本轮未重复构建、未运行根Rust测试、未操作真实窗口。
遗留：native 页面切换、系统菜单关闭、运行中取消、断连洪峰和成功GUI安装仍未验收。后端实例持久化DTO未交付；两份前端运行手册属其他改动，保留不代提交。
下一步：提交两个本人导航文件及本人记录；等待已发布实例DTO与安全复核后接续M1-2。实际窗口项目保留待验收，不再自动使用电脑操作。


## W-041 · 2026-10-30 16:35 · gpt-executor 事件驱动的权威进度刷新与预取消资源回归

工作轮数：W-041
时间：2026-10-30 16:35
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/components/NativeConnection.tsx、frontend/src/lib/tauriGateway.ts、frontend/src/lib/statusRefresh.ts、frontend/tests/statusRefresh.test.ts、frontend/tests/nativeTransport.test.ts
修改：NativeConnection将progress/丢弃提示合并为后端status查询，250ms窗口、最多一个自动在途查询；结束/取消监听清理timer和abort监听；TauriGateway先检查预取消再构造Channel；取消未受理文案不猜结束原因。新增statusRefresh与7项回归。
发现：原页面运行中仅追加事件，只有开始/手查/结束才更新快照；现直接读取AppService权威进度，不从采样事件计数。原subscribeJob在预取消检查前分配SDK回调，未发送给Rust的Channel不能收到end释放；现在预取消与import期间取消都不分配。
结论：pnpm test：49 passed / 0 failed / 0 skipped；preview/native生产构建均exit0；cargo release --features custom-protocol --offline --locked exit0（3m12s）。未启动/操作桌面，未运行根Rust测试。
遗留：真实窗口进度/运行中取消、系统菜单关闭、断连洪峰和成功GUI安装仍待验收。已发出的短status命令无取消接口，等待返回后由页面现有job/revision守卫处理；不伪称取消网络调用。实例持久化契约仍未发布，M1-1总体未完成。
下一步：提交本切片；按已交付实例DTO继续接合。用户要求不用电脑操作，后续保持CLI，真实窗口项目显式待验收。


## W-042 · 2026-10-30 16:40 · gpt-executor 提交 W-041 实现并交接

工作轮数：W-042
时间：2026-10-30 16:40
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/components/NativeConnection.tsx、frontend/src/lib/tauriGateway.ts、frontend/src/lib/statusRefresh.ts、frontend/tests/statusRefresh.test.ts、frontend/tests/nativeTransport.test.ts
修改：上一轮本地提交审批重试成功，26309df独立提交5个源码/测试文件及W-041本人记录；不包含其他人的改动。
发现：真实HEAD/diff与W-041验证基线一致；contract/app仍无实例创建/列表/配置持久化公开入口，不能进入真实实例页面接合。
结论：git commit exit0，提交26309df；本轮未重复运行产品测试/构建，复用W-041的49 passed/0 failed/0 skipped、preview/native生产构建exit0、原生release exit0。全程命令行，未启动窗口。
遗留：运行中取消、真实进度、系统关闭、断连洪峰、成功GUI安装仍待实机验收。M1-2依赖后端实例DTO；M1未完成。
下一步：待发布实例DTO后沿现有Gateway/AppService接入；不自行定义业务接口，不自动使用电脑操作。


## W-043 · 2026-10-30 16:54 · gpt-executor M1-2 接合发现实例创建后不可读

工作轮数：W-043
时间：2026-10-30 16:54
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/instances.rs、frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/App.tsx、frontend/src/components/NativeConnection.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/src-tauri/Cargo.lock
修改：在frontend新增按现有Rust DTO的实例薄命令、Gateway、真实实例页与安装任务观察入口；设置AppConfig.data_dir，更新独立Tauri锁。尚未提交或宣称集成。
发现：真实AppService测试调用create_instance返回成功，随后select_instance读取其记录报InvalidArgument: layout.game must not be empty。源码StoredLayout derive(Default)使game为空，create使用StoredLayout::default；序列化记录layout.game为空。证据保留在独立测试目录，没有修改业务crate。
结论：前端52 passed/0 failed/0 skipped，native生产构建exit0；壳cargo test --lib --offline --locked=2 passed/1 failed/0 ignored，失败为instances_reopen_with_stable_identity_and_selection_without_a_window。首次--locked因app新增依赖拒绝；离线刷新独立锁后编译通过并运行测试。
遗留：创建后可读性失败阻止M1-2真实可用性验收；不削弱断言、不在页面猜layout。运行窗口/成功安装未验，用户禁止自动电脑操作。
下一步：继续核对消费契约和编译/结构边界，等待后端在途修复后重跑原生持久化测试；不修改后端或根Cargo。


## W-044 · 2026-10-30 18:14 · gpt-executor 实例接合准备完成与持久化回归转绿

工作轮数：W-044
时间：2026-10-30 18:14
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/instances.rs、frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/App.tsx、frontend/src/components/NativeConnection.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/src-tauri/Cargo.lock
修改：新增5个固定Tauri实例命令与JS Gateway，AppConfig.data_dir使用壳已有数据根；native实例页支持真实列表/损坏记录/创建/重命名/持久选择/按ID安装，任务ID进入现有观察页；VirtualList限制列表DOM，延迟过滤；持久化IO在blocking worker，未新增通用执行接口。
发现：W-043的layout.game空字符串缺陷已由后端工作面修正；未改断言，真实服务创建/选择/重命名/重开回归转绿。当前后端实例DTO/实现仍未提交，前端接合不能作为脱离其工作区的独立可构建HEAD发布。
结论：pnpm test 52 passed/0 failed/0 skipped；native生产构建exit0；原生lib测试最终3 passed/0 failed/0 ignored；最终release --features custom-protocol --offline --locked exit0（2m42s）；双fmt/diff空白检查exit0。未使用电脑操作/启动窗口，未运行根Rust全量测试。
遗留：8个本人frontend文件保留未提交，等待后端实例依赖落地再独立提交，不代提交业务crate。M1-2尚缺完整配置编辑/任务重开恢复/页面端到端；当前仅创建时输入Java/离线名、编辑显示名；启动、删除、导入、修改既有Java/身份明确未接。M1-0/M1-1最终验收不由本轮宣布关闭。
下一步：后端发布实例契约和用例提交后核对差异，提交本消费者切片；实际窗口/成功安装及后续启动保持待验收，继续CLI工作边界。


## W-045 · 2026-10-30 21:17 · M1本机闭环与架构收口交付

工作轮数：W-045
时间：2026-10-30 21:17
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md
修改：修复提交/恢复、缓存租约/GC、权威事实/取消/终态门、共享运行账本；接GUI配置/启动/会话；整理入口与CI。
发现：关键跨层风险已处理；剩余扩展边界以ARCH注释定位。详见docs/M1-INTEGRATION-2026-10-30.md、docs/ARCHITECTURE.md。
结论：Rust368/0/1，前端52/0/0，原生壳3/0，协议10/0；release/fmt/clippy通过。本机安装→世界→退出0→重开二次启动与真实维修通过。
遗留：修复后独立复核、另机/干净Windows和完整性能基准待补；终版最后修复经回归/构建，未把前两份GUI世界证据冒作终版全链重测。
下一步：依报告完成独立复核与目标环境门；再推进微软登录。


## W-046 · 2026-10-30 21:19 · 本轮原生日志扫尾

工作轮数：W-046
时间：2026-10-30 21:19
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md
修改：将本轮验收PID产生的输入法debug.log移入target/m1-evidence并加入根忽略规则。
发现：Sogou注入日志属于运行诊断，没有源码引用，不应进入GitHub。
结论：仅整理生成物，未改产品代码；W-045的368/0/1、52/0/0、3/0验证继续适用。
遗留：独立复核、目标环境门见W-045及M1集成报告。
下一步：按当前CURRENT接续，无后台源码写入。


## W-047 · 2026-10-30 21:20 · 更正W-046诊断日志归档方式

工作轮数：W-047
时间：2026-10-30 21:20
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md
修改：补存输入法日志副本；根debug.log仍被进程占用，保留原位并忽略。
发现：W-046所述移动未成功，正确状态为复制归档；不改写原记录、不终止占用者。
结论：诊断副本存在，原文件不进入待发布清单；产品代码和W-045验证没有变化。
遗留：发布门仍见M1集成报告。
下一步：等待独立复核和目标环境验证。


## W-048 · 2026-10-30 22:10 · M1最终验收轮计划与四身份入口同步

工作轮数：W-048
时间：2026-10-30 22:10
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、agents/gpt-reviewer/
修改：更新ROADMAP、PROJECT、START-HERE并追加H-020。
发现：旧个人CURRENT可能仍是上一交付；四身份brief现均显示本轮分工和唯一计划入口。
结论：四身份入口检查、coord check和diff空白检查通过；仅文档/协作状态变化，未重跑产品测试。
遗留：各身份自行认领与确认接收，独立复核/终版GUI/另机验证尚待执行。
下一步：依ROADMAP §7 M1收口轮推进；通过后进入微软登录。


## W-049 · 2026-10-30 22:43 · gpt-executor M1终版CLI核验与含WebView资源采样

工作轮数：W-049
时间：2026-10-30 22:43
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/scripts/candidate-fingerprint.mjs、frontend/scripts/native-metrics.mjs、frontend/scripts/measure-native.mjs、frontend/tests/nativeMetrics.test.ts、frontend/NATIVE-PERFORMANCE.md
修改：新增生产指纹和只读进程采样工具、5项计量回归及NATIVE-PERFORMANCE.md；未改产品页面/业务Rust/锁。新工具不进入应用依赖，不启动或操作窗口。
发现：当前共同轮已由总体工作面完成实例/runtime接合，旧等待契约待办作废。完整工作树127个生产文件指纹在测试/构建区间稳定；新release与旧GUI产物SHA不同，不迁移GUI通过结论。采样区分单逻辑核/整机百分比，加入WebView、排除Java及无关WebView，PID复用/缺失/短样本不判达标。
结论：前端57 passed/0 failed/0 skipped；最终工具回归5/0/0；native生产构建exit0；独立壳lib3 passed/0 failed/0 ignored；release --offline --locked exit0（2m48s）；生产指纹1718016ff79b4c667f320484ec4c44072780bfdfcaa350489c10d8c738eaf653，交接稳定=true；exe SHA256=0c414226280cce5bcfd6277da757d70e7b448cb977f9674b34fae790912c6715。根Rust全量未运行。
遗留：终版GUI世界链/取消失败重连、冷暖启动、三次正式空闲采样、长任务资源上限及干净Windows未验。只读附加旧产物60500的7.025秒冒烟不是终版预算证据，budget判定null。新5文件及记录未提交/推送，遵守收口轮提交范围安排。
下一步：总体固定候选后按指纹复核受影响项；用户未撤销不用电脑操作约束，实机缺口继续明确保留，不自动弹窗。


## W-050 · 2026-10-30 23:29 · M1 收口候选独立复核：A01/A05 主窗口 fixed，P2 残留 13 项

工作轮数：W-050
时间：2026-10-30 23:29
执行者：ds-reviewer
审查人：ds-reviewer
审查对象文件：agents/ds-reviewer/、target/review-probes/
修改：只读复核 HEAD 26309df + 工作树（源码指纹 ffa1c1b8）；新增本人报告 agents/ds-reviewer/M1-QA-2026-10-30-R23.md 与独立租约探针 target/review-probes/lease-probe/；未改生产代码、测试或锁文件。
发现：A01 主窗口 fixed：收据活到 natives finish，恢复先 natives 后事务，缺证据保留两树并拒绝猜测。A05 删除-使用竞态 fixed：安装全程共享内核租约，GC 独占并逐 blob 持锁；双进程探针实测持有者存活时 0 删除、被杀后可回收。终态唯一、FactSink 先于有损队列、取消阶段门、实例/旧路径共享运行账本均按声明落地。P2 残留：取消/apply 失败先删收据再回滚 journal 的可用性死角；natives/资产索引读取不复验；流水线外 panic 可零终态；wire 无 Committing；关闭不跟踪在途启动且 minimize 与新增原生关闭拦截冲突；任务终态摘要不持久；列表读侧迁移/改目录；前端无组件测试与手写 DTO 镜像；旧 commit() 与旧“事务目录为空”断言使 A01 回退不被测试发现。
结论：根 cargo test（TMP/TEMP 指向工作区）31 个 target/24 非空，368 passed / 0 failed / 1 ignored，exit 0；默认系统 TMP 下 34 passed / 1 failed（tempfile PermissionDenied，环境）；clippy 与双 fmt exit 0；前端 pnpm test 57 passed / 0 failed / 0 skipped；preview 与 native Vite 构建 exit 0；独立壳 lib 3 passed / 0 failed；pnpm native:build（Tauri release，locked）exit 0（3m20s，产物 32d1a301…）。未发现 P0/P1 数据破坏窗口；A01/A05 可按 fixed 引用，partial/unverified 项不得写成全部关闭。
遗留：journal.finish 失败注入、真实窗口 minimize/关闭/迟订阅、本地可写 cache 替换注入、Unix 语义未验；任务摘要持久性未满足 M1-2 的持久语义；native:build 结果见 target/review-probes/logs/native-build-r23.log。
下一步：候选指纹变化后按新指纹复跑关键回归与探针；结合真实窗口证据复核关闭/最小化与迟订阅；跟踪 P2 处置是否引入新的收据顺序或读侧写盘问题。


## W-051 · 2026-10-31 00:21 · M1收口轮后端复核：A01/A05取证、恢复隔离、CLI退出码与路径回归

工作轮数：W-051
时间：2026-10-31 00:21
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、Cargo.toml、Cargo.lock
修改：crates/ylmcl-storage/src/install.rs 不安全 manifest 条目改为 Skipped 保留待隔离；crates/ylmcl-cli/src/main.rs --wait 转发子进程退出码、超时/未观测退出返回 3；crates/ylmcl-download/src/gc.rs 增跨进程 reader 拒绝 GC 回归；crates/ylmcl-app/tests/app_service.rs 增中文/空格安装+同尺寸损坏修复+用户文件保留回归；6 处测试改用 target/test-tmp；storage/orchestrator 增隔离端到端回归。
发现：A01 主窗口 fixed：收据活到 natives finish，恢复先 natives 后事务，缺证据保留两树拒绝猜测，定向 2+17+1 项通过。A05 主窗口 fixed：安装全程共享 use.lease，GC 独占+逐 blob 锁，staging 私有副本重算 SHA-1；新增跨进程探针在常驻测试中复现持有者存活 0 删除、死亡后回收。跨入口会话账本已统一到 <game>/.ylmcl 且单锁，legacy 只读扫描。新确认并修复：storage recover 遇到不安全 manifest 条目原先返回 Err，绕过 orchestrator quarantine，使该目录永久拒绝安装；现改为 skipped 后由既有 quarantine 移走，storage 与 orchestrator 均有回归。CLI --wait 原恒返回 0，与 README 承诺不符，现转发子进程退出码。默认系统 TEMP 下 cargo test 原 34/1，现 374/0/1。
结论：默认 TEMP 与工作区 TMP 下根 workspace 均为 31 targets、374 passed / 0 failed / 1 ignored，exit 0；clippy -D warnings exit 0；fmt check exit 0；定向 commit_receipt 2/0、lease_process 2/0、gc 7/0、natives 17/0、failed_commit 1/0。候选生产指纹 562af46d806629077c436471d175eac795069fd7e20905d3cba153e6b51e1689（127 文件）；W-049 的 1718016f… 与 R23 的 ffa1c1b8… 只绑定修改前内容。
遗留：仍开放 P2：F-01 取消/apply 失败先删收据再回滚 journal（失败注入未做）；F-02 旧 commit() 与‘事务目录为空’断言可掩盖 A01 回退；F-03 journal.finish 失败无回归；F-04 natives/资产索引在锁释放后读字节不复验（本地可写 cache）；F-06 流水线外 panic 可能零终态；F-07 wire 无 Committing；F-08 取消受理后仍可能 Failed；F-11 任务终态摘要不持久、列表读侧迁移/改目录、来源和内存规则不一致；F-12 前端组件测试与手写 DTO；C6 logging 参数未进 JVM；C8 空/缺资产索引可假成功；K1-K3 错误码/初始快照/TS instance_id 漂移。A3 PID 复用、A6 坏会话记录永久阻塞为 README 已披露边界。
下一步：ds-reviewer 按新指纹复跑关键回归与租约探针，确认恢复/CLI 改动未引入新问题；gpt-reviewer 对新增行为做最终裁定并决定 P2 处置；gpt-executor 的 GUI 证据需绑定 562af46d… 或更新后的指纹。本人未提交/推送，工作树仍由 gpt-reviewer 统一整理。


## W-052 · 2026-10-31 01:06 · M1人工验收首轮世界完成；重开黑屏与CPU预算失败，用户关机前暂停

工作轮数：W-052
时间：2026-10-31 01:06
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md
修改：补充frontend/M1-MANUAL-ACCEPTANCE.md和CURRENT，保存固定候选/原始测量/人工反馈，不修改生产逻辑。
发现：首轮真实世界及自然退出0有用户反馈、截图和持久会话证据。新profile重开黑屏；磁盘实例配置仍在。三次完整空闲CPU中位28.73%单核，预算失败。
结论：验收未完成。f8156e1c固定产物首轮成功；二次启动未通过，最新共享源码也不能继承此候选GUI认证。
遗留：黑屏原因、二次启动、性能预算、干净OS及交互启动时延。
下一步：按用户要求暂停；下次从PID21868退出/debug日志与WebView初始化查起，保持同data和世界。


## W-053 · 2026-10-31 12:34 · 固定候选二次启动/系统关闭实测，CPU异常继续定位

工作轮数：W-053
时间：2026-10-31 12:34
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md
修改：追加M1-MANUAL-ACCEPTANCE恢复证据；没有生产代码变更。
发现：同固定exe/data/webview-fresh本轮正常读回实例，GUI启动1.20.1标题并从Quit Game退出0，世界哈希保持。Alt+F4壳退出0。短采样可见27.88%单核，最小化6.15%，浏览器为主要CPU增量。
结论：固定候选的二次启动和系统关闭已实测通过。黑屏根因未确定，WebView版本由先前观察.56变为.58，不宣称代码修复；性能预算仍失败。
遗留：浏览器CPU、历史黑屏根因、干净Windows与交互启动时延、最新源码整体认证。
下一步：沿WebView浏览器进程/输入法模块线索诊断，不盲改渲染、不删数据。


## W-054 · 2026-10-31 12:47 · M1收口轮二：A01/A05残余边界（读取复验、失败证据顺序）与回归

工作轮数：W-054
时间：2026-10-31 12:47
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、Cargo.toml、Cargo.lock
修改：orchestrator 对 natives zip 与 asset index 读取后按期望 SHA-1 复验；取消路径先回滚 journal 再 abort；storage apply 失败保留 Aborted 事务证据，移除仅供测试的即时清理 commit API；Windows 占用注入补 rollback/finish 失败回归；纠正 stage_cached_blob 与重哈希相反的注释。
发现：F-04 关闭：ensure_blob 释放锁后读取的 natives 归档/资产索引重新哈希，同尺寸本地替换会失败。F-01 关闭主要窗口：取消先回滚 natives，再删除事务证据；apply 失败不再立即 cleanup，Aborted manifest 留到下次恢复幂等清理；回滚失败时 staging 保留，后续恢复仍看到未提交证据。F-02/F-03 补强：删除 InstallTransaction::commit 即时清理入口（仓内仅测试使用），失败测试改为断言证据保留→recover 清理；用 share_mode(0) 打开文件注入 Windows 占用，rollback/finish 失败保留 journal 与树，释放后 recover 成功。新指纹 155248fb… 与此前 1718016f/ffa1c1b8/f8156e1c 不同。
结论：默认系统 TEMP 下根 workspace：31 targets、377 passed / 0 failed / 1 ignored，exit 0；clippy -D warnings exit 0；fmt check exit 0；新增 2 个占用注入与 1 个字节复验回归；storage/orchestrator 定向失败提交与 natives 失败注入均通过。
遗留：未处理：F-06 流水线外 panic 零终态（无已知触发，未加守卫）；F-07 wire 无 Committing；F-08 取消受理后仍可能 Failed；F-10 坏会话/PID 复用永久阻塞（README 已披露）；F-11 任务终态摘要不持久、列表读侧迁移、来源/内存规则不一致；F-12 前端组件测试与 DTO 镜像；C6 logging 参数未进 JVM；C8 空/缺资产索引可假成功；K1-K3 错误码/初始快照/TS instance_id。commit 失败保留 Aborted 目录依赖下次恢复清理，未做进程 kill 注入；natives 全局空归档仍可成功。
下一步：ds-reviewer 按 155248fb… 复跑失败注入与租约探针；gpt-executor 从新指纹重建终版 exe 并重绑 GUI 证据；gpt-reviewer 裁定剩余 P2 与提交范围。本轮未提交/推送。


## W-055 · 2026-10-31 12:48 · WebView CPU对照缩小范围，权限受限待ENG/US或管理员栈证据

工作轮数：W-055
时间：2026-10-31 12:48
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1
修改：新增record-native-cpu.ps1及NATIVE-PERFORMANCE诊断说明；不修改产品运行逻辑。
发现：资源静态页16.88秒20.36%单核；只读前后计数器30.07秒21.10%，排除业务轮询和采样频率作为充分解释。热点仍在宿主/浏览器。
结论：WPR启动被Windows策略0xc5585011拒绝，随后未在录制；线程描述不可读，没有栈证据。新脚本AST和非管理员拒绝路径通过。不能据搜狗模块存在断定根因。
遗留：用户ENG/US输入法对照尚未回复；管理员ETL成功路径未验证；CPU预算/历史黑屏/干净OS仍未关闭。
下一步：当前PID33340保留在静态页，按用户对照回复采样；若无ENG则按本地管理员录制脚本取得栈。


## W-056 · 2026-11-01 11:08 · 终版复建与启动就绪诊断测点；CPU证据区分工具负载

工作轮数：W-056
时间：2026-11-01 11:08
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts
修改：frontend内部新增startupProbe.ts及壳startup.rs，只有显式--startup-metrics才注册就绪探针；常驻单进程采集器替代逐样本创建PowerShell。
发现：管理员PowerShell7已取得两段本地ETL；工具接入后UIAutomationCore/COM/kernel热点增加。重置会话后下降，但未接入工具的1d65候选三次正式空闲仍3.90/2.86/3.12%单核，均未达1%。
结论：前端57/0、native生产前端构建通过；壳增加文件保护回归后5/0。根Rust377/0/1来自本轮业务代码稳定基线；最终含探针的release重建进行中，不能迁用旧产物完整GUI。
遗留：最终产物全链GUI、启动时间实测及最终CPU采样；另机/干净OS不可用（本机无WindowsSandbox/vmconnect），不伪称完成认证。
下一步：固定0239b72b源码及新产物，使用新便携data-rust、只预置blob缓存，独立新建实例跑全链。


## W-057 · 2026-11-01 11:32 · 原生最终候选测量与窗口授权门；Clippy等价收口

工作轮数：W-057
时间：2026-11-01 11:32
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md
修改：显式启动测点真实记录首屏就绪；计量器在计数缺失时保留incomplete详情。Clippy发现既有AppConfig字段后赋值写法，已等价初始化修正且-Dwarnings通过，原生5测试再通过。
发现：b881/0239中间候选新便携数据无实例，首屏2056ms；独立重开1638/1599ms。三轮正式CPU0.0255/0.0513/0%，均满足1%（新profile且无电脑操作会话）。重叠32208样本明确剔除；基准回收均非正常关闭证据。
结论：构建/计量有实证，最终GUI没有完成：插件先拒绝ylmcl-nov1，再拒绝ylmcl-final。用户完全文件/命令权限不等于插件应用授权。未绕过UI访问门、未把首屏事件当游戏世界。
遗留：8be174d6等价收口后release重绑定及计量；最终GUI安装/取消/世界/正常退出/重开；另机干净OS不可用。
下一步：verified-Gc26Le候选构建中(session4388)，完成后保持源码冻结；等待用户应用授权或手动验收，其他CLI检查继续。


## W-058 · 2026-11-01 12:05 · 最终0ca候选收口：构建与启动门通过，GUI/CPU仍未通过

工作轮数：W-058
时间：2026-11-01 12:05
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：冻结0ca31b7e/8be174d6，129生产文件；新增默认关闭的启动诊断与持久验证报告，更新前端文档索引。只在壳做AppConfig等价初始化以通过Clippy，未改业务Rust、DTO或锁。
发现：root377/0/1、front57/0、native lib5/0，Clippy-Dwarnings/format/preview/native/release均PASS。最终三个新profile首屏中位1760ms、三暖profile中位1709ms。最终CPU3.5304/3.2780/3.2529%单核，中位3.2780%仍高于1%；重置会话短样本3.3528%未解决。
结论：不宣布M1最终通过。电脑操作插件对最终verified-Gc26Le/ylmcl-final窗口返回not-approved，已发应用授权或人工验收问题，用户未回复。当前无实例/游戏；旧f815世界链和b881低CPU不迁用。
遗留：最终GUI创建/安装监听恢复/取消/快速失败/世界自然退出/正常关闭重开与二次启动、安装长任务峰值；CPU场景差异；另机/干净OS及OS冷启动。
下一步：当前最终PID33288/session25080保持打开供授权或人工验收，便携data-rust仅blob。先根据用户回复合法取得GUI访问；之后沿当前固定产物完成实际操作并核对会话/世界。旧1d65 PID47424另开，避免混用。


## W-059 · 2026-11-01 16:14 · 最终0ca候选人工创建与取消阶段完成

工作轮数：W-059
时间：2026-11-01 16:14
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：更新frontend/M1-FINAL-2026-11-01.md与本人CURRENT，新增本地只读after-cancel观察。无生产代码/业务数据写入。
发现：真实实例i-18e3dd66dd48f3c8-0配置为M1-20261101/1.20.1/Java17/M1Player。用户报告安装停听→重订阅→取消后任务已取消且未显示成功；08:14Z磁盘install_revision0/last_install null，无会话/世界/截图。
结论：创建持久记录已核对；界面取消结果来源为用户报告，未冒充工具直接观察。固定exe0ca31b7e、生产指纹8be174d6不变；本轮未重跑构建测试。
遗留：同实例重新安装/世界自然退出/正常关闭重开及不重装二次启动待做；CPU单核中位3.278%仍超1%；干净Windows环境缺失。
下一步：用户在当前同一实例重新安装→启动标题→进入单人测试世界→F2→保存退出世界→退出游戏，启动器保持打开；接着核对会话及截图，再正常关闭重开。


## W-060 · 2026-11-01 16:22 · 最终候选真实世界与重开后二次启动完成，CPU仍失败

工作轮数：W-060
时间：2026-11-01 16:22
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：更新frontend/M1-FINAL-2026-11-01.md及本地validation-summary；新增first-world-exit-evidence、second-launch-evidence和post-game-idle-1只读证据，无生产代码变动。
发现：0ca终版安装revision1；F2已直接检查为世界，level.dat散列b611423c…；首轮游戏5576/owner33288 natural_exit0；用户×关闭与宿主33288 exit0对齐。同exe同profile/data重开26308 ready2106ms；用户确认配置保留且不重装到标题，新游戏12392 natural_exit0，revision/事务/世界散列不变。
结论：固定终版核心真实链已完成，操作来源用户报告，磁盘/截图/进程结果由本人核对。游戏退出后30秒稳定+61.251秒完整CPU补测9.3876%单核，browser9.3621%、宿主0.0255%、renderer等0，预算失败未解决；本轮未重跑测试/构建，未改生产源码。
遗留：快速失败/迟订阅终态GUI已发人工步骤等待回复；CPU根因与资源门未收口；干净Windows不可用；不能宣布全M1通过。
下一步：核对当前快速失败及重订阅反馈；继续定位browser集中CPU且保留profile/功能；交既定总体审查最终裁定。


## W-061 · 2026-11-01 16:55 · 最终失败重订阅完成；CPU定位至WebView2 Windows身份路径

工作轮数：W-061
时间：2026-11-01 16:55
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：更新frontend/M1-FINAL-2026-11-01.md、本人CURRENT及本地validation-summary。新增最小化CPU、最终ETL/解码摘要、独立A/B/A/B/A诊断。无生产代码或依赖改动。
发现：用户确认无效版本失败有原因，重订阅仍失败且监听结束，记为reported。最终原窗口最小化完整60.230s CPU13.7753%单核；browser为主要消耗。最终0ca ETL无丢失，过滤browser Sampled Profile3782样本，匹配官方PDB解出GetTokenSilentlyAsync、CheckCacheForWebTokenResponses、CCoreFindAllAccountsOperation::DoWork及RPC。
结论：核心和异常GUI功能链完成；默认CPU仍FAIL。独立空data/同诊断profile短采样A1/B/A2/B2/A3为0.3608/0.9326/3.5936/0.1548/3.6322%单核，B仅子进程环境禁用未文档化msOneAuthWAM；相关性不等于支持的生产修复，且idle10/sample30不作认证。exe SHA0ca保持不变。本轮未重跑构建测试，无生产改动。
遗留：正式默认CPU仍超1%且无支持修复；安装长任务资源上限和干净Windows仍未认证；GUI工具仍拒绝访问，操作报告与直接证据分开。
下一步：沿运行时/Windows Web身份路径验证支持配置或修复版本，保留原profile/data和失败样本；按既定四身份提交验收证据，不扩大功能。


## W-062 · 2026-11-01 17:07 · 原生应用授权准确入口与运行时补测

工作轮数：W-062
时间：2026-11-01 17:07
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：追加frontend/M1-FINAL-2026-11-01.md §8及CURRENT。仅诊断与记录，无生产/权限配置改动。
发现：用户要求自行操作后当前窗口727036仍not-approved。官方文档证实应用allowlist与full access分离，给出设置页和Windows config入口；已直接告知用户。180秒原采样未安装，revision1，真实为空闲0.0345%单核；不会冒充安装峰值。
结论：runtime .50/.56独立预热后61.676/60.717s仍4.2815/6.4335%单核，不降级产品；.50与CLI构建重叠，只作探索。CLI locked offline build exit0/30.03s。没有新的功能或性能修复认证。
遗留：应用窗口授权待用户在真正设置中调整；native安装峰值、启动后CPU预算及干净Windows仍未收口。
下一步：用户调整ylmcl-final应用allowlist后重试窗口，触发并采集真实安装；保留全部失败证据。


## W-063 · 2026-11-01 17:28 · 授权恢复后完成原生安装资源交付，最终CPU1.9484%未达目标

工作轮数：W-063
时间：2026-11-01 17:28
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/NATIVE-PERFORMANCE.md、frontend/M1-MANUAL-ACCEPTANCE.md、frontend/scripts/record-native-cpu.ps1、frontend/scripts/measure-native.mjs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/startup.rs、frontend/src/lib/startupProbe.ts、frontend/src/pages/NativeInstances.tsx、frontend/src/env.d.ts、frontend/M1-FINAL-2026-11-01.md、frontend/README.md
修改：更新最终报告§9/§10、README/性能/人工验收入口及CURRENT。所有生产输入仍129文件8be174d6、最终exe0ca31b7e，无生产/依赖改动。
发现：窗口727036访问已恢复，直接核对真实失败任务和实例配置/两次退出码0；本人触发校验revision2（3665跳过），独立空目录完整安装job-1793524524995-2 committed/3665完成；成功迟订阅立即结束。200事件尾/丢弃提示与终态直读，世界散列未变。
结论：原生完整安装资源181.192s，工作集峰519.30MiB、私有提交峰415.20MiB，整段单核均值133.2148%（并行安装+工具读取，非空闲）。停止读取/reset后30秒稳定+190.857秒空闲1.9484%单核，三个相邻>=60s区间1.8865/2.0445/1.9761%，计数完整无身份变化，FAIL。功能/资源实测交齐，未宣布M1通过；既有构建测试继续绑定未变候选，本轮无重复运行。
遗留：支持的WebView2/Windows身份路径性能修复未闭环；clean Windows/另机无可用环境；本轮非冷网络安装。未定义资源绝对预算，不把采样峰称数学硬上限。
下一步：供既定总体/独立审查裁定；有支持修复或独立环境后复验。任务needs_review，停止重复游戏操作和盲目调优，不扩大视觉/业务范围。


## W-064 · 2026-11-01 17:55 · M1总体功能验收、接口统一与GitHub教程

工作轮数：W-064
时间：2026-11-01 17:55
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、docs/、README.md、agents/PROJECT.json、agents/gpt-reviewer/
修改：核对三方交付；补ARCH-BOUNDARY、INTERFACES与上传教程，修正TS安装/启动声明和契约注释。
发现：M1本机离线功能链接受；CPU1.9484%高于1%及干净Windows缺口仍开放；R23新旧候选复核范围分开记录。
结论：根377/0/1，前端57/0；native check、clippy/fmt通过；标准Vite权限失败，同native模式runner构建通过。
遗留：.git只读未实际提交/合并/推送；完整M1-5不宣称通过。剩余P2见验收报告。
下一步：按GITHUB-UPLOAD教程提交上传、核对CI；补性能/环境与独立签字。


## W-065 · 2026-11-01 18:04 · 权限解除后准备本地M1集成提交

工作轮数：W-065
时间：2026-11-01 18:04
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/GITHUB-UPLOAD.md、docs/ACCEPTANCE-2026-11-01.md、agents/gpt-reviewer/
修改：核对四身份无登记写入、当前仅main和完整待提交清单；更新上传教程的条件步骤。
发现：此前没有实际git merge错误；三方成果位于同一工作树，需要先形成集成提交。
结论：Git身份已配置；本轮仅准备本地提交，不推送、不改产品代码。
遗留：提交/快进结果待实际命令确认；M1性能和环境门仍开放。
下一步：完整暂存检查后提交codex分支并快进main。


## W-066 · 2026-11-01 18:05 · M1本地集成提交与main快进完成

工作轮数：W-066
时间：2026-11-01 18:05
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/GITHUB-UPLOAD.md、docs/ACCEPTANCE-2026-11-01.md、agents/gpt-reviewer/
修改：提交全部已交付源码/锁/测试/文档，codex/m1-integration快进main。
发现：此前未执行是环境权限判断，不是Git合并错误；权限解除后提交和快进成功。
结论：集成提交924024f，104文件；暂存扫描0产物大文件/0令牌样式，diff检查通过；未推送，未改产品代码，沿用已记录验证。
遗留：远端上传/CI未执行；CPU与干净Windows门仍开放。
下一步：本记录另作收尾提交；用户按GitHub教程上传。


## W-067 · 2026-11-01 21:34 · 公开 README 发布与工程入口整理

工作轮数：W-067
时间：2026-11-01 21:34
执行者：ds-reviewer
审查人：ds-reviewer
审查对象文件：README.md、docs/DEVELOPMENT.md、AGENTS.md、CONTRIBUTING.md、docs/ENGINEERING.md、docs/ARCHITECTURE.md、docs/SERVER-SUITE.md、docs/GITHUB-UPLOAD.md、agents/README.md、agents/PROJECT.json、agents/ds-reviewer/、target/review-probes/
修改：根 README 改为 GitHub 公开说明；原工程入口迁到 docs/DEVELOPMENT.md；更新 AGENTS/CONTRIBUTING/ARCHITECTURE/ENGINEERING/SERVER-SUITE/GITHUB-UPLOAD 当前引用；历史审查快照未改。
发现：公开 README 明确离线内部 Alpha、已验证组合与未实现项，不再沿用旧英文 README 的微软登录/加载器/整合包/8 主题等未实现表述；所有相对链接存在，diff 无空白错误。
结论：文档调整完成；提交 8565915 已推送 origin/main（0408670..8565915）。未改业务代码，未运行 Rust/前端测试，不以文档检查代替产品验证。
遗留：许可证仍未选择；仓库仍处于 flagged，公开页面匿名 404、Actions 结果需解除后复核；发行包未构建。
下一步：用户决定许可证后补 LICENSE；解除标记后核对 GitHub 页面、Actions 与 clone 构建。


## W-068 · 2026-11-01 21:56 · M2账号闭环规划与共同入口更新

工作轮数：W-068
时间：2026-11-01 21:56
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、AGENTS.md、agents/gpt-reviewer/
修改：ROADMAP修订版5、AGENTS/START-HERE/PROJECT同步M2，追加H-023。
发现：真实启动仍离线，账号UI演示；复用已有Client ID，完整通路/授权方式待确认。
结论：M2六阶段及两主线落盘；4份Markdown链接0坏链/H号0重复，diff与coord检查退出0。仅文档，无产品测试或认证成功声明。
遗留：M1 CPU/干净Windows门保留；ID配置未提供，登录未执行；其他身份未代认领。
下一步：先确认Client ID完整通路与最小契约，再按账号/凭据→正版启动→故障复核推进。


## W-069 · 2026-11-01 22:02 · M2旧版设备码与DPAPI迁移依据补齐

工作轮数：W-069
时间：2026-11-01 22:02
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、agents/gpt-reviewer/
修改：ROADMAP/PROJECT/START-HERE更新已知认证方式，追加H-024。
发现：旧源码确认设备码/Xbox链与DPAPI；注释说与其他启动器做法一致，不证明共用ID；Protect失败返回空串，未单独查entitlements。
结论：3份文档0坏链/H号0重复，diff与coord检查退出0；只静态定向读取旧源码，未发认证请求、未改生产代码。
遗留：应用归属/当前注册与Rust服务冒烟待验；M1发布门保留；不自动迁移旧令牌。
下一步：固定设备码/CurrentUser DPAPI开展M2-0/1，补资格、保存失败和刷新错误分类。


## W-070 · 2026-11-01 23:24 · M2 后端：微软账号服务、DPAPI 凭据与启动身份（6bcaaf3）

工作轮数：W-070
时间：2026-11-01 23:24
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、Cargo.toml、Cargo.lock
修改：contract v2：CONTRACT_VERSION=2；ErrorCode 新增 auth_not_configured/auth_rejected/needs_reauth/auth_expired/xbox_restricted/no_entitlement/credential_storage_failed；LaunchRequest.account_id；新增 AuthState/StartAuthRequest/AuthAttemptSnapshot/AccountSummary/AccountsResponse/AccountTargetRequest/AuthAttemptTargetRequest。；core：LaunchProfile/LaunchOptions 增 client_id/xuid，${clientid}/${auth_xuid} 接真实值。；app 新模块 accounts（accounts.json 索引+选择）、credentials（CurrentUser DPAPI + 原子密文，拒绝明文降级）、auth（设备码 start/poll + XBL/XSTS/MC/entitlements/profile + refresh 轮换）、auth_service（单在途 attempt、快照+唯一终态、取消/代次、launch_identity 先保存旋转 refresh）。；app 接线：LaunchSpec/LaunchOptions 身份字段、runtime resolve_target(config,request,identity) 覆盖、AppConfig.auth/auth_dir、AppService auth 命令；reqwest 加 json feature。；CLI：auth login/status/list/select/remove + launch --account。；测试：crates/ylmcl-app/tests/auth_flow.rs 6 条 mock HTTP；contract 3 条；app 单测含 options_for 映射。
发现：旧 C# 登录为设备码公共客户端链，DPAPI 分别存 refresh/access；Rust 首轮只存 refresh、短期 token 内存。；launch_test_hook 会整体替换程序与参数，无法验证身份占位符；改为 options_for(spec) 单测 + core arguments 占位符接线。；%TEMP% 写入被环境拒绝（os error 5），测试目录统一用 target/test-tmp。；coord checkpoint 的 task.status 必须在 STATES=[planned,in_progress,implemented,needs_review,blocked,done] 内，首次写 implemented_needs_review 被拒。
结论：HEAD=6bcaaf3；cargo test --workspace --offline -- --test-threads=1 为 TEST_EXIT=0、404 passed / 0 failed / 1 ignored（32 行 test result，target/m2-test3.log，较地板 377/0/1 增加 27）；cargo fmt --all -- --check FMT_OK；cargo clippy --workspace --all-targets --offline -- -D warnings 为 CLIPPY_EXIT=0（target/m2-clippy3.log）。未做真实设备码登录（需人类浏览器授权），M2-0 真链未验。
遗留：真实设备码登录与端到端正版启动未验（需用户配合授权）；前端账号 UI/Tauri 接合属 gpt-executor；M2-4 独立复核与 M2-5 真机/发布门未做。
下一步：ds-reviewer 复核 auth_service 的取消/刷新/凭据写序与 auth_flow 覆盖；gpt-executor 接前端账号 UI；随后安排一次真实设备码登录冒烟。


## W-071 · 2026-11-01 23:38 · M2 单飞刷新与真实设备码登录发起（f5bff09）

工作轮数：W-071
时间：2026-11-01 23:38
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、Cargo.toml、Cargo.lock
修改：auth_service 新增每账号 async gate（refreshes map），launch_identity 在缓存未命中后取 gate、二次检查缓存再刷新；auth_flow mock 增 refresh_calls/refresh_invalid_grant，新增并发共享刷新、invalid_grant 需重登、选中账号无 account_id 三条测试；cargo fmt --all 后提交 f5bff09。
发现：并发 launch 会重复消耗 single-use refresh；修复后用 gate+二次缓存合并为一次。真实 CLI auth login 已向 Microsoft 取得设备码 5FNE77SM（https://www.microsoft.com/link），尚未授权。fmt 首次检查因新测试未格式化失败，已修正。
结论：HEAD=f5bff09；cargo test --workspace --offline -- --test-threads=1 为 TEST_EXIT=0、407 passed / 0 failed / 1 ignored（target/m2c-test.log）；cargo clippy --workspace --all-targets --offline -- -D warnings 为 CLIPPY_EXIT=0（target/m2c-clippy.log）；cargo fmt --all -- --check 为 FMT_EXIT=0（target/m2c-fmt.log）。真实设备码登录未完成（等待用户授权），正版启动未验。
遗留：真实设备码授权与正版启动 EXIT 证据；M2-4 独立复核、M2-5 真机/发布门；前端账号 UI 属 gpt-executor。
下一步：用户完成授权后读取 target/m2-auth-login.log 与 auth/accounts.json，检查凭据非明文；随后用 1.8.9 + JRE8 跑 launch --account，记录 EXIT 与主菜单；ds-reviewer 复核并发/取消/凭据写序。


## W-072 · 2026-11-02 13:22 · Git开发规范与只读检查收尾

工作轮数：W-072
时间：2026-11-02 13:22
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：scripts/、.github/、.gitignore、.gitattributes、CONTRIBUTING.md、docs/GIT-WORKFLOW.md、docs/DEVELOPMENT.md、docs/GITHUB-UPLOAD.md、agents/gpt-reviewer/
修改：新增scripts/Git诊断与Windows配置、Git指南、PR模板，接CI并更新忽略/换行/开发入口；仓库本地Git默认已设置。
发现：Kimi缺Git Bash，Codex随附git不含Bash；Git连通性正常。本地主线领先远端缓存2提交，保留全部工作树成果。
结论：工具3 passed/0 failed，协作机制10/0；240索引路径/0failure，4文档0坏链，PowerShell解析/本地配置及diff检查通过；Bash门预期exit1。
遗留：本机Bash未安装：先前安装命令被策略拒绝；远端CI/分支保护未执行。未代提交/推送，未跑无关产品测试。
下一步：按Git指南手动安装Git for Windows，运行setup配置KIMI_SHELL_PATH并重启宿主，再验证真实发送；工具改动待明确集成。


## W-073 · 2026-11-02 13:46 · Git模块切片检查与Kimi环境完成

工作轮数：W-073
时间：2026-11-02 13:46
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：scripts/、.github/、.gitignore、.gitattributes、CONTRIBUTING.md、docs/GIT-WORKFLOW.md、docs/DEVELOPMENT.md、docs/GITHUB-UPLOAD.md、agents/gpt-reviewer/
修改：本人14个Git工具/规范文件单独提交e88332f；配置Kimi用户Bash与本地precommit。
发现：完整Git Bash已安装可用；本地/CI共用模块验证入口，根与独立Tauri检查分开；钩子可拦截误含.env的真实提交。
结论：repository范围16 passed/0 failed；Bash/连通性与248索引路径0失败，4文档0坏链；hook 100755，提交完成，未推送。
遗留：Kimi重启宿主后的真实发送与远端CI未验证；剩余M2规划/他人记录未提交，远端保护未开启。
下一步：重启Kimi宿主并试发送，按模块scope继续M2开发；后续推送观察CI。


## W-074 · 2026-11-02 13:58 · 计划职责边界与简洁表达

工作轮数：W-074
时间：2026-11-02 13:58
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/ROADMAP.md、agents/PROTOCOL.md、agents/gpt-reviewer/
修改：ROADMAP§9、PROTOCOL及用户决定索引。
发现：后端已有6bcaaf3/f5bff09待复核，不重派从零实现；前端接消费者，质量局部复核，总体裁定接合。
结论：4身份各有范围/交付/下一步，接口owner单一；diff和coord检查退出0。仅文档。
遗留：计划发布不代表其他身份已认领；本轮不验收认证功能。
下一步：后续工作包按目标/owner/范围/交付/下一步简写。


## W-075 · 2026-11-02 22:59 · 撤销新前端视觉，恢复原界面

工作轮数：W-075
时间：2026-11-02 22:59
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src/、frontend/tests/、frontend/README.md、frontend/public/minecraft/、frontend/scripts/、agents/gpt-reviewer/
修改：原视觉源恢复，新增视觉移入备份；保留账号接合最小改动。
发现：新视觉未提交；e88332f是修改前基线。用户确认旧执行者停止后，旧登记已替换释放。
结论：前端73 passed/0 failed，preview/native模式构建exit0；diff/coord检查通过。
遗留：未重打原生exe/未运行窗口验收；新账号业务仍按M2待验，未提交推送。
下一步：后续不重新套用已撤销设计；如运行旧exe需另行重构建。


## W-076 · 2026-11-02 23:54 · M2 后端返工：移除/刷新竞态与凭据补偿（288f120）

工作轮数：W-076
时间：2026-11-02 23:54
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、Cargo.toml、Cargo.lock
修改：auth_service 的 launch_identity 在 refresh 前记录账号 generation，刷新完成若 generation 变化则拒绝写回并返回 InvalidArgument（removed while refreshing）；refresh 成功但 accounts.upsert 失败时删除刚写的凭据，device-code 成功路径同样补偿；remove 在凭据删除失败时明确本地条目已移除并提示重试。auth_flow 新增 a_removed_account_never_gets_its_credential_back、an_index_write_failure_leaves_no_credential_behind，并给 mock 增加 refresh_delay_ms 以稳定复现竞态。
发现：按 M2-2 条款自查发现两个真实缺口：①移除发生在刷新返回前，旧实现会把旋转后的 refresh 写回并重新入缓存，用户删掉的账号会复活；②索引写失败时凭据已落盘但账号未入索引，形成不可达的秘密文件。ds-reviewer 的反馈正文未出现在工作区（ds-reviewer/NOTES 最后 W-067，CURRENT 仍是 docs 任务；LOG 最新 W-075 为 gpt-reviewer 前端回退），因此本次按契约条款返工；若 reviewer 指的是其他点，需要把原文贴出。
结论：HEAD=288f120；cargo test --workspace --offline -- --test-threads=1 为 TEST_EXIT=0、409 passed / 0 failed / 1 ignored（target/m2e-test.log，32 行 test result）；cargo clippy --workspace --all-targets --offline -- -D warnings 为 CLIPPY_EXIT=0；cargo fmt --all -- --check 为 FMT_EXIT=0。auth_flow 单测 11 passed。pre-commit 首次因 hook 中 node 不在 PATH 失败（scripts/git-hooks/pre-commit: exec: node: not found），补 PATH 后 hook 报 Git checks 0 failures 并提交成功。
遗留：ds-reviewer 具体反馈逐条对照未完成（正文缺失）；真实设备码登录与正版启动未验（两次 900s 过期）；M2-4 独立复核、M2-5 真机/发布门未做；前端账号 UI/Tauri 接合属 gpt-executor。
下一步：用户提供 ds-reviewer 反馈原文或文件路径后逐条核对；下一轮再做一次真实 auth login + 1.8.9 launch --account（需用户在场授权）。

## W-077 · 2026-11-02 23:58 · M2 阶段独立质量复核（R86）：后端扎实、并发与证据缺口

工作轮数：W-077
时间：2026-11-02 23:58
执行者：ds-reviewer
审查人：ds-reviewer
审查对象文件：crates/ylmcl-app/src/{accounts,auth,auth_service,credentials,launch,lib,runtime}.rs、crates/ylmcl-app/tests/auth_flow.rs、crates/ylmcl-contract/src/commands.rs、crates/ylmcl-cli/src/main.rs、frontend/src-tauri/src/accounts.rs（未跟踪）、docs/ROADMAP.md
修改：新增 agents/ds-reviewer/M2-QA-2026-11-02-R86.md（本报告）；未改生产代码、测试、锁文件。
发现：基线 e88332f，实测 auth_flow 9 / ylmcl_app 53 / ylmcl_contract 41 / cli_args 26 / install_orchestrator 48(+1 ignored) = 177 passed 全绿。无 P0。P1-1 accounts.rs:96-99 索引读改写无跨进程锁（违反 M2-2 并发写入要求）；P1-2 索引/凭据两处写入缺重开对账（补偿已由 288f120 部分补上）；P1-3 CLI auth login 无法取消（main.rs:710-743 未接 Ctrl+C，服务端 cancel_auth 未用）。P2-4 PreparedLaunch(args 含 --accessToken) 与 auth.rs:89/100/108 三结构 derive Debug；P2-5 docs/ 无 M2-0 证据、内置 Client ID c3801878 归属未核（ROADMAP.md:384 自述）。P3-6 登录轮询未实现 slow_down；P3-7 accounts schema 拒绝策略无用例。
结论：M2-2 后端基本达成（DPAPI、刷新单飞、先存后排旧、不静默降级、可玩资格真查、令牌零外泄），但 M2 不能标完成：M2-0 无证据、M2-3 未收口（前端账号面仍未跟踪）、M2-4/M2-5 未开始。
遗留：clippy/fmt 未验（ring→cc-rs→cl.exe exit 2）；真实微软登录与在线会话未验；288f120 新增用例未跑；前端 UI 行为未审。
下一步：按报告 §7 拆分交办——ds-executor 做索引锁/对账/CLI 取消/Debug 脱敏/证据文件；gpt-executor 做前端账号面收口与关闭取消；Client ID 归属待人类一句话（推荐标注"归属未核实、仅供内部测试"）。

## W-078 · 2026-11-03 00:05 · M2 复核补充：M2-1/M2-3 已达成项与 M2-4 缺口清单

工作轮数：W-078
时间：2026-11-03 00:05
执行者：ds-reviewer
审查人：ds-reviewer
审查对象文件：crates/ylmcl-contract/src/commands.rs、crates/ylmcl-app/src/{auth,lib}.rs、crates/ylmcl-core/src/arguments.rs、frontend/src-tauri/src/accounts.rs
修改：`agents/ds-reviewer/M2-QA-2026-11-02-R86.md` 追加「附：同轮深化复核」§10-§12；未改生产代码。
发现：新增正证据——验证地址白名单精确匹配且地址来自后端快照（accounts.rs:69-110）；AuthAttemptSnapshot 不含任何秘密（commands.rs:450-473）；AuthState 七态齐备（commands.rs:411-437）；--userType 按身份映射 msa/mojang/legacy（arguments.rs:75-83、:364）。新增问题——P2-8 core 按"token 非空"自行推断在线/离线（arguments.rs:53-83），与 M2-3 明文要求相反，当前调用链安全故定 P2；P2-9 M2-4 七类故障分支既无实号也无注入（XboxRestricted/NoEntitlement/档案404/429 slow_down/断网/时钟偏差/凭据损坏）；P3-10 认证路径误用 InstallFailed（accounts.rs:104、lib.rs:185）；P3-11 档案404与无资格同码；P3-12 认证响应无体积上限。
结论：M2-1 契约面基本达成（含状态机与白名单），M2-3 后端参数侧达成、缺 core 的推断剥离与统一脱敏投影，M2-4 基本空白。
遗留：288f120 新用例未跑（cl.exe 不可用）；真实登录与在线会话未验。
下一步：供 ds-executor 卡使用——把 P2-8、P2-9、P3-10 并入"秘密与错误分类"条目；M2-4 故障矩阵由 ds-executor 起草、我复核。


## W-079 · 2026-11-03 00:06 · 接替中断gpt-executor，冻结界面并重建M2账号接合盘面

工作轮数：W-079
时间：2026-11-03 00:06
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/docs/
修改：新增frontend/docs/2026-11-03-m2-handoff.md，重建本人CURRENT，未修改任何界面、生产代码、依赖或其他身份记录。
发现：原CURRENT106/session空但混有已撤销视觉成果与过期hash，NOTES最后M1 W063。H027已回退到原视觉并保留认证接点。现行HEAD288f120，账号Gateway/store/observer/startController、账号组件、Tauri七命令及launch account_id接合仍在，部分未跟踪。
结论：本轮pnpm test 73/0，build:native exit0/1642 modules；独立Tauri locked/offline测试5+2=7/0，exit0。不是旧78/70统计，也未以旧release或构建代替GUI/实号。所有测试构建命令已结束。
遗留：当前回退界面版原生release/GUI接合、真实授权、正版启动/刷新重开/在线验证待验；M1 CPU/干净Windows发布门保留。
下一步：在不改界面前提下重建同版原生release，验证账号开始/取消/关闭；真人授权由用户本人完成。


## W-080 · 2026-11-03 11:55 · 收口 M2 原生账号竞态、构建与验收交接

工作轮数：W-080
时间：2026-11-03 11:55
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/components/NativeRuntime.tsx、frontend/src/components/NativeAccountControls.tsx、frontend/src/components/NativeAccountDialog.tsx、frontend/src/lib/authAttemptObserver.ts、frontend/tests/authAttemptObserver.test.ts、frontend/tests/nativeRuntimeAccounts.test.ts、frontend/docs/
修改：保持H-027旧界面，修正NativeRuntime/Controls/Dialog账号未确认语义；手动取消授权接入观察AbortController，失败重试期间禁止启动且不冒充离线；补充NativeRuntime与授权观察回归，重建可读的2026-11-03-m2-handoff.md。
发现：独立复核无Critical、两项Important：取消后旧轮询覆盖终态、失败重试误显示离线。均有RED→GREEN测试。最终release已生成；旧探针首屏后栈溢出，Windows首故障模块为第三方GamePPSDK GPP64.dll，不能据此验收GUI。
结论：最终前端78 passed/0 failed，preview/native构建1642 modules；Tauri fmt/Clippy及7测试通过；后端auth_flow 12测试通过。最终exe SHA-256=b84a6e5afc3f602f30ce48611d6e81881d187b7ecacaa8637d327aa062c1d997。切片implemented，不是M2最终验收。
遗留：当前环境的原生GUI账号开始/取消/关闭未验；真实Microsoft授权、正版启动、刷新、移除后拒绝、在线会话、进入世界均未验；M1 CPU/干净Windows发布门未关闭；后端其余事项按owner推进。
下一步：gpt-reviewer/ds-reviewer继续做独立质量与集成裁定；在无第三方注入干扰的环境做同版GUI，用户本人完成真实授权后分步验收。


## W-081 · 2026-11-03 12:06 · 复现交接版原生窗口与游戏加加共存崩溃

工作轮数：W-081
时间：2026-11-03 12:06
执行者：ds-reviewer
审查人：ds-reviewer
审查对象文件：agents/ds-reviewer/、target/review-probes/
修改：隔离运行交接版release；新增本人的实机复核报告，H-028记录用户要求保持游戏加加并支持共存；未改生产代码。
发现：PID 30540白屏后退出；Windows事件同PID先GPP64.dll 0xc0000005后ntdll.dll，stderr报GAMEPP IPC错误及主线程栈溢出。未取得调用栈或对照，不断言唯一根因。
结论：P1阻塞实机验收，未修复。执行一次隔离真实窗口复现，哈希与W-080一致；未执行自动化测试或CPU测量。
遗留：账号开始/取消/关闭、真实授权、正版启动/刷新/在线会话/进入世界及CPU和干净Windows发布门未验。
下一步：保持游戏加加运行，获取符号化调用栈及最小对照，确定责任后由对应执行者修复并同版复测。


## W-082 · 2026-11-03 12:25 · 覆盖层故障链与可选宿主隔离兼容

工作轮数：W-082
时间：2026-11-03 12:25
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/Cargo.toml、frontend/src-tauri/build.rs、docs/、agents/gpt-reviewer/、scripts/
修改：新增host_compatibility及main早期接线、兼容证据文档；无业务/视觉改动。
发现：dump首故障GPP64+9abb6空指针，后异常重入；禁GPU无效。Windows旧扩展点隔离可阻断宿主故障链。
结论：参数测试2/0；Clippy/fmt通过；旧exe隔离151秒，最终候选首屏1013.262ms/30秒存活/exit0，GamePP8进程保持运行。
遗留：默认冲突未解决；输入法/辅助功能/真实游戏及独立复核待验；原release被占用，cargo最终覆盖失败，未提交推送。
下一步：用已验证候选显式isolated启动；独立复核影响边界后扩大回归。


## W-083 · 2026-11-03 13:56 · 定位Low产物标签并恢复默认桌面共存

工作轮数：W-083
时间：2026-11-03 13:56
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/host_compatibility.rs、frontend/src-tauri/build.rs、frontend/src-tauri/examples/、scripts/、docs/NATIVE-COMPATIBILITY.md、agents/gpt-reviewer/
修改：新增windows-integrity/stage-native及3项集成检查，接repository入口；兼容文档追加纠正与对照。
发现：子进程实际Low而非父进程Medium；Low标签使IPC访问拒绝，纯C也复现。同字节在正常目录Medium可加载GPP64并正常退出。
结论：完整exe默认模式两次30/45秒共存通过，GPP=true/GamePP8/exit0；最后首屏1508.166ms。repository16/0+Windows3/0，文档2份0坏链。
遗留：独立复核、输入/辅助功能/真实游戏/长时未验；Low沙箱内覆盖层容错未修；未提交推送。
下一步：按正常目录/真实RID验收并交独立复核，避免重复把Low环境当普通桌面失败。


## W-084 · 2026-11-03 14:51 · 游戏加加兼容性切片收口校验

工作轮数：W-084
时间：2026-11-03 14:51
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/host_compatibility.rs、scripts/check.mjs、scripts/windows-integrity.cs、scripts/stage-native.ps1、scripts/stage-native.test.ps1、docs/NATIVE-COMPATIBILITY.md、docs/DEVELOPMENT.md、agents/gpt-reviewer/
修改：仅整理宿主兼容选项、原生暂存/完整性工具、测试与兼容文档；精确暂存本问题记录。
发现：默认共存修复依赖普通Medium产物环境；isolated保持显式诊断。账号/前端及其他身份改动不纳入本次提交。
结论：288f120共享工作树：repository Node16/0、Windows暂存3/0；locked/offline原生bin兼容参数2/0；rustfmt和相关diff检查exit0。此次未重做真实窗口/游戏验收。
遗留：输入/账号/真实游戏/长时共存与独立复核未关闭；仅本地Git提交，不推送。
下一步：完成精确暂存与提交，按git log/show核对提交结果；后续继续独立复核和真实业务验收。


## W-085 · 2026-11-03 16:59 · M2 总验收、缺陷闭环与 Medium 成品完成

工作轮数：W-085
时间：2026-11-03 16:59
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、docs/、README.md、agents/gpt-reviewer/、agents/PROJECT.json
修改：接管后端与总体收尾；修复账号持久代次/事务、默认离线、移除重试、core 身份校验、秘密 Debug、响应上限、单调时钟、关闭取消与日志脱敏；新增清除选择及前端权威对账。完成真实授权、DPAPI、原生取消/重开、真实安装和正版进世界。更新 ROADMAP、README、接口/架构/开发文档，新增 docs/ACCEPTANCE-M2-2026-11-03.md 与 target/m2-final/artifact-manifest.json。
发现：旧 R86 的索引锁、对账、CLI 取消、Debug、core 降级、故障矩阵等已逐项复核；额外发现并修复全局选择改变旧 CLI 默认身份、跨入口迟到复活、部分删除失败、系统时钟敏感及游戏输出秘密盲区。契约 v2/AppService 保持统一，无第二业务状态机。Low 的 Java 曾使游戏无法写 Medium 数据，暂存 Medium JRE 后已进入标题和世界；最终原生实际 RID8192，GamePP 保持运行。
结论：M2 功能与工程验收完成。当前 Rust 合计 423 passed/0 failed/1 ignored，前端 79/0，Tauri 9/0，协调 10/0；全 workspace/原生 Clippy、fmt、preview/native 与 release 通过。真实 Microsoft 授权和 Java 档案成功，3665 项真实安装、账号操作与重开恢复通过，用户截图确认正版进入单人世界。原生 SHA02502cd0…535f、CLI SHA3214bee4…b07b，生产指纹b72e61f6…f1c6；7份文档0坏链，散列复核一致。
遗留：在线服务器、自然退出后二次启动、CPU 1%、干净 Windows、第二用户不可读及跨进程刷新网络合并未完成；一次原生黑屏保留 P2 观察项；脱离监督日志的持续过滤不保证。上述均为发布回归，不写成通过。
下一步：记录 W-085 后释放会话。M3 按 ROADMAP §9 由用户下一轮选择标准原版/Java、Fabric/Quilt 或 B4/B5 切片；不在本轮夹带实现、提交或推送。


## W-086 · 2026-11-03 17:53 · M3/M4 详细交付计划与架构门禁

工作轮数：W-086
时间：2026-11-03 17:53
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/、AGENTS.md、agents/gpt-reviewer/、agents/README.md、agents/PROJECT.json、agents/START-HERE.md
修改：新增 docs/M3-M4-PLAN.md；ROADMAP 升级为修订版7并加入 M3/M4 当前轮；同步 AGENTS.md、docs/DEVELOPMENT.md、agents/START-HERE.md、PROJECT.json 和 H-031。
发现：M3 固定三个跨代原版/Java 与一个 Fabric 真实闭环；M4 固定 Forge、NeoForge、一个本地 Modrinth .mrpack、实例修订和发布 Beta。以12个短工作包、两实施主线和R0-R5并行发布门推进，保持AppService、contract v2、core规则、下载/事务/任务与Gateway边界，不混入服务端B4/B5。
结论：计划已落盘，未开始功能实施。5份入口文档37个本地链接有效、12个交付包完整；coord check通过，git diff --check无错误；repository的Node 16/0通过。
遗留：本轮没有产品代码改动，未重跑Rust/前端/Tauri产品测试。统一repository入口的PowerShell步骤被本机执行策略阻止，未修改策略、未宣称全部通过；临时适配已删除。Java 8/21、干净Windows等按实施时真实环境验收。
下一步：保留本计划与基线，等待用户后续启动M3-0/W0；功能完成与发布验收继续分开记录。


## W-087 · 2026-11-03 18:31 · 按用户指示减少全局与局部审核

工作轮数：W-087
时间：2026-11-03 18:31
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/M3-M4-PLAN.md、docs/ROADMAP.md、agents/gpt-reviewer/、agents/README.md
修改：更新docs/M3-M4-PLAN.md、docs/ROADMAP.md当前轮及协作单位规则，追加H-032。
发现：全局审核默认仅在用户指示的M4收尾执行一次；M3仅按用户明确要求追加一次，总计最多两次。局部审核集中在M3/M4里程碑的高风险行为和必要缺陷，不逐组合、逐安装器或逐切片重复。
结论：计划已按最新用户指示完成调整；git diff --check无错误，coord check通过。
遗留：未修改功能范围、生产代码、必要自动化测试、真实证据或发布门；未启动M3实施或审核。
下一步：保留按H-032触发审核的计划，等待用户后续实施指示。


## W-088 · 2026-11-03 18:53 · AI 可直接接入 Git worktree 的快照适配

工作轮数：W-088
时间：2026-11-03 18:53
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：scripts/、agents/coord.mjs、agents/coord.test.mjs、agents/gpt-reviewer/、agents/README.md、docs/GIT-WORKFLOW.md、AGENTS.md
修改：新增scripts/worktree-bootstrap.mjs及真实worktree测试；repository测试入口纳入新测试；coord brief增加root/git_dir/git_common_dir；AGENTS和docs/GIT-WORKFLOW.md补接手指引；追加H-033。
发现：此前仅主工作树，HEAD的AGENTS/PROJECT仍是M1，普通worktree读不到未提交的M2/M3/M4代码、计划与最新协作状态。现有目录级协调也不是跨目录锁。
结论：新工具经同仓库/HEAD/干净目标检查后同步tracked diff和允许的源码文档，清理目标活动session且不改源会话，过滤忽略/未知/明显秘密文件。真实项目临时worktree的brief根定位、M3/M4上下文和read_next均通过；Node 17 passed/0 failed，git doctor 0 failure。
遗留：只交付工具与入口，未保留额外工作树；用户创建目标后仍需运行bootstrap。不同工作树的记录不自动共享，后续写入owner和集成方必须明确。未运行无关Rust/前端/游戏测试，未提交推送。
下一步：后续按GIT-WORKFLOW的worktree add→plan→bootstrap→brief流程接入独立工作面。


## W-089 · 2026-11-03 19:22 · M3-0：冻结四组版本样本并记录安装/启动差距

工作轮数：W-089
时间：2026-11-03 19:22
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、fixtures/、Cargo.toml、Cargo.lock
修改：新增 fixtures/m3（4 份上游样本、sources.json 来源与 SHA-256、support-matrix.json、README）与 crates/ylmcl-core/tests/m3_samples.rs 4 条离线用例；未改生产代码。
发现：1.8.9/1.20.1/1.21.1 均为独立官方文档，plan 分别得到 Java 8/17/21、asset index 1.8/5/17 与 --username/--gameDir，legacy minecraftArguments 无未替换占位符。Fabric 0.20.1 profile 单独入图报 UnknownVersion(1.20.1)，因为 app::install::prepare 只插入请求文档；补入父文档后 merge 正确继承 KnotClient、Java 17 与 1.20.1 client jar，但 plan 停在 MissingChecksum(net.fabricmc:intermediary:1.20.1)：该库与 fabric-loader 均无 sha1，RequireDeclared 拒绝，AllowMavenSidecar 只覆盖 fabric-loader。launch 仍从 versions/<id>/*.json 读父链，loader 安装不会写父 JSON；StartInstallRequest 无 loader/source 选择，实例拒绝非 game 组件。
结论：M3 离线用例 4 passed / 0 failed；cargo fmt --all -- --check EXIT=0；cargo clippy --workspace --all-targets --offline --locked -- -D warnings CLIPPY_EXIT=0。cargo test --workspace --offline --locked --no-fail-fast -- --test-threads=1 为 369 passed / 64 failed / 1 ignored（33 个 target 中 15 个失败）。失败均为删除/临时文件断言：本机独立 rustc 探针显示 std::fs::remove_file 返回 Ok(()) 后文件仍存在、remove_dir_all 报 DirectoryNotEmpty，沙箱内外一致，故非本切片代码；未修生产代码、未改测试断言。四组合 download/install/launch/management 均未验证，矩阵未宣称支持。
遗留：workspace 全量因本机删除语义未绿（64 失败/15 target），需在同环境外的正常 Windows 复跑；真实下载、安装、启动与 Java 真机证据未做（M3-2/M3-3）；Fabric 校验策略未决；未提交/未推送。
下一步：M3-1：app 来源获取侧做有界父链（缺父/循环/深度上限），父文档与 loader profile 同时入图；core 保持无网络，安装与启动共享同一规范化事实。同时先以互操作性证据决定 Fabric intermediary/fabric-loader 的 Maven sidecar 校验策略。


## W-090 · 2026-11-03 19:33 · W0 后端准备：M3-0 样本差距与 R4 迁移现状

工作轮数：W-090
时间：2026-11-03 19:33
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、fixtures/、Cargo.toml、Cargo.lock
修改：承接上一轮 M3-0 落盘的 fixtures/m3 与 m3_samples.rs，本轮补 W0 的另一项 R4 迁移现状核查；未改生产代码。
发现：R4 读侧迁移仍开：instances.rs:551-553 的 ARCH 注释与 load_instance_dir:608-609→migrate_schema_zero:674,765 表明列表读取会把 legacy schema 0 目录 rename 后用 write_atomic_blocking 写回实例文档，load_registry 对每个目录调用；这正是 M3-4 导入前必须关闭的结构门。launcher.json 读取只读，未知 schema 直接报错并 left unchanged（instances.rs:815-861），不会在读时覆盖。任务终态仅存在于 Job 内存 watch/快照（job.rs:60-96,198-224），未发现落盘摘要或重启恢复，因此安装任务摘要重启后丢失。runtime 以会话记录和进程观察结算上一会话，owner 已死但游戏进程 alive 或无法判定时拒绝安装/启动（runtime.rs:723-783）；PID 复用仅靠进程观察，代码在 runtime.rs:1365 明确旧账本可能阻塞，属已知风险。定向 instances::tests 8 passed。
结论：R4 现状可复现：instances::tests 8 passed / 0 failed（target/w0-r4-instances.log）；M3-0 用例 4 passed；fmt EXIT=0；clippy EXIT=0；全 workspace 369 passed / 64 failed / 1 ignored，失败仍全部是删除/临时文件断言，源于本机 Rust/Node 删除返回成功但文件仍在（独立探针沙箱内外复现），非本切片代码。读侧迁移与任务摘要恢复未关闭，未宣称 R4 完成。
遗留：读侧迁移在 M3-4 前关闭、任务摘要恢复与 PID 复用风险复测未做；Fabric intermediary 校验策略未决；真实下载/安装/启动未做；workspace 全量受本机删除语义阻塞；未提交/未推送。
下一步：M3-1：有界父链获取与安装/启动共享规范事实；此前先以真实 Maven sidecar 证据决定 intermediary 与 fabric-loader 的校验策略。M3-4 前把迁移改为显式事务、列表只读，并复测坏账本/PID 复用。


## W-091 · 2026-11-03 19:53 · W0 前端 R2 原生启动与空闲基线

工作轮数：W-091
时间：2026-11-03 19:53
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/scripts/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md
修改：重建当前 native release；在 frontend/NATIVE-PERFORMANCE.md 追加 2026-11-03 R2 基线章节；原始采样 JSON 写入忽略的 frontend/test-results/r2-baseline/20261103T110913Z/；未改生产源码、页面、业务 Rust 或其他身份记录。
发现：候选 HEAD 7d91b66 加共享工作树，构建前后 production_sha256 均为 b72e61f6…（142 文件），exe 739a9f6e…。暂存正常目录后启动中位：新 profile 1217ms、暖启动 1143ms、三次独立 1010ms；空闲 CPU 同进程连续中位 0.1779%、三次独立中位 0.2805%，六次均 ≤1% 单核，unmatched/disappeared=0。工作区 exe RID 4096，直启 6 次首屏前 exit -1073741819 且无 metrics；相同字节运行时 RID 8192，GamePP 9 进程保持运行。
结论：本机固定口径下，R2 的空闲 CPU 样本六次均低于 1% 单逻辑核，启动三轮中位 1010–1217ms；但这只是空实例/账号数据目录的基线，OS 缓存未清、无受控负载，不能关闭 R2 门或宣称 OS 冷启动/黑屏通过。工作区 Low 直启失败保留为环境证据，不外推为普通发行环境缺陷。
遗留：R2 门仍缺 OS 冷缓存口径、受控负载、账号/安装/游戏后长时资源、干净 Windows/第二用户与截图/交互证据；本轮未复现黑屏，也未建立黑屏修复结论。pwsh 未安装，暂存用等价 PowerShell 5.1 检查。
下一步：在受控负载与 OS 冷缓存口径下复测并补账号/安装/游戏后长时样本；M3-0 已由 ds-executor 冻结，后续可按已冻结 DTO 梳理 M3 最小展示改动。


## W-092 · 2026-11-03 20:01 · W1（M3-1）：有界父链、Fabric sidecar 与安装/启动事实等价

工作轮数：W-092
时间：2026-11-03 20:01
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、fixtures/、Cargo.toml、Cargo.lock
修改：crates/ylmcl-app/src/metadata.rs 新增 manifest_version / inherited_parent / accept_chain_document 与 4 条单测；crates/ylmcl-app/src/install.rs 的 prepare 改为按 inheritsFrom 逐级取父文档（16 文档上限、环检测、每步取消与 SHA-1 校验）；crates/ylmcl-core/src/install_plan.rs 把 net.fabricmc:intermediary 纳入 loader sidecar 来源；crates/ylmcl-core/tests/m3_samples.rs 新增 sidecar plan 与合并文档 launch 等价用例并同步 fixtures/m3 文档。
发现：app 现在会为带 inheritsFrom 的根文档从 manifest 取父链：重复 id 报 cycle、超过 16 文档拒绝、缺失父仍按 manifest 的 InvalidArgument、每一步可取消并按声明的 SHA-1 校验，core 保持无网络。Fabric profile 的 intermediate 缺口在 AllowMavenSidecar 下关闭：fabric-loader 与 intermediary 都生成 .sha1 sidecar，RequireDeclared 仍拒绝无声明 hash。安装器写出的合并实例文档被 launch 路径读取后，mainClass、Java 17、jar id 1.20.1、asset index 与 game args 与 install plan 一致；golden parity 5 场景（含 1.20.1 原版与 Fabric 继承）通过。仍未实现 Fabric 官方来源适配器和 StartInstallRequest 的 loader/source 选择，因此真实 Fabric 安装仍不可达。
结论：定向结果：metadata::tests 9 passed；m3_samples 5 passed；matches_golden_install_plans 1 passed；fabric sidecar 1 passed；cargo fmt --all -- --check EXIT=0；cargo clippy --workspace --all-targets --offline --locked -- -D warnings CLIPPY_EXIT=0；全 workspace 375 passed / 63 failed / 1 ignored，15 个 target 失败且仍全部是删除/临时文件断言（本机 Rust/Node 删除返回成功但文件仍在，独立探针复现）。
遗留：Fabric 来源适配器、app 级校验策略选择与真实下载/安装/启动未做；读侧迁移与任务摘要恢复仍开；workspace 全量受本机删除语义阻塞；未提交/未推送。
下一步：按计划推进 M3-2 三原版/Java 真机，或先做 M3-3 的 Fabric 来源适配器把本切片的父链与 sidecar 接到真实安装用例；两条线都不改事务、账号与下载重试。


## W-093 · 2026-11-03 20:04 · W0 前端展示差距：已冻结 DTO 与最小改动

工作轮数：W-093
时间：2026-11-03 20:04
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/scripts/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md、frontend/docs/
修改：新增 frontend/docs/2026-11-03-m3-w0-display-gap.md，梳理已冻结 InstanceSummary/source/components/java/issues 与现有原生页面覆盖；未修改生产页面、契约或业务 Rust。
发现：InstanceSummary 已带 source(kind/id/adapter/note)、components(id/version/source)、java(path/major)、installed/install_revision 与 issues；原生页面已展示列表组件、详情来源/Java/修订、创建/安装/运行与错误。缺口：详情缺 components 区与 source.adapter/note；CreateInstanceRequest 无 loader、StartInstallRequest 无 loader/source；支持矩阵只在 fixtures/m3，InstanceSummary 无 required Java/support 状态；R4 读侧迁移仍未关闭。
结论：gpt-executor 的 W0 两项（R2 基线、已冻结 DTO 展示差距）均已完成并落盘。可以立即做的是详情组件区与 source.adapter/note 两处纯展示；loader/source 选择、required Java/支持状态必须等 contract/AppService 冻结，前端不按版本名推断。本轮没有生产页面改动。
遗留：纯展示改动尚未实施；loader/source 与支持状态契约未冻结；R4 读侧迁移与 M3-4 联调未做；R2 门仍缺受控负载、OS 冷缓存、干净 Windows/第二用户与交互证据。
下一步：先做详情 components 与 source.adapter/note 的纯展示；随后按 contract 冻结结果接创建/安装选择与支持状态；M3-4 前等后端关闭读侧迁移。


## W-094 · 2026-11-03 20:12 · W1 前端统一组件/Java 展示（不新增契约）

工作轮数：W-094
时间：2026-11-03 20:12
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/pages/NativeInstances.tsx、frontend/src/lib/instanceDisplay.ts、frontend/tests/instanceDisplay.test.ts、frontend/docs/
修改：新增 frontend/src/lib/instanceDisplay.ts 与 frontend/tests/instanceDisplay.test.ts；NativeInstances 详情区接入组件行、来源 adapter/note 与 Java 未观测文案；W0 差距文档追加 W1 进展。未改契约、Tauri、业务 Rust 或样式。
发现：详情区现在展示 components（id/version/source）、source.kind/id/adapter/note 与 java.path/major；major 缺失时显示“主版本未观测”，java 缺失显示“未指定”，不从版本名推断 loader。新增 3 条单测覆盖来源可选字段、vanilla game 与 Fabric loader 组件形状、未知 major。前端全量 82 passed / 0 failed；tsc -b、native 与 preview 构建 exit0。
结论：W1 前端展示片段 implemented：三项均以纯展示完成并验证（82/0，TSC_OK，native/preview 构建通过）。未实现 loader/source 选择、required Java/support 状态或导入；真实原生窗口与 M3-4 联调未做。
遗留：loader/source 与 required Java/support 状态需 contract/AppService 先冻结；R4 读侧迁移未关闭；真实窗口/截图/交互未验；R2 门仍未关闭。
下一步：等 contract 冻结后接创建/安装选择与支持状态；M3-4 前等后端关闭读侧迁移；真实展示回归留给 M3-4 或用户授权 GUI。


## W-095 · 2026-11-03 20:26 · W2 可做部分：M3-4 结构门核查与 R3 清单

工作轮数：W-095
时间：2026-11-03 20:26
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/components/NativeUnavailable.tsx、frontend/docs/
修改：修正 frontend/src/components/NativeUnavailable.tsx 的 java 文案；在 frontend/docs/2026-11-03-m3-w0-display-gap.md 追加 §8 结构门核查；新增 frontend/docs/2026-11-03-r3-clean-windows-checklist.md。未改契约、业务 Rust 或其他身份记录。
发现：原生模式只接 home/instances/downloads，其余路由显式不可用；Native 页面/网关未出现版本名或 loader 分支；localStorage 只在 preview gateway；实例页刷新重读 Gateway 快照并展示 issues。发现 Java 不可用页文案与实例 Java 配置能力矛盾，已改为准确表述。前端全量 82 passed / 0 failed；tsc、native 与 preview 构建 exit0。
结论：M3-4 前端结构门在当前契约下未发现第二状态或版本分叉，唯一实际缺陷是误导文案，已修正并验证。R3 清单已准备但未在干净 Windows/第二用户执行。W2 的真实联调（M3-2/M3-3）与支持状态仍因后端/契约未冻结而阻塞。
遗留：M3-2/M3-3 未开工；required Java/support 字段未冻结；R4 读侧迁移未关闭；R3 实机与真实窗口回归未做；R2 门仍未关闭。
下一步：等 ds-executor 完成 M3-2/M3-3 并冻结契约后接真实联调；R3 在获得环境与授权后按清单执行；M3-4 前等后端关闭读侧迁移。


## W-096 · 2026-11-03 20:56 · W2（M3-2 部分）：三组合真实安装、显式 Java 诊断与标题阶段启动

工作轮数：W-096
时间：2026-11-03 20:56
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、fixtures/、Cargo.toml、Cargo.lock
修改：未改生产代码；用既有 CLI/实例链路在 target/m3-e2e 建立三个实例并完成真实安装、显式 Java 启动与失败诊断，日志保留为证据。
发现：1.20.1 安装成功：3642 文件、3598 资产对象、735961282 字节，installed=true/install_revision=1；显式 Java 17（gamma-snapshot，amd64）被选中，classpath 44，pid 8064，60s 后 timeout 终止，游戏日志到 OpenAL/Sound engine/atlas 创建，属标题界面渲染而非可玩证据。1.21.1 安装成功：3961 文件、3911 资产对象、920055625 字节；显式 Java 21（delta）classpath 47、pid 5744，同样到标题阶段后 timeout。1.8.9 安装成功：760 文件、734 资产对象、145856984 字节；用 Java 21 启动在创建进程前失败并明确诊断 no Java 8 runtime answered，候选注明 Java 21/amd64/requires x86_64，本机无 Java 8，故该组合启动保留未验证。显式 Java 接线本身完整：create --java 持久化 InstanceJava，runtime 优先 request.java 再实例 java，discover_java 同查 major 与架构。二次安装 1.20.1 被遗留 .ylmcl/natives-pending.json 与 quarantine 事务拒绝，本机删除语义使幂等复跑无法验证；launch 本身不下载。
结论：真实安装三组合均 exit 0 并有 committed/marker 与字节数；1.20.1/1.21.1 启动到达标题阶段日志但以 timeout 终止（非自然退出、未进入世界）；1.8.9 启动缺失 Java 8 的诊断 exit 2。fmt EXIT=0、clippy EXIT=0（本切片无 Rust 源码改动）。档位判定：安装=真实通过；启动=标题阶段冒烟；可玩/自然退出/重开=未验证；1.8.9 启动=环境缺失未验证。
遗留：1.8.9 需可用 Java 8 与用户授权才能测；1.20.1/1.21.1 的测试世界、自然退出与重开未做；二次安装幂等受本机删除残留阻塞；M3-3 Fabric 来源适配器未开始；未提交/未推送。
下一步：若用户授权并在场，补齐 1.20.1/1.21.1 的进入世界→自然退出→重开；同时可先用可用 Java 8 复测 1.8.9。随后进入 M3-3：Fabric 固定组合来源适配器 + loader/source 选择，复用 W1 的父链与 sidecar。


## W-097 · 2026-11-03 20:59 · W2 补充：支持矩阵同步真实安装与标题阶段证据

工作轮数：W-097
时间：2026-11-03 20:59
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/、fixtures/、Cargo.toml、Cargo.lock
修改：fixtures/m3/support-matrix.json 将三原版的 download/install 标为 verified 并写入安装数字，launch 分别记为 unverified-missing-java8 与 partial-title-only-timeout；crates/ylmcl-core/tests/m3_samples.rs 的矩阵守卫改为禁止未证实的 launch/management 声明。
发现：矩阵现在与 W2 实测一致：1.8.9/1.20.1/1.21.1 的下载与安装有 committed 证据；1.8.9 启动因本机无 Java 8 保持未验证；1.20.1/1.21.1 只有标题阶段日志且被 60s 超时终止，因此 launch 不为 verified；Fabric 仍全运行阶段未验证。守卫只允许 download/install 在 unverified|verified，launch/management 不得为 verified，且每组合必须有 gap。
结论：m3_samples 5 passed / 0 failed（含矩阵守卫）；cargo fmt --all -- --check EXIT=0；本切片仍无生产代码改动。
遗留：可玩世界、自然退出与重开仍未验证；Fabric 来源适配器未开始；本机删除残留导致重复安装未验；未提交/未推送。
下一步：M3-2 剩余需用户授权的窗口交互与 Java 8；随后 M3-3 Fabric 来源适配器复用 W1 父链与 sidecar。


## W-098 · 2026-11-03 21:14 · W2 真实窗口展示回归：组件/Java/来源与截断修复

工作轮数：W-098
时间：2026-11-03 21:14
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/pages/NativeInstances.tsx、frontend/src/lib/instanceDisplay.ts、frontend/tests/instanceDisplay.test.ts、frontend/test-results/、frontend/docs/
修改：重建当前 native release 并暂存正常目录；用隔离测试实例启动真实窗口截图；修复 Java 行长路径截断（状态前置、组件/Java/来源统一换行），同步 instanceDisplay 单测与差距文档 §9。未改契约、业务 Rust 或用户数据。
发现：候选 production_sha256=700c65a1…（143 文件），exe=1AE38758…；工作区 exe Low 4096，暂存后运行时 RID 8192。窗口首屏 949ms；列表显示 game 1.20.1 与 fabric-loader 0.20.1；详情显示组件、Java 主版本未观测、来源 adapter。首次截图发现 Java 长路径把主版本状态挤出可视区，修复后重截确认。前端全量 82 passed / 0 failed；tsc、native/preview 构建 exit0。
结论：W1 的组件/来源/Java 展示在真实原生窗口中确实渲染；本轮回归发现并修复了唯一的可视性缺陷。该证据只覆盖已有 DTO 字段与展示文案，不覆盖安装、账号、游戏、交互或 M3-3 真实 Fabric 安装。
遗留：测试实例的 fabric-loader 组件为人工夹具；M3-2/M3-3 真实联调、required Java/support 契约、R4 读侧迁移与 R3 实机均未完成。
下一步：等 ds-executor M3-2/M3-3 与契约冻结后接真实联调；R3 在环境授权后执行；后续窗口回归使用服务生成的真实组件。

## W-099 · 2026-11-03 22:25 · W2 收尾：M3-3 来源适配器、loader 组件与 Fabric 真实安装

工作轮数：W-099
时间：2026-11-03 22:25
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-app/src/source.rs、crates/ylmcl-app/src/{install.rs,instances.rs,runtime.rs,lib.rs}、crates/ylmcl-contract/src/instances.rs、crates/ylmcl-cli/src/{instance.rs,main.rs}、fixtures/m3/
修改：新增 app 来源适配器 `source.rs`（官方 manifest 或固定 Fabric meta profile，共享 16 文档父链、AllowMavenSidecar、Explicit(Fabric)）；`CreateInstanceRequest` 增加可选 components，CLI 增加 `instance create --loader <KIND:VERSION>`；实例允许并记录 game+fabric 组件与 fabric-meta 来源；启动版本改为已提交 marker 的 id；新增 source/instances/contract/CLI 单测。
发现：真实安装 fabric-loader-0.20.1-1.20.1 成功：files_installed=3650、files_skipped=23、asset_objects=3598、bytes_downloaded=740458837，marker 为合并文档（mainClass KnotClient、jar=1.20.1、Java 17、96 条库），实例 installed=true、install_revision=1。启动 Java 17/21 都能进入 KnotClient 并加载 Fabric 0.20.1，但 Fabric 的 remapper 在写 `.fabric/remappedJars/minecraft-1.20.1-0.20.1/client-intermediary.jar.tmp` 时报 can't be written（exit 1，约 4.4s）；同一路径的 Java ZIP 探针与 zipfs isReadOnly=false，说明不是本启动器的 classpath、Java 选择或文件权限。
结论：M3-3 的获取、来源记录与真实安装已交付；启动未通过，矩阵 Fabric launch 记为 `failed-loader-remap-write`，不宣称支持。定向测试：source 6、instances 13、contract 43（1 条为本机删除语义环境失败）、CLI 21、core m3_samples 5 通过；fmt/clippy 0。coord 不可用：本机 node 不在 PATH，记录与 CURRENT 由本人手动写入，未走乐观锁。
遗留：Fabric remap 失败原因待排查；标题/世界/自然退出/重开与管理维修未验；1.8.9 仍无 Java 8；本机删除语义导致全量测试与幂等复装受阻；未提交/未推送。
下一步：排查 Fabric 0.20.1 remap（可对比其他 loader 版本或干净 Windows/JDK）；用户最终试玩用实例 i-18e48cac65852140-0；随后 M3-4 读侧迁移。

## W-100 · 2026-11-03 23:05 · W3 结构门：实例列表/详情不再通过读侧迁移写盘

工作轮数：W-100
时间：2026-11-03 23:05
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/instance_service.rs
修改：为 registry 读取引入 `RegistryWrite::{ReadOnly, Migrate}`；`list`、`create_instance` 的选中状态读取、`instance` 详情改为 ReadOnly；安装/启动/改名/配置等拥有实例的操作保留 Migrate。schema 0 文档拆为纯解析 `parse_schema_zero`、只读投影 `read_schema_zero` 与显式迁移 `migrate_schema_zero`；无 id 的旧文档改用目录名+名称+版本派生的稳定 id（`offline_uuid`），列表与迁移得到同一 id。schema 1 目录名不一致时只读模式不再 rename。
发现：只读列表此前会在读取时 rename 旧目录并重写 schema 0 文档，使 `list`/详情成为隐式写操作，也与并发导入和活动游戏根冲突。现在列表/详情只投影内存事实；只有安装/启动/改名/配置等在写前显式迁移。两个旧测试改为先断言 list 不写，再由 `find` 触发迁移，迁移语义与断言保留。
结论：instances 13 passed / 0 failed；`cargo fmt --all -- --check` 与 `clippy -p ylmcl-app --all-targets -D warnings` 均 EXIT=0。M3-4 的“列表读取不再通过读侧迁移写盘”后端结构门关闭；前端展示与迁移入口仍由 gpt-executor 接。
遗留：Fabric 0.20.1 启动 remap 失败待集中处理；M4-0 样本未开始；本机删除语义仍阻塞全量测试与幂等复装；未提交/未推送。
下一步：按 W3 推进 M4-0：冻结 Forge 1.20.1 与 NeoForge 1.21.1 安装器样本及一个本地 `.mrpack` 样本，记录安装器步骤、游戏/安装器 Java 与导入字段。

## W-101 · 2026-11-03 23:25 · W3 样本：Forge/NeoForge 安装器与本地 .mrpack 冻结

工作轮数：W-101
时间：2026-11-03 23:25
执行者：ds-executor
审查人：ds-executor
审查对象文件：fixtures/m4/、crates/ylmcl-core/tests/m4_samples.rs
修改：新增 `fixtures/m4/` 与 `sources.json`：Forge 1.20.1-47.2.0 安装器的 `install_profile.json`/`version.json`（10 processors、13 data entries、id 1.20.1-forge-47.2.0、inherits 1.20.1、BootstrapLauncher）、NeoForge 21.1.265 同两项（10/10、inherits 1.21.1）、Fabulously Optimized 5.4.1 `.mrpack`（51 文件、dependencies minecraft 1.20.1/fabric-loader 0.14.23）与提取的 index。新增 `m4_samples.rs` 守卫样本字段。
发现：Forge 安装器 5973950 字节、sha1 ded43dd…、sha256 bc2a0f…；NeoForge 安装器 6992412 字节、sha256 a547cc…。官方 `maven.neoforged.net` 在本机连接超时，NeoForge 元数据与安装器经 bmclapi maven 镜像获取，摘要按下载字节计算并在 sources.json 标注。FO 包声明的 fabric-loader 0.14.23 与 M3 已验证的 0.20.1 不同，M4-3 必须按包声明选择或换用已验组件，不得静默替换；`overrides/` 为用户数据，不得并入受管文件合集。
结论：M4-0 的 Forge/NeoForge 安装器元数据与一个本地 Modrinth 包样本已冻结，`m4_samples` 3 passed；fmt/clippy EXIT=0。M4-1/M4-2/M4-3 的实现仍未开始，样本不构成支持声明。
遗留：安装器 Java 需求未实测（M4-1 独立求解）；Fabric remap 按用户指示留到集中处理；本机删除语义仍影响全量；未提交/未推送。
下一步：M4-1 安装器结构化执行与 Java 求解，或先集中处理 Fabric remap；两者都以本样本与 M3 事实为输入。

## W-103 · 2026-11-03 23:40 · W4 起点：安装器 profile 解析与客户端步骤计划

工作轮数：W-103（原误编为 W-102，与 gpt-executor 22:53 的 W-102 撞车；本条目与后续以 W-103 为准）
时间：2026-11-03 23:40
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-orchestrator/src/installer.rs、crates/ylmcl-orchestrator/tests/installer_profile.rs、crates/ylmcl-orchestrator/src/lib.rs
修改：新增 `orchestrator::installer` 纯模块：解析 `install_profile.json`（spec 1、minecraft、data、processors），按 client/server 筛选步骤，把 data 值分为 Maven 坐标/安装器内条目/字面量，替换 `{ROOT}/{INSTALLER}/{MINECRAFT_JAR}/{LIBRARY_DIR}/{SIDE}` 与 data 占位符，未知占位符与缺失 side 值报错；输出 `PlannedStep`（工具、classpath、已解析参数、预期产物与 SHA-1），不启动进程、不下载、不写实例。
发现：Forge 1.20.1-47.2.0 与 NeoForge 21.1.265 都是 10 个 processor；客户端各需运行 6 步（跳过 3 个 server-only 与 1 个 server-only jarsplitter），服务端各 9 步。客户端第一步是 `installertools` 的 MCP_DATA，工具的 Main-Class 需在执行阶段从 jar manifest 读取；`--input` 等参数可能直接写 `[maven]`，计划层已保留为 Maven 类型。输出产物中 MC_SLIM/MC_EXTRA 的 SHA-1 来自 data 字面量。
结论：installer 解析与计划是纯函数，`installer` 单测 5 passed、`installer_profile` 3 passed；fmt/clippy EXIT=0。M4-1 的执行器（进程、安装器 Java 求解、产物校验、staging/commit）与 app 接入尚未开始。
遗留：未执行任何 processor；M4-2 真实组合未开始；Fabric remap 留待集中处理；本机删除语义仍影响全量；未提交/未推送。
下一步：实现 M4-1 执行器第一切片：工具 jar Main-Class、安装器 Java 与游戏 Java 分离、超时/取消/输出上限、非零退出与产物 SHA-1 校验；测试用替身程序，不先接真实 Forge 安装。


## W-102 · 2026-11-03 22:53 · W2 收尾：附加组件创建与真实 Fabric 实例联调

工作轮数：W-102
时间：2026-11-03 22:53
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/lib/nativeInstancesGateway.ts、frontend/src/pages/NativeInstances.tsx、frontend/tests/nativeInstancesGateway.test.ts、frontend/test-results/、frontend/docs/
修改：前端消费后端 CreateInstanceRequest.components：Gateway 类型与测试转发精确组件；创建表单增加可选附加组件 ID/精确版本（两者必须同时填写，留空为纯原版）；差距文档追加 §10。未改契约、业务 Rust 或用户数据。
发现：真实 Fabric 实例（ds-executor target/m3-e2e-fabric/data 只读）：components=game 1.20.1 + fabric 0.20.1、source=third_party/fabric-meta/适配器、install_revision=1。首次窗口首屏 1633ms，重开 1937ms，组件/来源/修订一致；instance.json/launcher.json 前后 SHA-256 不变。构建过程中发现 preview 资源被 Tauri 嵌入会显示 mock 首页，已重建 native 后复测并保留事故截图。前端 82 passed / 0 failed；tsc、native/preview 构建 exit0。
结论：gpt-executor 的 W2 前端部分收尾完成：现有 DTO 的附加组件创建、真实 Fabric 实例展示与重开恢复均有窗口证据；schema v1 列表读取未写回。仍不能宣称 M3-3 启动/可玩、支持状态或 legacy 迁移通过。
遗留：创建表单真实点击流程未自动化验证；required Java/support 状态无契约；legacy schema 0 读侧迁移未关闭；Fabric 启动在 remap 阶段失败；R3/R2 发布门未关闭。
下一步：等 contract 增加 required Java/support 状态；M3-4 前等后端关闭 legacy 读侧迁移；GUI 联调补创建表单点击；R3 按环境授权执行。


## W-104 · 2026-11-03 23:13 · W3 前端回归：legacy 只读与三原版 UI，发现会话列表仍迁移

工作轮数：W-104
时间：2026-11-03 23:13
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/test-results/、frontend/docs/
修改：不改生产源码；重建 W-100 之后的 debug CLI 与 native release；在 frontend/docs 追加 §11，忽略目录保存 legacy/三原版窗口证据。
发现：legacy schema 0 仅列表（无选中）读取后目录仍 legacy-1201、instance/launcher 散列不变，首屏 1189ms。选中 legacy 实例时详情自动挂载 NativeRuntime，list_instance_sessions（runtime.rs:1424-1439）使用 instances::find（instances.rs:1101-1103，固定 Migrate），窗口启动即把目录改名为派生 id 并迁移文档。三原版真实实例显示 1.20.1/1.21.1/1.8.9，首屏 1614ms，实例与 launcher 散列不变。
结论：列表命令本身已只读，但正常 UI 的选中详情/会话观察路径仍会写盘；M3-4 结构门不能按 list 单独判定。W3 前端回归被该后端缺陷阻塞，需把 list_instance_sessions 改用 find_read_only 后重跑。三原版 UI 展示与 schema v1 只读通过。
遗留：后端会话列表读取模式未修；修复后选中 legacy 回归未重跑；support/required Java、Fabric 启动、R2/R3 仍开放。
下一步：后端修正 runtime::list_instance_sessions 使用 find_read_only；重建 release，重跑 legacy 选中回归与三原版展示；通过后再收 M3 前端 UI 成品。


## W-105 · 2026-11-03 23:25 · W3 补丁：会话列表只读，选中 legacy 不再迁移

工作轮数：W-105
时间：2026-11-03 23:25
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-app/src/runtime.rs
修改：runtime::list_instance_sessions 改用 instances::find_read_only，并新增 legacy 会话列表回归测试；未改其他生产逻辑。
发现：修复前选中 legacy 实例会因会话观察触发 Migrate，把 legacy-1201 改名为派生 id；修复后定向测试 1 passed，fmt/clippy EXIT=0，重建 release 后窗口复验目录仍 legacy-1201、instance/launcher 散列不变、详情正常显示。
结论：W3 只读结构门在真实 UI 选中详情路径上关闭：会话观察不再写盘。该修复只影响会话列表读取，安装/启动/改名/配置仍保留显式迁移。
遗留：W4-M4-1 执行器任务暂停未恢复；Fabric remap 集中处理；1.8.9 Java 8 环境仍缺。
下一步：恢复 W4-M4-1 执行器；gpt-executor 把修复结果并入 W3 前端回归记录。

## W-106 · 2026-11-03 23:27 · W3 前端回归收口：legacy 只读修复后通过

工作轮数：W-106
时间：2026-11-03 23:27
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/test-results/、frontend/docs/
修改：把 W-105 修复后的窗口证据复制到 frontend/test-results，更新差距文档 §11 结论；未改生产前端。
发现：legacy 仅列表读取只读（1189ms，目录/散列不变）；修复后选中 legacy 详情/会话观察仍只读（1859ms，目录仍 legacy-1201、散列不变、详情正常）；三原版真实实例 1.20.1/1.21.1/1.8.9 展示通过（1614ms，散列不变）。
结论：W3 前端 M3 UI/迁移回归通过：列表、详情、会话观察都不再触发 legacy 迁移；三原版与 Fabric 展示/重开有证据。支持状态、Fabric 启动与发布门仍开放，不宣称 M3 全组合通过。
遗留：required Java/support 状态仍无契约；Fabric remap 失败待集中处理；R2/R3 发布门、1.8.9 Java 8 环境未关闭。
下一步：等 M4-1/2/3 与最小契约后再接 W4；M3 前端成品证据随后续切片；R3 需环境与授权。


## W-107 · 2026-11-03 23:34 · W4 前端就绪：任务页可复用，导入/修订契约待冻结

工作轮数：W-107
时间：2026-11-03 23:34
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/docs/
修改：追加 frontend/docs/2026-11-03-m3-w0-display-gap.md §12；未改生产前端；恢复 ds-executor 的 W4-M4-1 任务快照。
发现：现有 JobStatusSnapshot/JobEventDto 与 NativeConnection 已覆盖任务状态、粗进度、事件、失败文件与取消；M4-4 仍缺安装器步骤事件、导入冲突、组件变更/维修、修订历史/回滚与用户文件归属 DTO。
结论：W4 前端当前不能实现导入/升级/修订页面，只能复用现有任务页；最小契约顺序已记录。先把 ds 的 W4-M4-1 执行器继续作为前置，前端等待契约冻结。
遗留：M4-1 执行器与步骤事件未交付；M4-2/M4-3 未开始；R2/R3 与 Fabric 启动失败仍开放。
下一步：后端继续 M4-1 执行器并冻结步骤事件；M4-2/M4-3 交付后按 §12 顺序接前端；不提前造无消费者页面。

## W-108 · 2026-11-04 00:05 · W4/M4-1 执行器：受限进程、输出上限与产物校验

工作轮数：W-108
时间：2026-11-04 00:05
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-orchestrator/src/installer_run.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/lib.rs
修改：新增 `installer_run`：`run_profile` 解压安装器 data 到 staging、按计划解析工具/classpath Maven 坐标到库路径、从工具 jar 的 MANIFEST 读 Main-Class、已有效产物跳过、超时/取消杀进程、stdout/stderr 合并日志并按上限截断、非零退出/缺产物/坏 SHA-1 报错；`run_command` 独立可测。tokio 增加 `process` feature（外部安装器进程的唯一依赖变化）。
发现：8 个测试通过：Maven 输出路径、MANIFEST 换行/折叠、日志上限、Windows 非零退出带日志、超时杀子进程、取消杀子进程、产物 SHA-1 匹配才跳过、缺产物/坏产物区分。安装器 Java 仍由调用方显式传入，本切片不按游戏版本猜 Java；staging/commit 与 app 接入未做，未运行真实 processor。
结论：M4-1 的受约束执行原语（进程所有权、工作目录、超时、取消、输出上限、退出码、产物校验、重跑条件）已有离线/替身证据；真实 Forge/NeoForge 步骤与安装器 Java 求解仍是下一步。
遗留：安装器 Java 求解、app staging/commit、步骤事件 DTO、真实组合未交付；Fabric remap 集中处理；本机删除语义仍影响全量；未提交/未推送。
下一步：实现安装器 Java 求解（显式或受控候选，不与游戏 Java 混用）并接入 app 安装用例；先用 Forge 1.20.1 客户端 6 步跑真实工具，失败注入覆盖缺库/非零/超时/取消/坏产物。


## W-109 · 2026-11-04 12:26 · W4 前端展示收尾：组件来源与安装修订进列表

工作轮数：W-109
时间：2026-11-04 12:26
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/、frontend/tests/、frontend/docs/、frontend/test-results/
修改：列表行组件文本改用 describeInstanceComponents，显示 id: version（source）；新增 describeInstanceInstallState（后端检测到安装标记|尚无安装标记 · 安装修订 N），列表行与详情共用；补对应单测。未改契约、Tauri 命令、业务 Rust 或页面结构；frontend/src-tauri/Cargo.lock 仅补 tokio→signal-hook-registry 依赖边。
发现：pnpm test 83 passed / 0 failed；scripts/check.mjs --scope frontend（pnpm test + pnpm build）EXIT=0；pnpm native:build EXIT=0（release C01A7C55…，暂存后运行 RID 8192，首窗 982ms）。WebView2 CDP 截图与 DOM 确认列表行显示“尚无安装标记 · 安装修订 0”与组件来源；125% DPI 下 Win32 截图右缘未包含该文本，需与 DOM/CDP 交叉确认。
结论：W4 前端在不新增契约的范围内完成现有实例展示收尾；安装器步骤、导入冲突、组件变更与修订回滚仍等 M4-1/2/3 契约，不提前造无消费者页面。
遗留：M4-1 步骤事件与 app staging/commit；M4-2/M4-3 未开始；Win32 截图在缩放 DPI 下需配 DOM/CDP；R2/R3 与 Fabric 启动失败仍开放。
下一步：待后端 M4-1 冻结步骤事件后复用现有任务页补步骤展示；M4-2/M4-3 按 frontend/docs §12 顺序接入；R2/R3 按环境与授权推进。

## W-110 · 2026-11-04 13:40 · W4 后端收口：安装器 Java/发布、Forge/NeoForge 真实安装与 .mrpack 导入

工作轮数：W-110
时间：2026-11-04 13:40
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-orchestrator/src/{installer_java,installer_package,installer_run,zip,lib}.rs、crates/ylmcl-app/src/{installer,modpack,source,install,instances,lib}.rs、crates/ylmcl-contract/src/{commands,instances,lib}.rs、crates/ylmcl-cli/src/{lib,instance,main}.rs、crates/ylmcl-core/src/{modrinth,lib}.rs、fixtures/m4/
修改：新增安装器 Java 求解（显式优先、受控候选、显式不存在不静默换 Java）；安装器 jar 的 `install_profile.json`/`version.json` 单入口读取；zip 单 entry 读取；`installer_run` 增加步骤观察、staging 前后快照、差异产物发布（只发布 libraries/versions）。app 新增 `installer`（工具库/原版 client jar 下载、staging 运行、产物发布）与 `modpack`（mrpack 解析、实例创建、51 文件下载校验、overrides 归用户、失败删除实例）；`source` 增加 Forge/NeoForge 来源（installer jar + .sha1 sidecar、官方/镜像候选、显式摘要）、mrpack 来源判断；`instances` 增加 `set_loader` 与失败导入删除；contract 增加 installer_java/installer_sha1、SetInstanceLoader、ImportModpack DTO；CLI 增加 `instance loader/import --installer-java/--installer-sha1`。新增 `InstallEvent::InstallerStep` 并接入事件序列化。
发现：Forge 1.20.1 客户端 6 步真实运行，slim/extra/patched client SHA-1 与 profile 声明匹配（de86b035/8c5a95cb/3e175b01），marker `versions/1.20.1-forge-47.2.0/…`（170 installed，96,522,498 bytes）；重跑 0 下载/0 提交。NeoForge 21.1.265 经 bmclapi 镜像 + 显式 SHA-1 25ce1d35 完成 6 步，marker `versions/neoforge-21.1.265/…`（143 installed，91,423,006 bytes）。两个旧 M3 实例的不可验证 natives journal 被移到 target/m4-e2e 保留而非删除。FO 5.4.1 mrpack 导入为 local/modrinth-mrpack-v1 实例，components game 1.20.1 + fabric 0.14.23，51 文件全部校验，27 个 overrides 归用户，无安装标记；随后复用 1.20.1 资产提交 fabric-loader-0.14.23-1.20.1（12 installed，5,475,381 bytes）。旧 Fabric profile 的库没有 SHA-1，AllowMavenSidecar 改为对该来源声明的每个库都取 Maven sidecar（仍强制校验）。全量 app 测试 90+23+20 passed；accounts 的一个 30ms 时序测试在并发全量时偶发失败、单跑通过。
结论：M4-1 的 Java、staging/发布、失败路径与重跑条件；M4-2 的 Forge/NeoForge 真实安装；M4-3 的本地 mrpack 导入与 Fabric 0.14.23 安装均已有代码与真实证据。M4-4 后端的组件修订（set_loader + 成功安装递增 revision + 旧 marker 保留）可用。游戏进入世界/自然退出/重开未做，按用户要求留待其最终试玩。
遗留：Fabric 0.14.23/0.20.1 的启动 remap 未验证；安装器无 outputs 声明的步骤每次重跑（确定性、无下载）；本机删除语义仍影响全量；未提交/未推送。
下一步：用户打开 Forge/NeoForge/FO 实例做最终游戏内验证；Fabric 0.14.23/0.20.1 启动 remap 集中处理；前端按已冻结 DTO 接步骤/导入/组件展示。


## W-111 · 2026-11-04 13:42 · W5 增加 M4-4B 版本隔离策略

工作轮数：W-111
时间：2026-11-04 13:42
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/M3-M4-PLAN.md、docs/ROADMAP.md、agents/README.md、agents/gpt-reviewer/
修改：在docs/M3-M4-PLAN.md新增M4-4B并纳入W5/M4完成定义；ROADMAP更新为implementing并加入该包；追加H-034。
发现：用户确认执行线已到W5，版本隔离不再回写M3-4。五种默认策略与实例覆盖复用core/app版本事实和布局，前端只接设置；共享库/资产/缓存，旧实例不静默迁移。截图中的JVM/GC/显卡等高级项未自动扩入。
结论：版本隔离计划已落盘，不新增crate或全局审核；git diff --check无错误。
遗留：本轮仅规划，未修改生产代码、未运行产品测试或游戏。既有未验启动/世界与发布门保持未验。
下一步：W5实施时先冻结策略与实例覆盖的最小契约，后端统一布局，前端接现有实例设置。


## W-112 · 2026-11-04 13:57 · M5 下载、社区资源与辅助体验完整计划

工作轮数：W-112
时间：2026-11-04 13:57
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：docs/、agents/README.md、agents/gpt-reviewer/
修改：新增docs/M5-DOWNLOAD-COMMUNITY-PLAN.md；ROADMAP新增M5、W6与专项维护入口；追加H-035。
发现：截图中的文件/版本列表/社区来源、并发/限速、目标/缓存目录、文件名格式、两种Mod样式、Quilt显示过滤、游戏更新与语言、启动器更新提示与公告均纳入M5。正版TLS不可关闭，认证不走镜像，更新只提示，显示过滤不改业务事实。
结论：M5-0至M5-5已落盘且M4/W5不变。定向检查6个包、16组功能、errors=[]；git diff --check无错误，coord check通过。
遗留：本轮仅规划，未修改生产代码或运行产品测试。社区来源须在实施时确认实际API权限/能力，不能提前宣称全部可用。更高并发不保证更快，以真实基准决定。
下一步：M4收口后在W6先冻结M5-0契约，再推进下载/社区与展示辅助。


## W-113 · 2026-11-04 14:22 · W5 后端：孤儿 natives journal 恢复与 M4 支持矩阵补证

工作轮数：W-113
时间：2026-11-04 14:22
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-orchestrator/src/{natives,lib}.rs、crates/ylmcl-core/tests/m3_samples.rs、fixtures/m3/support-matrix.json、fixtures/m4/README.md
修改：`natives::recover` 的返回值由 bool 改为 `Committed/RolledBack/Orphaned` 三态；事务目录已被先前恢复清理（`transaction_commit_state` 返回 None）时不再永久拒绝，而是保留可用 natives 树、目标缺失时恢复 previous、把 journal 与残留 staged/previous 移入 `<state>/quarantine`；`lib.rs` 按三态打印。支持矩阵新增 Forge 1.20.1-47.2.0、NeoForge 21.1.265、Fabulously Optimized 5.4.1（fabric 0.14.23）三条 M4 组合，install=verified、launch/management=unverified；`m3_samples` 改为按名称校验四个 M3 组合并保留“未验证不得标 verified”规则。
发现：孤儿 journal 指向的事务目录不存在时，原逻辑永远返回 `NativesJournalUnverified`，每次安装都被同一份无法再解析的证据挡住；隔离后下一次 publish 可正常执行。natives 20 项测试通过（新增“保留活树并隔离证据”“目标缺失时恢复 previous”两项，全部旧断言改为三态匹配）。Forge/NeoForge/FO 的真实安装证据只升级 install，启动/世界/重开仍按用户最终试玩保留 unverified；FO 保留包声明的 0.14.23，不替换为 M3 已验的 0.20.1。
结论：全 workspace 测试 502 passed / 0 failed / 1 ignored；fmt EXIT=0；clippy `--workspace --all-targets --locked -D warnings` EXIT=0；CLI release 构建 EXIT=0，`target/release/ylmcl-cli.exe` SHA-256 `FEC10F7A561D711A9ED56FDF110D46A7BD19800A0CEA3D07CEAEF3BACF3A624D`，`--version` 输出 `ylmcl-rust 0.1.0`。
遗留：M4-4B 版本隔离尚未实现（本轮只完成缺陷与矩阵）；安装/启动仍使用各自既有 isolation 判定；标题/世界/自然退出/重开、Fabric remap、Java 8 环境、安装器无 outputs 步骤重跑仍开放；未提交/未推送。
下一步：W5 后端下一包先冻结 M4-4B 最小契约（IsolationPolicy 五值、实例覆盖、可安装 Mod/非正式版事实、安装/启动共用布局），再实现 core/app/contract/CLI 与矩阵测试；前端可先用已交付的 InstallerStep 事件接步骤展示。


## 协调通知 · 2026-11-04 14:12 · 请 gpt-executor 下次会话重新 brief（用户本轮指示）

通知对象：gpt-executor（CURRENT rev 167，mtime 12:27:21，已过时）
发出方：只读质量跟踪轮（R13），依据用户本轮指示。证据见 quality-reports/rounds/2026-11-04-2026-round-13.md。

过时事实：
- rev 167 的 blockers 仍写「M4-1 执行器与安装器步骤事件未交付」「M4-2/M4-3 未开始，contract 无导入/组件变更/修订 DTO」；实际 W-110（ds-executor，CURRENT rev 64，13:29）已交付 M4-1/2/3/4 后端与对应 DTO，并声明「后端不再改契约形态」（契约冻结）。R13 复核：contract/core/app/orchestrator 全绿、fmt EXIT=0；Q-19 已 resolved；R12 记录的 3 个红色测试全部转绿，冻结样本 fixtures/m4/fo-5.4.1-index.json 未被改写。
- 已冻结、可供前端消费的形状：ImportModpackRequest/Response、SetInstanceLoaderRequest、InstallEvent::InstallerStep、StartInstallRequest.installer_java/installer_sha1（CONTRACT_VERSION 仍为 2）。
- 13:42/13:57 之后 gpt-reviewer 另写 W-111（W5/M4-4B 版本隔离策略，H-034）与 W-112（M5 下载/社区/辅助体验计划，H-035），均未改生产代码。

要求：
- gpt-executor 下次接手先运行 `node agents/coord.mjs brief gpt-executor`，按 CURRENT.json、真实 HEAD/diff 与最新 W-110/W-111/W-112 重建任务，再按 PROTOCOL 认领。
- 不得沿用 rev 167 的 blockers/next_actions，也不得把已冻结 DTO 视为「未交付」。
- 前端 scope 不变：frontend/src/、frontend/tests/、frontend/docs/、frontend/test-results/；不得改 contract 或业务 Rust。
- 新增 W5/M5 方向需先由 gpt-reviewer 冻结最小契约，gpt-executor 不在前端自行推断。

本轮质量轮未改生产代码、未改任何身份 CURRENT/NOTES、未提交。


## W-114 · 2026-11-04 14:26 · W4 前端接入：安装器参数、组件声明、.mrpack 导入与步骤展示

工作轮数：W-114
时间：2026-11-04 14:26
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/docs/、frontend/test-results/
修改：壳新增 set_instance_loader、import_modpack，start_instance_install 接收可选 installer Java/SHA-1；网关新增 SetInstanceLoaderRequest、ImportModpackRequest/Response、InstallOptions；实例页接入安装器参数、组件声明/清除与本地 .mrpack 导入；任务页通过 jobEventText 展示 installer_step。未改 contract 或业务 Rust。
发现：前端 86 passed / 0 failed；scripts/check.mjs --scope frontend EXIT=0。壳 fmt/clippy EXIT=0，--lib 4 passed（跳过本机 os error 5 的 startup 诊断用例），account_verification 2 passed。pnpm native:build EXIT=0；真实窗口 CDP 调页面同一 IPC：forge 47.2.0 声明成功且 install_revision 保持 0，清除后仅剩 game，再声明成功；页面存在安装器 Java、组件 ID 与导入入口。
结论：已冻结的 InstallerStep、SetInstanceLoader、ImportModpack 与 installer_java/sha1 均已在前端/壳消费并验证；导入预览/冲突明细、修订历史/回滚、用户文件归属与快照步骤字段仍缺契约。
遗留：导入预览/冲突、ImportModpackResponse 明细、InstanceRevision 历史、RollbackInstanceRequest、用户/受管文件归属、JobStatusSnapshot.installer_step 均未交付；真实安装任务与 .mrpack 导入未在 UI 跑通；startup 诊断用例本机环境失败；R2/R3 与 Fabric 启动失败仍开放。
下一步：后端按 §15 冻结字段后接导入确认/冲突、修订列表与回滚、断线步骤恢复；再用用户批准的隔离数据跑真实 Forge/NeoForge 安装与一次 .mrpack 导入。


## W-115 · 2026-11-04 14:37 · W5 前端候选证据：真实实例展示、启动与空闲基线

工作轮数：W-115
时间：2026-11-04 14:37
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/docs/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md
修改：只追加 frontend/NATIVE-PERFORMANCE.md 的 W5 章节与 frontend/test-results/r2-w5/20261104T063006Z/ 原始证据；未改生产代码、契约或业务 Rust。
发现：候选 e9b7ba44…（production_sha256 1d597394…，152 文件，采样前后一致）。真实 m3-e2e 显示 Forge 1.20.1 修订 3、NeoForge 21.1.265 修订 2、1.8.9 修订 1；m4-e2e 显示 FO 5.4.1（fabric 0.14.23，修订 1）；instance/launcher 散列全不变。启动冷中位 1228ms、暖 1207ms。空闲三次单核 0.5383/0.6674/0.3827%，中位 0.5383%，均 eligible 且低于 1%，无进程身份丢失。
结论：W5 前端在无授权/无环境的边界内完成可验证部分；真实游戏标题/世界/退出/重开、R1 在线会话、R3 干净 Windows 与第二用户仍开放。
遗留：未获授权启动游戏；无干净 Windows/第二用户环境；R1 需账号授权；M4-4B IsolationPolicy 等契约未冻结；OS 冷缓存与受控负载未测。
下一步：用户授权后跑 Forge/NeoForge/FO 真实全链并重开；具备环境后执行 R1/R3；M4-4B 契约冻结后接前端策略展示。


## W-116 · 2026-11-04 16:24 · W5 前端证据与报告收口：功能完成、发布验收未完成

工作轮数：W-116
时间：2026-11-04 16:24
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/docs/、frontend/test-results/、frontend/NATIVE-PERFORMANCE.md
修改：新增 frontend/docs/2026-11-04-w5-frontend-release-report.md，汇总冻结候选 e9b7ba44 的真实实例展示、启动/空闲基线、根 502 测试、前端 86 测试、壳检查与 Medium 产物散列；只追加证据与记录，未改生产代码、契约或业务 Rust。
发现：真实 m3-e2e 显示 Forge 1.20.1（修订 3）、NeoForge 21.1.265（修订 2）、1.8.9（修订 1），m4-e2e 显示 FO 5.4.1（修订 1），散列不变；启动冷中位 1228ms、暖 1207ms；空闲中位 0.5383% 单核且三次 ≤1%；根 workspace 502 passed / 0 failed / 1 ignored。后端在采集后加入 isolation_policy，当前工作树 153 文件、指纹 cfbcb87d…，与报告候选不同。
结论：W5 前端证据与报告完成；发布门未关闭，整体不称可发布 Beta。后端 M4-4B 编辑使候选漂移，新树需重新冻结后再重跑构建与采样。
遗留：未授权进入游戏世界；无干净 Windows/第二用户；R1 需账号授权；Fabric remap 与 Java 8 开放；M4-4B 契约冻结后需前端接入；当前树需重冻结候选。
下一步：用户回来后可授权真实游戏全链与 R1/R3；待 M4-4B 冻结后在新候选上重跑全部测试/构建并重采性能，再接策略展示。


## W-117 · 2026-11-04 16:35 · W5 后端完成：M4-4B 版本隔离策略与安装/启动共用布局

工作轮数：W-117
时间：2026-11-04 16:35
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-core/src/{isolation,lib,launch}.rs、crates/ylmcl-core/tests/launch_plan.rs、crates/ylmcl-contract/src/{instances,lib}.rs、crates/ylmcl-app/src/{install,instance_service,instances,launch,runtime,modpack}.rs、docs/INTERFACES.md、quality-reports/rounds/2026-11-04-w5-backend.md
修改：新增 core `isolation.rs`（IsolationPolicy 五值、IsolationFacts、纯 resolve；类型未知返回 IsolationUnknown）；`LaunchOptions.isolation: Option<bool>` 让显式决定覆盖旧目录启发式，隔离只移动可写目录。contract 加法式新增 InstanceSummary.isolation_policy/effective_isolation、SetInstanceIsolationRequest、SetLauncherIsolationRequest、LauncherStateDto.isolation_policy（CONTRACT_VERSION 仍为 2）。app 在实例文档持久化 explicit policy 与 resolved_isolation，launcher.json 保存默认策略；安装按合并版本 type + 实际 loader 组件决定 isolation 并复用同一 InstallRequest，成功后记录 resolved；启动优先读取 resolved；布局切换遇用户文件拒绝；导入在隔离策略下明确拒绝；ad-hoc install 不继承默认策略。另修 accounts reconciliation 时序测试：等待发布闭包真正进入后再启动读侧，替代固定 30ms 猜测，不削弱断言。
发现：默认 off 保持旧行为，旧实例无策略时启动仍走原启发式，全局默认变化不迁移；mod-capable 只看 Fabric/Forge/NeoForge 组件，release 只看合并文档 type；安装与启动共享 resolved 事实，classpath/assets/natives 共享。连续两轮全 workspace 510 passed / 0 failed / 1 ignored（app 94、core 22）；fmt/clippy EXIT=0；CLI release SHA-256 295B68C645ED592E4FCD41D34BBE397DD94A36FBBDCC3C2C2100640A5649E642；Tauri workspace `cargo check --locked` EXIT=0（仅编译）。
结论：M4-4B 后端（core 布局、app 策略解析与持久化、Rust contract）完成并有矩阵测试与布局守卫。W5 整体仍未结束：前端设置、真实 UI 隔离流程与 R1/R2/R3/R4/R5 发布门保持开放；未启动游戏、未改前端、未提交。
遗留：未接 CLI 策略命令；未实现显式迁移（有用户文件时只拒绝）；FO/Forge/NeoForge 启动与 Fabric remap 未验；无 Java 8；accounts 时序测试已修复并通过连续两轮全量。
下一步：gpt-executor 按冻结 DTO 接现有实例设置与隔离恢复流程；gpt-reviewer 按证据更新 M4-4B 状态；详细决定与证据见 quality-reports/rounds/2026-11-04-w5-backend.md。


## W-118 · 2026-11-04 19:26 · W5 前端接入：M4-4B 隔离策略的 Tauri 命令、Gateway 与实例设置

工作轮数：W-118
时间：2026-11-04 19:26
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src-tauri/src/{instances,lib}.rs、frontend/src/lib/{nativeInstancesGateway,instanceDisplay}.ts、frontend/src/pages/NativeInstances.tsx、frontend/tests/nativeInstancesGateway.test.ts
修改：壳新增 set_instance_isolation / set_launcher_isolation_policy / launcher_state 三个薄命令并注册 invoke_handler，沿用 with_service → AppService。Gateway 加法式镜像 IsolationPolicy 五值、InstanceSummary.isolation_policy/effective_isolation、LauncherStateDto、SetInstanceIsolationRequest（policy null=继承）、SetLauncherIsolationRequest；select 返回类型复用 LauncherStateDto。现有实例设置区加实例级隔离选择（继承+五值）与启动器默认策略表单，展示策略、生效结果与 game_dir；拒绝时显示后端 message 并引导新建实例或保持布局，不搬移/合并文件、不按目录或版本名推测。未改 crates/、contract 或其他身份记录。
发现：契约隔离字段与命令均可直接映射，无需前端分类逻辑。根 `cargo fmt --all -- --check` EXIT=0；Tauri workspace 同命令首轮 1 处格式差异、修正后 EXIT=0；`cargo check --locked` EXIT=0；clippy --all-targets -D warnings EXIT=0；cargo test 4 passed / 1 failed（startup 诊断用例写临时文件 PermissionDenied，src/startup.rs 未改，属既有环境失败）；--test account_verification 2 passed / 0 failed。本机无 node/pnpm，前端测试/构建未运行。
结论：M4-4B 前端接入（薄适配+设置 UI）已实现并通过 Rust 壳检查；TS 类型/测试/构建、真实 UI 隔离与恢复、新候选冻结仍未验证，W5 未完成。
遗留：前端测试与构建未跑；真实 UI 隔离与恢复未验；新候选需重冻结；startup 诊断用例本机 PermissionDenied。
下一步：环境恢复后跑前端测试与构建并做一次真实 UI 隔离与恢复；随后在新候选上重跑全量证据。


## W-119 · 2026-11-04 19:49 · W5 前端小修：Q-20 启动器状态降级为可选附属、Q-21 保留未保存的启动器默认策略

工作轮数：W-119
时间：2026-11-04 19:49
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/pages/NativeInstances.tsx
修改：仅修 R18 在 quality-reports/issues.md 登记的 Q-20/Q-21 两处，不动 Gateway、壳、crates/、quality-reports/。Q-20：reload() 与首次加载改用 Promise.allSettled，list 为主（rejected 时仍走原错误路径），launcherState 失败只设非阻断提示「启动器默认策略读取失败：<message>；可在修复 launcher.json 后刷新重试」，保留上一次/默认 launcherPolicy 显示，并禁用启动器默认策略下拉与保存按钮直到下一次刷新成功。Q-21：新增 launcherEdited ref，下拉 onChange 置 true、保存成功返回后置 false，reload/首次加载仅在 !launcherEdited 时应用服务端值；实例级 editorInstance 守卫未动。
发现：Tauri workspace `cargo fmt --all -- --check` EXIT=0；`cargo check --locked --manifest-path frontend/src-tauri/Cargo.toml` EXIT=0（壳未受影响）。本机 PATH 无 node/pnpm，TS 类型检查、前端测试与构建均未运行。
结论：Q-20/Q-21 已按最小改动修复；前端只改了 NativeInstances.tsx 一个文件，TS 与真实 UI 回归 unverified，W5 仍未完成。
遗留：TS 类型/测试/构建未验；launcher.json 损坏场景与「未保存编辑不被刷新覆盖」未在真实窗口回归；coord.mjs 不可用（node 不在 PATH），本轮手动记账。
下一步：环境恢复后跑 node 前端测试与构建，补一次 launcher.json 损坏 + 未保存策略的真实窗口回归；随后在新候选上重跑全量证据。



## W-120 · 2026-11-04 20:41 · 所有 AI 强制 Git、主控 worktree 权限与敏感信息边界

工作轮数：W-120
时间：2026-11-04 20:41
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：AGENTS.md、agents/GIT.md、agents/PROJECT.json、agents/README.md、agents/START-HERE.md、agents/PROTOCOL.md、docs/GIT-WORKFLOW.md、.gitignore、agents/gpt-reviewer/
修改：新增 agents/GIT.md；AGENTS/START-HERE/PROTOCOL/PROJECT/GIT-WORKFLOW 接入强制门禁；agents README 追加 H-036 至 H-038；gitignore 增加 9 类秘密文件。未改生产代码。
发现：新开发必须 brief/claim、本人分支、独立 worktree、精确暂存和 owner 提交 SHA；主控直接对接用户并可自主管理本地 worktree/分支/集成。client ID 是公共标识，refresh token 已由 CurrentUser DPAPI 保护，CurseForge key 当前只在 preview 页面内存且无真实下载。
结论：定向 diff、8 文件内容、5 份 Markdown 链接、JSON、H 编号和 9 类 ignore 检查通过；git-doctor --check --staged 为 0 failures。完整 repository 检查受既有 LOG 末尾空行阻塞；14 项 Node 测试 12 passed / 2 failed，失败均为功能断言完成后的临时目录 EPERM 清理。
遗留：coord check 受其他身份 docs/INTERFACES.md scope 与 PROJECT 边界不一致阻塞；全仓 agents/LOG.md:1652 空行及两个 Windows 临时目录清理问题未由本任务修改。未执行真实登录、提交、推送或 release。
下一步：主控后续按该门禁直接创建和管理工作树；真实 CurseForge 功能实现时保持 key 后端内存使用，记住功能复用 DPAPI。


## W-121 · 2026-11-04 21:22 · W5集中验收、正式合并与v0.1.0早期预览Release

工作轮数：W-121
时间：2026-11-04 21:22
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：crates/、frontend/、scripts/、docs/、agents/gpt-reviewer/、agents/README.md、agents/PROJECT.json、agents/START-HERE.md、agents/PROTOCOL.md、agents/GIT.md、AGENTS.md、README.md、Cargo.toml、Cargo.lock、.gitignore、CONTRIBUTING.md
修改：接管并验收当前前后端成果；修复账号故障显式离线、CLI实例账号启动及PowerShell暂存兼容；提交1998e59并正式合并main 43b0a21，创建本地v0.1.0标签；生成桌面/CLI/ZIP/校验和/manifest与RELEASE-V0.1.0.md，更新README/ROADMAP/AGENTS/H-039。
发现：自动审查报告中Q-03已有重试回归，Q-20/Q-21已有修复；Q-02/Q-04在当前代码仍存在并修复。历史候选与最新隔离代码不同版，所有发布证据重新绑定当前提交/指纹。
结论：Rust510/0/1、前端87/0、Tauri9/0、Node17/0、暂存3/0；构建与统一repository通过。最终交付桌面实际窗口Medium RID8192、响应与正常退出通过，ZIP三公开文件，manifest散列全一致。
遗留：早期预览，不是全组合可玩或全环境认证。真实游戏/在线、干净Windows/第二用户、Fabric remap与Java8等保持开放；原主目录未提交现场保留。未推送或上传远端。
下一步：保留本次成品与报告；后续M5或远程发布等待用户新指示。
