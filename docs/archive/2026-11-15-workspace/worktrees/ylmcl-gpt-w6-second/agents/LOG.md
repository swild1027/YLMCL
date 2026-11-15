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


## W-085 · 2026-11-04 23:14 · 纠正原生测试壳并恢复真实人物、皮肤与实例业务

工作轮数：W-085
时间：2026-11-04 23:14
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/NATIVE-RUNBOOK.md、crates/ylmcl-contract/src/、crates/ylmcl-app/src/lib.rs、crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/appearance.rs、docs/INTERFACES.md、docs/M3-M4-PLAN.md、docs/RELEASE-V0.1.0.md、agents/gpt-reviewer/、agents/README.md
修改：真实模式改接 NativeWorkspace 与共享实例快照；恢复 WebGL 人物，新增 contract/app/Tauri 外观持久化，启用 .mrpack 原生拖放并接续安装；更新接口、运行手册、H-039 和 RELEASE-V0.1.0 更正。
发现：人物代码未丢失但 App 仅 preview 渲染，真实路由大量被 NativeUnavailable 替代，皮肤仍只在 preview store，dragDropEnabled=false。此为旧完成口径的实际缺口。
结论：Rust 全量 514 passed/0 failed/1 ignored；前端94/0；Tauri9/0；fmt、Clippy、preview/native构建与原生构建通过。Medium隔离窗口实测创建实例、角色/旋转、PNG保存、重开恢复及正常关闭。
遗留：原生鼠标拖放因自动化工具跨窗口坐标/焦点限制未取得有效业务证据，保留人工复核；官方在线皮肤上传、社区资源、M5辅助功能与旧发布门不自动关闭。
下一步：精确暂存/检查/提交本人分支，在干净 main 工作树 ff-only 集成；不替换旧 v0.1.0 制品、不推送或发布。


## W-086 · 2026-11-04 23:16 · 记录仓库基线的 worktree-bootstrap 独立失败

工作轮数：W-086
时间：2026-11-04 23:16
执行者：gpt-reviewer
审查人：gpt-reviewer
审查对象文件：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/NATIVE-RUNBOOK.md、crates/ylmcl-contract/src/、crates/ylmcl-app/src/lib.rs、crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/appearance.rs、docs/INTERFACES.md、docs/M3-M4-PLAN.md、docs/RELEASE-V0.1.0.md、agents/gpt-reviewer/、agents/README.md
修改：未修改 worktree-bootstrap 或测试；仅在当前分支与干净 main 分别复现。
发现：repository 统一入口的 scripts/worktree-bootstrap.test.mjs 在 coordinator.workspace().root 断言处得到 undefined。干净 main 43b0a21 同样失败，因此不是本次 UI 修复引入。
结论：与本切片相关的 Rust、前端和 Tauri 验证已通过；基线 worktree 问题不隐藏也不借机扩大实现范围。
遗留：worktree-bootstrap 根路径归属需要单独切片定位，不能由本次 UI 交付宣称已修复。
下一步：完成本次精确提交/本地集成；若用户继续要求完善工作树，再独立修复该基线问题。


## W-087 · 2026-11-04 23:58 · 仓库历史可读化、leader迁移与资料归档

工作轮数：W-087
时间：2026-11-04 23:58
执行者：leader
审查人：leader
审查对象文件：agents/、docs/、quality-reports/、frontend/docs/、scripts/worktree-bootstrap.test.mjs、AGENTS.md、README.md、.gitignore、debug.log
修改：51个旧提交逐一改为可读中文说明并保留原SHA；主控迁移为leader且可在授权任务内负责全仓；修复workspace.root；历史报告和迁移期资料归入docs/archive；删除确认的输入法debug.log并脱敏本机路径。
发现：历史改写只改变提交说明和引用，未改变树内容、作者、时间、合并拓扑或工作树状态。旧LOG/NOTES/H记录保留原代号；其他工作树已有协作改动未覆盖。
结论：repository检查Node 18/18、Windows staging 3/3通过；12项角色/工作树测试包含在内；22个现行Markdown文件链接有效；staged git-doctor、bundle verify与git fsck均通过。
遗留：远端origin未同步，后续公开改写需明确force-push授权；既有Release制品未替换。真实实例、截图、测试数据和构建缓存保留，不做递归清理。
下一步：由owner提交当前整理切片并快进main，保留本地恢复bundle和新旧SHA映射，不推送。


## W-088 · 2026-11-05 12:52 · GitHub SSH 上传 main 与 v0.1.0

