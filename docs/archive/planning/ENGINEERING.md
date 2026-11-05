# YLMCL Rust — 迁移期工程记录

> 历史资料：以下 Current status、命令和规则对应迁移期/第 9–15 轮，不代表当前完成度。现行计划见 [ROADMAP](../../ROADMAP.md)，R20 独立验收见 [ACCEPTANCE-2026-10-30](../verification/ACCEPTANCE-2026-10-30.md)。默认 AI 阅读入口为根 [AGENTS.md](../../../AGENTS.md)。

> 本文件保留 P0-0 到第 15 轮的详细工程汇报、证据与验收记录。
> 项目入口、开发进程总表与逐文件目录索引见 [`DEVELOPMENT.md`](../../DEVELOPMENT.md)；公开介绍见 [`../../README.md`](../../../README.md)。
> 下文路径均相对项目根目录；`HEAD` 指迁移前 `ylmcl_work` 仓库的历史提交。

## Crates

| crate | 职责 |
|---|---|
| `ylmcl-core` | version graph、rules、libraries、natives、assets、classpath、JVM/game args、instance document |
| `ylmcl-storage` | 原子文件、SHA1 校验、安装事务、JSON 事务、单文件下载原语 |
| `ylmcl-download` | 带重试、镜像回退、断点续传、哈希校验的 HTTP 下载管线 |
| `ylmcl-orchestrator` | 安装状态机、锁、恢复、sidecar、blob、assets、natives、marker |
| `ylmcl-cli` | headless 安装命令：manifest → plan → orchestrator → NDJSON 事件 |

## Current status

- 历史快照 HEAD: `979e5ff`（迁移前 `ylmcl_work` 仓库；第 14 轮文档提交为 `58c0b65`）
- P0-0 .. P0-7 完成（Rust 内核 + headless CLI + 真实 1.8.9 端到端 + 有界并发 + 缓存 GC + 旧事务隔离 + 内核去重收敛）
- 第 9 轮完成：单次哈希、提交判据、JVM/classpath 单权威、安装计时拆分、`--concurrency` 档位、取消优先
- 第 10 轮完成：自适应并发（按窗口吞吐/重试升降档）、慢首字节与 body idle 分离、`--json` 档位轨迹
- 第 11 轮完成：默认固定 128、auto 降为 128 起步护栏、单文件失败隔离、版本单一来源与 update.json 契约（未接线）
- 第 12 轮完成：护栏滞回（3 信号/5% 重试率才减半，回退后首次 +32）、连续 10 失败/30% 失败率熔断、update.json 补 https 与 sha256/signature 字段（未接线）
- 第 13 轮完成：默认档改为只降不升的 128 `Guarded` 护栏，`auto` 保留为 128→256 实验档；熔断用 `AbortHandle` 中断在飞请求（实测 40 个 463ms 结束）；失败事件拆成每文件 `file_failed` + 带 `circuit_breaker` 的 `failed`，单条有 640/1024 字节转义上限
- 第 14 轮完成：下载源 `auto`（官方优先、BMCLAPI 兜底）/`official`/`bmclapi` 三档；host 3 分钟窗口 4 次失败冷却 2~5 分钟、再犯翻倍；sha1 同源重试一次再换源；无 sha1 只走官方；失败轮用缓存重跑一轮；`done`/`failed`/`cancelled`/panic 恰好一条终止行
- 第 15 轮完成：源选择从“固定顺序 + 冷却跳过”升级为记分竞争（冷却/失败数/最近成功/实测吞吐）；`AllSourcesCooling` 不喂熔断，≤60s 冷却等待到期；失败轮跳过未到期冷却并逐文件 `retry_skipped`；冷却中的在飞成功不再解除冷却；`--verbose` 替代 `YLMCL_TRACE_SOURCES`
- 当前测试：210 passed / 0 failed / 1 ignored
- 下一步：网络/IO 双信号量 + 进度落库 `.ylmcl/state.json`；然后 P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀
- 产品态仍是 C# WinForms `v2.0.0-dev.19`；Rust 尚未接入产品

## 第 9 轮工程汇报

阶段：安装内核性能与一致性收敛。范围：`crates/{ylmcl-storage,ylmcl-orchestrator,ylmcl-core,ylmcl-cli}`。