工作轮数：W-088
时间：2026-11-05 12:52
执行者：leader
审查人：leader
审查对象文件：agents/leader/、agents/LOG.md
修改：按用户命令通过既有 SSH 远端上传正式 main 与 v0.1.0；旧远端 main 为 db24e53，使用带旧 SHA 租约的安全强推更新到 a7eb97d，并创建标签 7392b83。
发现：普通快进推送因本地历史可读化改写必然被拒；远端没有 v0.1.0 标签。SSH 认证成功，未发现需要改用 token 或其他远端。
结论：git push --force-with-lease 与 tag push 成功；fetch 后 ls-remote 核对 main a7eb97d、tag 7392b83 与本地一致，正式工作树干净。
遗留：远端 Actions 尚未作为本轮通过证据确认；旧远端历史仍可由本地 pre-reword.bundle 恢复。除 leader 协作记录外无源码改动。
下一步：提交本记录并普通推送；后续按用户授权继续，不默认再次强推。


## W-089 · 2026-11-05 14:34 · M5-0：设置契约与三类来源偏好冻结

工作轮数：W-089
时间：2026-11-05 14:34
执行者：ds-executor
审查人：ds-executor
审查对象文件：crates/ylmcl-contract/src/、crates/ylmcl-app/src/、crates/ylmcl-app/tests/、fixtures/m5/、docs/INTERFACES.md
修改：contract/src/settings.rs 新增来源/下载/展示/辅助分组与校验；lib.rs 与 instances.rs 加法式导出并让 LauncherStateDto.settings 返回；app 在 launcher.json 持久化并提供 AppService::set_launcher_settings；新增 fixtures/m5 三个样例；docs/INTERFACES.md 补索引。
发现：文件下载、版本列表、社区三类来源偏好独立；缺省 official_first/guarded/unlimited 与旧行为一致；旧 launcher.json 无 settings 键读为旧缺省且读取不重写；未知顶层字段、选择与隔离默认在写入后保留；固定并发只接受 1–256，0 限速与空目录返回 invalid_argument。
结论：workspace 526 passed / 0 failed / 1 ignored，fmt 与目标 crate clippy EXIT=0；提交 def5e5e（codex/ds-executor-m5-0，基线 main 5ce8434，11 files、+677/−7）。
遗留：TS 与 Tauri 尚未消费 settings；真实下载偏好、限速、目录切换、社区来源、展示与辅助行为未实现；M4 真实启动/在线/干净 Windows 发布门仍开放。
下一步：gpt-executor 按 fixtures/m5 冻结样例补 TS 镜像、Tauri get/set 与设置页；M5-1 接真实下载控制；leader 按 def5e5e 集成。


## W-090 · 2026-11-05 14:50 · W6短链并行调度与工作树边界

工作轮数：W-090
时间：2026-11-05 14:50
执行者：leader
审查人：leader
审查对象文件：docs/ROADMAP.md、agents/PROJECT.json、agents/README.md、agents/leader/
修改：ROADMAP接续M5-0已交提交，划分前端消费者、后端M5-1A/B/C、质量复核与专用集成；更新PROJECT入口/H-043。
发现：后端def5e5e/0f93173已交，前端已有活动独立树；已直接向前端会话发送边界，不重复派发契约。
结论：coord check与diff check通过；本轮只变更计划/协作记录，未运行产品测试或宣称行为验收。
遗留：后端行为任务待owner接收；前端结果、M5-0独立复核与真实下载闭环待交。
下一步：由本调度提交准备后端、质量和集成树；按SHA逐包接收；原有兼容/发布门保留。


## W-125 · 2026-11-05 17:23 · W6首批集成、旧配置回归修补与候选冻结

工作轮数：W-125
时间：2026-11-05 17:23
执行者：leader
审查人：leader
审查对象文件：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-orchestrator/、fixtures/m3/、fixtures/m4/、frontend/、docs/INTERFACES.md、docs/ROADMAP.md、docs/W6-INTEGRATION.md、agents/leader/
修改：接收M4、M5-0前后端、M5-1A及文案修补；安装/导入旧缺省回归分两提交关闭；新增W6-INTEGRATION证据快照并更新ROADMAP。
发现：最终候选5727675；独立静态复核确认旧配置继承fixed。下一批1715d9c另有安装器jar未计入桶和许可等待约定两项P2，未纳入本候选。
结论：最终root553/0/1、front95/0、Tauri9/0；fmt/Clippy、两类资源与custom-protocol原生构建通过。repository18/0+暂存3/0（首次子进程模块环境失败，进程内修正后通过）。08c63b9报告同版窗口RID8192。
遗留：窗口最小化后工具停止，保存/非法输入/重开与真实来源并发生效未验；main未更新，未推送/发布。
下一步：补同版原生闭环后再裁定main；后端接续已交1715d9c的两项质量缺口，再处理目录策略。


## W-126 · 2026-11-05 17:56 · 主控调度落盘与直达规则