| 改动 | 文件 | 结论 |
|---|---|---|
| 下载后只哈希一次 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-storage/src/install.rs` | 新增 `stage_part_verified`，命中已下载内容时不再二次 SHA1 |
| 原子替换只对覆盖同步目录 | `crates/ylmcl-storage/src/atomic.rs` | 新文件不 `sync` 父目录，减少提交期 I/O |
| 提交判据唯一 | `crates/ylmcl-storage/src/install.rs` | `begin`/`stage_*` 不写 manifest；`recover` 只认 `state == Committed`；删除 marker 推断 |
| JVM 参数单权威 | `crates/ylmcl-core/src/arguments.rs` | `default-user-jvm` 总是参与；内存覆盖成对删除 `-Xms/-Xmx`；GC 冲突报错 |
| classpath 单副本 | `crates/ylmcl-core/src/libraries.rs`、`crates/ylmcl-core/src/{install_plan,launch}.rs` | 共享 `build_classpath`，安全相对路径统一返回 `PlanError` |
| 计时拆分 | `crates/ylmcl-orchestrator/src/lib.rs` | `fetch/stage/inventory/hydrate/commit/gc` 分段，`YLMCL_INSTALL_TIMING=1` 输出 |
| 并发档位 | `crates/ylmcl-cli/src/{lib,main,config}.rs` | 不传 flag 读配置文件，否则固定 128；`--concurrency N` 1..=256 或 `low/balanced/fast/max`，`auto` 为 128 起步护栏；固定档同时作用于编排与下载 |
| 取消优先 | `crates/ylmcl-orchestrator/src/lib.rs` | 取消已置位时，传输类错误统一映射 `Cancelled`，不再发 `failed` |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：137 passed / 0 failed / 1 ignored；`clippy -D warnings` 与 `fmt --check` 通过。
- 真实 1.8.9 安装，每次全新目录与独立缓存（wall clock）：

| 并发 | 总耗时 | fetch（累计） | stage | inventory | commit | gc |
|---|---|---|---|---|---|---|
| 8 | 181.8s | 1340.6s | 4.2s | 1.29s | 5.90s | 0.42s |
| 16 | 90.0s | 1256.1s | 4.8s | 1.26s | 6.00s | 0.42s |
| 32 | 94.6s | 2533.1s | 6.0s | 1.25s | 6.76s | 0.49s |

- 二次安装：`files_installed=0`、`files_skipped=772`、`bytes_downloaded=0`；`already_valid=760`、`duplicate_target=12`。
- 崩溃恢复：`kill -9` 后 `.ylmcl/.ylmcl-txn-*` 残留，重跑 recovery `cleaned=1/rolled_back=1`，随后补齐 300 个损坏对象。
- 取消回归：`cancellation_during_a_failing_request_wins_over_the_transport_error` 在旧实现上红、新实现绿，且事件流无 `failed`。

残留：真实控制台 Ctrl+C 在本 harness 无法可靠注入（MSYS `kill -INT` 与 `GenerateConsoleCtrlEvent` 均未成功），取消契约由单元/回归测试覆盖；三档基准为单次网络采样，仅用于相对比较。

下一步：P1-1 Tauri v2 壳 + IPC 契约。

## 第 10 轮工程汇报

阶段：自适应并发（P0 收官前最后一轮）。范围：`crates/{ylmcl-orchestrator,ylmcl-cli,ylmcl-download}`，10 个 Rust 文件；`adaptive.rs` 为新增纯状态机。

| 改动 | 文件 | 结论 |
|---|---|---|
| 窗口调度 | `crates/ylmcl-orchestrator/src/adaptive.rs` | 4s 窗口、≥8 下载且 ≥1MB 才判定；基线后按 10% 吞吐提升试探翻倍，不达标回测得的 best 并停；重试率 >12% 减半；本地占比 ≥60% 停止上探 |
| 收尾诚实 | `crates/ylmcl-orchestrator/src/adaptive.rs` | 安装结束在未完成 probe 上时回到 `best_level`，不虚报未测档位 |
| 两处上限统一 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-cli/src/main.rs` | 默认 `AdaptiveConfig` 同时喂下载 semaphore 与编排；固定 N 仍固定 |
| 慢首字节 | `crates/ylmcl-download/src/manager.rs` | 新增 `first_byte_timeout`（10s）只等响应头；body 每块仍用 30s idle |
| 串行钩子 | `crates/ylmcl-orchestrator/src/lib.rs` | `between_files_delay` 显式关闭自适应，report.fixed(1) 写原因且不发 `Concurrency` |
| 轨迹 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-cli/src/{lib,main}.rs` | `InstallEvent::Concurrency` 与 outcome 的 `concurrency{initial,final_level,note,windows}` |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：150 passed / 0 failed / 1 ignored；`fmt --check` 与 `clippy -D warnings` 通过。
- 真实 1.8.9，三次全新目录与独立缓存，release，不传 `--concurrency`：

| 次序 | 墙钟 | 最终档 | 轨迹 | 停止原因 |
|---|---|---|---|---|
| 1 | 110.2s | 32 | 16→32→64→32 | 64 的 2.75 MB/s 未比 32 的 3.40 MB/s 高 10% |
| 2 | 89.6s | 64 | 16→32→64→128→64 | 128 未比 64 高 10%，本地占比 69.96% |
| 3 | 69.1s | 64 | 16→32→64→128→64 | 128 未比 64 高 10%，本地占比 93.53% |

- 中位数 89.6s；每次 `planned.files=772`、`760 installed + 12 skipped`、最大 file id 772、终止事件 1 条。
- 二次安装 9.3s：`installed=0`、`skipped=772`、`bytes=0`；`.ylmcl` 仅 `install.lock`，父目录无旧锁/旧事务。
- 慢首字节（含卡住镜像被下一个镜像替换）与慢 body 各有回归测试；固定档与 `auto` 的 JSON 均已验证。

残留：首窗口会受网络与缓存状态影响（第一次 110.2s，最终 32）；极小安装可能攒不满窗口，report 明说“未完成测量窗口”；首字节/body idle 是启发式；manifest 解析阶段仍无重试（一次瞬时失败退出 3，重试即成功）。

下一步：P1-1 Tauri v2 壳 + IPC 契约。

## 第 11 轮工程汇报

阶段：P0 收尾（固定并发默认、失败隔离、版本单一来源与 update.json 契约）。范围：`crates/{ylmcl-cli,ylmcl-orchestrator,ylmcl-download}`，10 个文件，3 个新增。

| 改动 | 文件 | 结论 |
|---|---|---|
| 默认固定 128 | `crates/ylmcl-download/src/manager.rs`、`crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-cli/src/config.rs` | 不传 flag 且无配置文件即固定 128；NDJSON 不再出现 16/32 起步窗口 |
| 档位输入与配置 | `crates/ylmcl-cli/src/{config,lib,main}.rs` | 任意 1..=256、预设 low/balanced/fast/max、`auto`；exe 旁 `ylmcl-cli.json` 或 `YLMCL_CONFIG`；显式 `--config` 不存在即报错；远离 128 只提示 |
| auto 护栏 | `crates/ylmcl-orchestrator/src/adaptive.rs`、`crates/ylmcl-download/src/manager.rs` | 128 起步；吞吐用每个下载自身耗时作分母；零重试且滑动平均升 >1% 才 +16；任一 retry/failure 减半并冷却 10s；永不 settle/revert |
| 失败隔离 | `crates/ylmcl-orchestrator/src/lib.rs` | 单文件 fetch/复制失败后继续其余；汇总 `FilesFailed{target,message}`，不写 marker、不提交；CLI 非 0 并列出失败文件；`Failed` 事件带 `files` |
| 版本单一来源 | `crates/ylmcl-cli/src/version.rs` | `ylmcl-rust` + `CARGO_PKG_VERSION` 同时喂 `--version`、UA 与更新检查；C# 版本空间独立 |
| 更新契约（未接线） | `crates/ylmcl-cli/src/update.rs` | schema=1、product 必须匹配；自写 Version 比较；四种结局区分；网络失败可静默，坏清单必须报错；不访问 GitHub API |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：**161 passed / 0 failed / 1 ignored**；`fmt --check` 与 `clippy -D warnings` 通过。
- 真机 release 全量 1.8.9，全新 game-dir + 独立 cache：

| 档位 | 墙钟 | 台账 | outcome |
|---|---|---|---|
| 默认（不传 flag） | 85.542s | 772 planned / 760 installed + 12 skipped / max id 772 / 1 终止事件 / 0 档位事件 | initial=final=128，note 为 fixed |
| `--concurrency 64` | 82.471s | 同上 | initial=final=64 |
| `--concurrency auto` A | 98.097s | 同上 | 128→64（1 retry）→32（15 retries）→48→64→80→96，final 96 |
| `--concurrency auto` B | 80.039s | 同上 | 128→144→160→176，final 176，无重试 |

- auto A 是 per-attempt elapsed 调整前的同轮运行，只差吞吐分母；auto B 是最终代码。降档路径另有 `halves_and_cools_down_on_retry_pressure` 单测。
- `ylmcl-cli --version` 输出 `ylmcl-rust 0.1.0`；golden、`fixtures/game`、`harness/LaunchOracle.cs` 未改。

残留：交接时 128 的 56.3s 未复现（128=85.5s、64=82.5s，差距在噪声内）；窗口 `bytes` 只统计窗口内完成的下载，跨窗口在飞字节仍未计入；更新只到契约层；首字节 10s 未改（只等响应头，body 由 30s idle 管）；manifest 解析仍无重试；auto 降档在稳定网络下不一定出现。

下一步：P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀（便携 `data-rust` / 系统 `%APPDATA%\YLMCL-rust`）。

## 第 12 轮工程汇报

阶段：P0 收尾（护栏灵敏度、失败熔断、更新完整性字段）。范围：`crates/{ylmcl-orchestrator,ylmcl-cli}`，5 个文件。

| 改动 | 文件 | 结论 |
|---|---|---|
| 护栏滞回 | `crates/ylmcl-orchestrator/src/adaptive.rs` | 同一窗口压力 ≥3 或重试率 >5% 才减半并冷却 10s；一个信号只记压力 |
| 回退步长 | `crates/ylmcl-orchestrator/src/adaptive.rs` | 减半后首次爬升 +32，随后恢复 +16；仍永不 settle/revert |
| 失败熔断 | `crates/ylmcl-orchestrator/src/lib.rs` | 连续 10 失败或样本 ≥10 且失败率 >30% 时停止发起新文件，汇总 `FilesFailed{circuit_breaker}`，非 0 退出 |
| 熔断≠取消 | `crates/ylmcl-cli/src/main.rs` | 不发 `cancelled`，退出码仍是 install failure（3），不是 130 |
| 更新完整性 | `crates/ylmcl-cli/src/update.rs` | `url` 必须 https；新增必填 `sha256`（64 hex 形状）与可选 `signature` 字符串；坏清单一律报错 |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：**180 passed / 0 failed / 1 ignored**；`fmt --check` 与 `clippy -D warnings` 通过。
- 新增/改写测试：`a_single_retry_or_failure_does_not_halve`、`three_pressure_signals_halve_and_cool_down`、`a_retry_rate_above_five_percent_halves_even_below_three_signals`、`a_noisy_window_without_enough_signal_does_not_halve`、`the_first_ramp_after_a_backoff_uses_thirty_two`、`a_single_failure_does_not_open_the_circuit`、`the_circuit_opens_on_consecutive_failures`、`the_circuit_also_opens_on_a_failure_rate`、`ten_consecutive_failures_stop_the_install_early_without_cancelling`、`bad_manifests_are_loud_errors`、`an_http_manifest_url_is_rejected`、`a_manifest_without_sha256_is_rejected`、`signature_is_optional_but_must_be_a_string`、`a_sha256_that_is_not_64_hex_digits_is_rejected`、`the_four_outcomes_are_distinct`、`a_circuit_breaker_failure_is_an_install_failure_not_a_cancellation`、`cancellation_keeps_its_own_exit_code`。
- 真机（网络不干净，只作连通性证据）：`EXIT=3`，551.077s；`file_started=760`、`file_staged=757`、3 个失败（`twitch-6.5.jar`、`libraryjavasound-20101123.jar`、`jutils-1.0.0.jar`，均首字节 10s 超时）；熔断未触发（3 < 连续 10，失败率 3/760 < 30%），失败清单完整、无 `cancelled`、未提交。
- `git status --short fixtures/golden harness/LaunchOracle.cs fixtures/game` 为空；golden 未改。

残留：auto 降档仍只有单测覆盖；`sha256` 只校验形状不比对文件，`signature` 只保留字符串不验签；熔断只覆盖安装阶段，manifest 解析/计划阶段失败仍直接退出；干净网络下需对 128/64 各 3 次取中位数复测。

下一步：P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀。

## 第 13 轮工程汇报

阶段：P0 收尾（默认护栏、熔断止损、失败事件瘦身）。范围：`crates/{ylmcl-cli,ylmcl-download,ylmcl-orchestrator}`，10 个文件。

| 改动 | 文件 | 结论 |
|---|---|---|
| 默认护栏 | `crates/ylmcl-orchestrator/src/adaptive.rs`、`crates/ylmcl-cli/src/{config,main}.rs` | 不传 flag / 无配置文件 = `Guarded`：128 起跑、上限 128、只降不升；固定 N 不进自适应；`auto` 仍是 128→256 实验档 |
| 熔断止损 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-download/src/{manager,error,lib}.rs` | `FailureCircuit` 持有 `AbortHandle`，熔断时立即唤醒所有 `select!` 等待点；semaphore/重试/首字节/body 四处都受控 |
| 失败事件 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-cli/src/lib.rs` | 每文件一条 `file_failed`；终端 `failed` 带 `failures` 与结构化 `circuit_breaker`；`target`/`message` 转义后 640/1024 字节上限，整行 <4096 |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：**180 passed / 0 failed / 1 ignored**；`fmt --check` 与 `clippy -D warnings` 通过。
- 新增/改写测试：`the_guardrail_never_climbs_above_its_own_ceiling`、`the_default_is_a_guardrail_that_starts_at_128`、`auto_starts_at_the_fixed_default_and_may_climb`、`a_fixed_level_never_enters_an_adaptive_profile`、`the_circuit_breaker_aborts_in_flight_requests`、`a_file_failure_is_its_own_small_event`、`the_terminal_failure_line_carries_a_programmatic_circuit_marker_and_stays_small`；`one_failed_file_does_not_stop_the_rest_and_is_reported` 与 `ten_consecutive_failures_stop_the_install_early_without_cancelling` 改断言新事件结构。
- 真机（网络不干净，只作行为证据）：默认档 `EXIT=0`，110.870s，760 installed / 12 skipped / 0 concurrency 事件，`final_level=128`；固定 96 第一次 `EXIT=3`（2 个首字节超时、0 concurrency 事件），复用缓存重跑 `EXIT=0`，21.040s；auto `EXIT=3`，252.222s，1 条 `128 -> 144` ramp、1 个超时、无 `cancelled`。
- 熔断测试 40 个 `/stall` 在飞请求 463.2351ms 结束（判据 <5s，若逐个等 10s 需约 400s）。
- `git diff --name-only` 无 `fixtures/`、`harness/LaunchOracle.cs`、`_review-out/`；golden 未改。

残留：auto 降档仍只有单测；失败事件超长文本会截断（条数完整）；熔断只覆盖安装阶段；`sha256`/`signature` 仍只到形状层；真机网络不干净，耗时不作性能结论。默认 128 的上限=起点是止损决策，不是“128 最快”的结论（56.3s 与 85.5s 两次单采样相反），待干净网络复测。

下一步：P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀（便携 `data-rust` / 系统 `%APPDATA%\YLMCL-rust`）。

## 第 14 轮工程汇报

阶段：P0 收尾（下载源韧性、失败轮补救、终止行唯一）。范围：`crates/{ylmcl-download,ylmcl-orchestrator,ylmcl-cli}`，15 个文件，新增 `mirror.rs`/`health.rs`/`terminal_line.rs`。

| 改动 | 文件 | 结论 |
|---|---|---|
| 镜像三档 | `crates/ylmcl-download/src/mirror.rs`、`manager.rs`、`crates/ylmcl-cli/src/{config,main}.rs` | 默认 `auto`：官方在前、BMCLAPI 兜底；`bmclapi` 镜像在前；`official` 只官方；优先级 flag > 配置文件 > 内置 |
| 坏源冷却 | `crates/ylmcl-download/src/health.rs`、`manager.rs` | 3 分钟窗口 4 次失败进入冷却，基础 2 分钟 + host 散列 0~180s，再犯翻倍、上限 30 分钟；冷却不发请求、成功清零 |
| 校验降级 | `crates/ylmcl-download/src/manager.rs` | 镜像只用于带 sha1 的文件；sha1 不符先同源重试一次，再换源；无 sha1 只官方；全冷却返回 `AllSourcesCooling` |
| 失败重跑 | `crates/ylmcl-orchestrator/src/lib.rs` | `install_with_retry`：第一轮 `FilesFailed` 后发 `retry_started`，用缓存重跑；第二轮失败为 `RetryFailed`；熔断计数重置、不改退出码 130 |
| 终止行唯一 | `crates/ylmcl-cli/src/{lib,main}.rs` | `TerminalGate` 用 `Arc<AtomicBool>` 共享；panic hook 也 `claim` 后写 `internal error`；`done`/`failed`/`cancelled`/panic 恰好一条 |
| 新事件 | `crates/ylmcl-orchestrator/src/lib.rs`、`crates/ylmcl-cli/src/lib.rs` | `file_source{target,source_index,url,attempts}` 仅镜像成功时发；`retry_started{files}`；均为非终止行 |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：**201 passed / 0 failed / 1 ignored**；`fmt --check` 与 `clippy -D warnings` 通过。
- 新增测试：`every_known_host_maps_to_the_documented_path`、`unknown_hosts_have_no_mirror`、`auto_puts_official_first_and_bmclapi_puts_the_mirror_first`、`official_mode_and_artifacts_without_a_sha1_only_use_official`、`four_failures_inside_the_window_start_a_cooldown`、`a_cooling_host_is_skipped_until_the_cooldown_expires`、`a_repeat_offence_doubles_the_cooldown_and_a_success_resets_it`、`retries_a_checksum_mismatch_once_on_the_same_source_before_moving_on`、`a_cooling_primary_is_skipped_before_any_request_is_sent`、`every_source_cooling_is_a_distinct_error_without_a_request`、`a_mirror_success_is_reported_as_a_file_source_event`、`a_failed_round_is_retried_once_from_the_cache_and_succeeds`、`two_failed_rounds_report_retry_failed_and_never_cancel`、`the_download_source_follows_the_flag_then_the_file_then_auto`、`a_panic_writes_exactly_one_terminal_line`。
- 真机（网络不干净，只作行为证据）：默认档第一次 `EXIT=3`，`failures=134`、`circuit_breaker="10 consecutive files failed"`；第二次 `EXIT=3`，38.288s，`failures=125`、`circuit_breaker="5 of 15 processed files failed (more than 30%)"`。官方 assets 首字节 10s 超时触发 host 冷却，BMCLAPI 随后也被冷却，asset 对象全部 `AllSourcesCooling`。
- 因此“默认镜像请求=0”与“关掉官方域名仍装完”本轮只有 mock 测试证据，没有干净网络真机证据。
- `git diff --name-only` 无 `fixtures/`、`harness/LaunchOracle.cs`、`_review-out/`；golden 未改。

残留：host 级冷却会把共享 CDN 的故障放大成整轮 `AllSourcesCooling`（本轮 125/134 个失败由此产生），需要每 host 限流或网络/IO 双信号量缓解；无按 host 速率限制；`sha256` 仍只形状层、`signature` 不验签；窗口测量口径未修；默认镜像请求数与镜像成功路径待干净网络复测。

下一步：网络/IO 双信号量 + 进度落库 `.ylmcl/state.json`；然后 P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀。

## 第 15 轮工程汇报

阶段：P0 收尾（源记分竞争、冷却止损、重试轮避让）。范围：`crates/{ylmcl-download,ylmcl-orchestrator,ylmcl-cli}`，9 个文件。代码提交 `9f1b535`。

| 改动 | 文件 | 结论 |
|---|---|---|
| 源记分 | `crates/ylmcl-download/src/health.rs` | `rank` 依次比较：是否冷却中 → 窗口失败数 → 实测吞吐（≥3 样本）→ 最近是否成功 → 原始下标；无历史保持 `auto` 官方前、`bmclapi` 镜像前 |
| 冷却不喂熔断 | `crates/ylmcl-orchestrator/src/lib.rs` | `FailedFile.cooling/cooling_after`；冷却失败不计 `FailureCircuit`，也不计失败率；熔断原因仍走终止行 |
| 冷却等待 | `crates/ylmcl-download/src/manager.rs` | 全部候选冷却且最早 ≤ `cooldown_wait_limit`（默认 60s）时 sleep 到到期再试；等待可被 abort；超限返回 `AllSourcesCooling{retry_after}` |
| 重试避让 | `crates/ylmcl-orchestrator/src/lib.rs` | 首轮失败里冷却 >60s 的文件不重跑，发 `retry_skipped{target,reason}`；其余重跑；第二轮仍失败为 `RetryFailed`；不写 `cancelled` |
| 冷却不被在飞成功解除 | `crates/ylmcl-download/src/health.rs` | 冷却期内的成功只更新速度/最近成功，不清 `cooldown_until`/`level`；冷却期内的失败不延长、不重复播报；到期后的成功才清零升级 |
| 日志开关 | `crates/ylmcl-cli/src/{lib,main}.rs`、`crates/ylmcl-download/src/manager.rs` | `--verbose` 打开每次源尝试日志；默认关闭；`YLMCL_TRACE_SOURCES` 不再读取 |

证据：

- `cargo test --workspace --offline -- --test-threads=1`：**210 passed / 0 failed / 1 ignored**；`fmt --check` 与 `clippy -D warnings` 通过。
- 新增/改写测试：`a_source_without_history_keeps_the_configured_order`、`a_measured_slow_source_moves_behind_an_unmeasured_one`、`a_cooling_host_is_announced_once_per_trip`、`an_in_flight_success_does_not_lift_an_active_cooldown`、`a_failure_while_cooling_neither_extends_nor_reannounces`、`an_expired_cooldown_returns_the_host_to_the_ranking`、`waits_for_a_cooldown_that_returns_inside_the_limit`、`a_cooling_source_does_not_trip_the_failure_circuit`、`a_retry_round_skips_files_still_waiting_for_a_long_cooldown`。
- 真机默认档（最终代码，冷目录）：`EXIT=0`，101.857s；`done` 的 `final_level=64`、`initial=128`，1 条 128→64 backoff（6 个压力信号、重试率 2.19%）；760 installed / 12 skipped；622 个镜像成功 `file_source`，1 个官方 `resources.download.minecraft.net` host 冷却 208s 且只播报一次。
- 真机 `bmclapi`（最终代码，冷目录）：`EXIT=0`，71.631s；镜像 host 冷却 1 次 187s 后，182 次镜像尝试、651 个文件改走官方（630 assets + 21 libraries）；760 installed / 12 skipped；无 `cancelled`。
- 交接前的 `bmclapi` 记录是 240s 未完成（571/772）、787 次镜像请求、8 次冷却；本轮网络不同，**两个耗时都不作性能对比**。
- `git diff --name-only` 无 `fixtures/`、`harness/LaunchOracle.cs`、`_review-out/`；golden 未改。

残留：host 级冷却仍会把共享 CDN 的故障放大成整轮 `AllSourcesCooling`（第 14 轮 125/134 个失败），需要每 host 限流/网络 IO 双信号量；冷却等待是整文件阻塞，不重排其他文件；实测吞吐用单次 `elapsed`（含 TLS/首字节），首 3 个样本前一律按 1 MiB/s 未知值排序；`auto` 在真机上因镜像更快而大量走镜像，缺少干净网络下“官方优先”的稳定证据；窗口测量口径仍未修。

下一步：网络/IO 双信号量 + 进度落库 `.ylmcl/state.json`；然后 P1-1 Tauri v2 壳 + IPC 契约；数据目录必须带 `rust` 后缀。

## Verify

```bash
export NO_PROXY=127.0.0.1,localhost
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline -- --test-threads=1
```

- 本机只能 `--offline`
- 测试临时目录用 `target/test-tmp`，不要用 `%TEMP%`
- 当前结果：210 passed / 0 failed / 1 ignored

## CLI

```bash
cargo build -p ylmcl-cli --offline
./target/debug/ylmcl-cli.exe install --version 1.8.9 --game-dir <DIR> --json
# 需要看每次下载源尝试时加 --verbose（stderr；默认关闭）
```

不传 `--concurrency` 时先读 exe 旁 `ylmcl-cli.json`（或 `YLMCL_CONFIG`），没有配置文件就用 `Guarded`：128 起跑、上限 128、只降不升；`--concurrency N`（1..=256）或预设 `low/balanced/fast/max` 是固定档；`--concurrency auto` 是实验档：128 起跑、可 +16/+32 上探到 256，有压力才降，永不 settle。固定档同时作用于编排与下载。

不传 `--download-source` 时先读配置文件 `download_source`，没有再落到内置 `auto`（官方在前、BMCLAPI 兜底）；`--download-source official` 只走官方，`bmclapi` 镜像在前。镜像只用于带 sha1 的文件，无 sha1 的老库仍只走官方。配置文件示例：`{"concurrency":"auto","download_source":"bmclapi"}`。

候选在每个请求前重新排序：冷却中 → 窗口失败数 → 实测吞吐（≥3 样本）→ 最近是否成功 → 原始顺序；无历史时保持 `auto` 官方前、`bmclapi` 镜像前。全部候选都在冷却且最早 ≤60s 时会等到到期再发；超过 60s 才失败并带 `retry_after`。冷却中的 host 不再被在飞成功解除，也不会重复播报。`--verbose` 打印每次源尝试，默认关闭。

失败轮会自动用缓存重跑一次失败文件；只有第二轮仍失败才以 `EXIT=3` 退出。若唯一原因是冷却 >60s，该文件不重跑，发 `retry_skipped`，仍计入最终失败清单。

退出码：`0` 成功、`2` 参数错误、`3` 安装失败、`130` 取消。

## NDJSON 契约

`--json` 时 stdout 每行一个 JSON 对象。终止行每进程有且只有一条，取以下三者之一：

- `{"event":"done","outcome":{...}}`：安装成功，退出码 `0`；outcome 含 `gc`（`deleted` / `bytes_freed` / `kept`）、`quarantined`（无法恢复、已移入 `.ylmcl/quarantine/` 的旧事务）与 `concurrency{initial,final_level,note,windows}`
- `{"event":"failed","message":"...","failures":N,"circuit_breaker":null|"..."}`：安装或参数失败，退出码 `3` / `2`；每个失败文件另有一条 `file_failed{target,message}`，终端行只带计数与熔断原因
- `{"event":"cancelled"}`：收到 Ctrl+C，退出码 `130`

`state`、`file_started`、`file_failed`、`file_source`、`retry_started`、`retry_skipped`、`committed` 等是非终止事件；orchestrator 的 `failed` 事件也计入终止行，CLI 不会再补写一条。cancel 不是失败，orchestrator 不会为它发 `failed`。`file_source` 只在“实际服务源不是候选首位”（`source_index>0`）时发，下标是 `expand_sources` 后的原始下标；`retry_started{files}` 标记失败轮缓存重跑，`retry_skipped{target,reason}` 标记因冷却未到期而跳过的文件。

终止行互斥由 `TerminalGate::claim` 统一把关：`done` / `failed` / `cancelled` 与 panic hook 四条路径都先申请再写；panic 写 `{"event":"failed","message":"internal error: ..."}`。`InstallEvent` 的分类是穷尽 `match`，新增事件变体时必须同步分类表。

## 安装副作用

- 下载缓存默认在 `<game-dir>/.ylmcl-download-cache`；安装成功后按 `CacheGcPolicy` 做一次 best-effort GC（默认闲置 30 天 / 总容量 8 GiB），失败只 warning。
- 无法恢复的旧事务目录会移入 `<game-dir>/.ylmcl/quarantine/`，并出现在 outcome 的 `quarantined`；移不动时仍继续安装。

## 已知差异

- 计划层默认不读盘，classpath 的“文件是否存在”由调用方注入（`build_classpath_with`）；真正启动进程的调用方必须传 `|path| path.exists()`。旧启动器本来就只把盘上存在的 jar 放进 classpath，因此 jar 已存在时的结果一致；纯计划层为了 golden 可测而默认全部视为存在。

## Golden fixtures

`fixtures/golden/launch-plans.json` 保存旧启动器的 classpath / JVM args / game args 对照；
`fixtures/README.md` 记录 oracle 再生成步骤。