工作轮数：W-126
时间：2026-11-05 17:56
执行者：leader
审查人：leader
审查对象文件：AGENTS.md、agents/PROTOCOL.md、agents/README.md、agents/leader/
修改：AGENTS/PROTOCOL写入调度默认落盘、直接会话例外和跨工作树可读入口，H-044登记用户决定。
发现：主控须让每位执行者看见现状、owner、下一步、边界、顺序及等待条件；发送不等于接收或开工。
结论：文档diff检查与coord check通过；仅规则和本人记录，不运行产品测试。
遗留：已存在的工作树不会自动同步，接续须读取规则提交。
下一步：独立规则提交快进main；后续主控调度照此执行。


## W-127 · 2026-11-05 18:31 · 总工作区收拢到 ylmcl-rust

工作轮数：W-127
时间：2026-11-05 18:31
执行者：leader
审查人：leader
审查对象文件：AGENTS.md、.gitignore、docs/GIT-WORKFLOW.md、agents/README.md、agents/leader/、WORKSPACE-NOTICE.md
修改：ylmcl-rust 根目录接管正式 main；16个 linked worktree 迁入 ylmcl-rust/workspaces；旧 main target 备份到根 target；根目录质量报告改动迁到 pre-v0-1-0-main 工作树；更新 AGENTS、GIT-WORKFLOW、.gitignore、H-045 和 WORKSPACE-NOTICE。
发现：ylmcl-ds-review-w6 与 ylmcl-gpt-m5-0 被活动句柄占用，Git 与 OS 级移动均安全失败并回滚；未丢失任何分支、未提交改动或 target。
结论：git worktree list 核对根目录为 main，16个工作树已在新布局，仅两个例外在通知中明确；repository检查Node 18/18、staging 3/3，现行Markdown链接22个文件全部有效。
遗留：两个旧路径等待占用释放后迁移；布局提交尚未按本轮推送。
下一步：各位按 WORKSPACE-NOTICE.md 接手；释放两个句柄后执行通知中的 git worktree move，不强制删除。


## W-128 · 2026-11-05 18:38 · W6 第二批设置作用范围文案

工作轮数：W-128
时间：2026-11-05 18:38
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/pages/NativeSettings.tsx
修改：设置页保存反馈、目录标签及能力说明更新；生产提交 b1c0b37。
发现：文件和版本来源、固定并发、任务总限速及缓存用于后续任务；独立安装目标目录仅在未指定目标时使用，不影响实例；旧缓存不搬迁。安装器下载限速覆盖仍在修补。社区、展示和辅助功能仅保存。
结论：Prettier --check、git diff --check 与暂存 git-doctor 通过；仅文案变更，未重复运行产品测试。
遗留：尚未对第二批固定候选执行真实窗口和下载验收；安装器限速缺口仍由后端 owner 修复。
下一步：向主控交付 b1c0b37，候选固定后在独立数据目录核验真实设置与重开。


## W-129 · 2026-11-05 18:46 · W6 安装缓存与任务限速说明修订

工作轮数：W-129
时间：2026-11-05 18:46
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/src/pages/NativeSettings.tsx
修改：设置页明确缓存目录只影响后续安装，并说明安装/导入总限速及安装器文件的共享额度；提交 d4f6000。
发现：整合包导入仍使用 AppConfig.cache，不消费持久缓存目录；安装器共享额度修补依赖后端 be2cd89 一并集成。
结论：Prettier --check、git diff --check 和 staged git-doctor 通过；仅文字变动，未重复运行产品测试。
遗留：d4f6000 不能脱离 be2cd89 单独用于发布；第二批真实窗口和下载闭环待共同候选。
下一步：交付 d4f6000，等待主控接入后端修补并固定同版候选。


## W-130 · 2026-11-05 18:58 · W6 第二批真实设置保存及重开尝试

工作轮数：W-130
时间：2026-11-05 18:58
执行者：gpt-executor
审查人：gpt-executor
审查对象文件：frontend/
修改：无生产代码变更；验证共同产品候选 b9ae3ef 与对应原生产物。
发现：真实 Tauri 设置页选择文件和版本列表仅官方、固定并发 16、任务总限速 1048576 字节/秒及独立目标/缓存目录；点击保存显示成功，隔离 launcher.json 确认相同字段。正常关闭首进程后同数据/profile重开，进入设置时工具报 coordinate input geometry is unavailable，按约定停止操作。
结论：原生产物 SHA-256 3a1f41de7226b6b5fc42919f44d065142bbdcd83797a1feeeeb4d3fdcb985915；两次实际进程 RID 均 8192；首进程已退出，重开进程仍存在。真实 UI 保存及磁盘值通过，重开后的设置界面恢复未验证。
遗留：重开界面恢复、非法输入反馈以及真实公网下载/限速/目录实际行为未验证；不以模拟 IPC 或受控 HTTP 测试代替。发现不同工作树 W-128 重号，保留历史并交主控协调。
下一步：桌面可用时重新观察已重开的独立测试窗口并检查设置值；后续实际下载证据由对应任务验证。
