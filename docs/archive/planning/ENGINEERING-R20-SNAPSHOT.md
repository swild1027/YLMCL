# R20 交付时的工程说明快照

历史来源：HEAD dcb31d0 的根 README，2026-10-30 整理。以下保留交付声明、逐文件索引和历史用法，不作为当前完成状态或现行协作规则。当前状态见 [ROADMAP](../../ROADMAP.md)，本轮独立判断见 [验收报告](../ACCEPTANCE-2026-10-30.md)。历史 file:line 需对照当时提交。

---

# YLMCL Rust

> **协作约定：只有 ds-executor、ds-reviewer、gpt-executor、gpt-reviewer 四个固定代号，不代表角色定位。各自目录是向其他 agent 表达工程想法、发现、修改与计划的协作区，不是自我批评或反思区；不按任务另建 agent 文件夹。结构化表达规则见 [agents/README.md](../../../agents/README.md)。**

Rust 版 Minecraft 启动器的**内核 + headless CLI + React 前端预览**。项目从 C#/WinForms 产品线迁移而来，版本解析、安装计划、下载与事务由独立 Rust 层负责；新的桌面前端位于 [`frontend/`](../../../frontend/README.md)。

> 目前可实际安装游戏的入口是 `ylmcl-cli install`。新前端已提供本地 mock 交互与六种群系主题，不连接业务后端；契约 v1 已落地，Tauri 壳已用 `tauri::ipc::Channel` 接真实事件流（第 20 轮）。Tauri 窗口壳独立于现有 Rust workspace。
> 当前对外产品仍是 C# WinForms `v2.0.0-dev.19`；Rust 线尚未接入产品。

## 1. 当前状态

| 项 | 值 |
|---|---|
| 阶段 | P0-0 .. P0-7 完成；第 17 轮共享内核安全收口、契约 v1 闭环；第 18 轮 B1 共享应用服务；第 19 轮服务终态保证、natives 跟随提交、真实启动链路；第 20 轮 natives 自证恢复、提交真相单一所有者、有界队列、Tauri `Channel` |
| 产品形态 | headless CLI + 独立 React 前端预览 / Tauri 窗口壳；尚未组成真实 GUI 启动器 |
| 版本 | `ylmcl-rust 0.1.0`（Rust 线独立版本空间） |
| 测试 | **306 passed / 0 failed / 1 ignored**（21 个测试 target） |
| crate | 7 个：core、storage、download、orchestrator、contract、cli、app |
| Rust 文件 | 54 个（`crates/`，含单元测试与集成测试）；壳另有 24 个（`frontend/src-tauri/`） |
| fixtures | 13 个文件；5 个 golden 场景 |
| 历史快照 | `ylmcl_work` @ `979e5ff`（第 14 轮文档提交 `58c0b65`） |
| 真机验证 | 1.8.9 全量 772 planned / 760 installed / 12 skipped / 145,856,984 bytes |

唯一 ignored 测试是 `real_mojang_plan_smoke`：它需要真实网络，默认不跑；其余测试全部离线可重复。

## 2. 快速开始

### 2.1 依赖

- Windows 10/11 x64
- Rust stable（2021 edition）
- MSVC C++ x64 Build Tools + Windows SDK（链接 `reqwest`/rustls 需要）
- 首次构建需要能访问 crates.io；本机已缓存依赖时可用 `--offline`

### 2.2 构建与验证

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline -- --test-threads=1
cargo build --release -p ylmcl-cli --offline
```

测试临时目录固定使用 `target/test-tmp`，不要依赖 `%TEMP%`。本地 mock HTTP 测试需要：

```bash
export NO_PROXY=127.0.0.1,localhost
```

本机已验证过的工具链（仅作参考，不是项目硬编码）：

- cargo：`C:/Users/<用户>/.cargo/bin/cargo.exe`
- MSVC：`A:/Engineering Softwares/VS/VC/Tools/MSVC/14.51.36231`
- Windows SDK：`A:/Windows Kits/10`
- C 编译器 wrapper：`_handoff_build/YLMCL_2.0_AI_HANDOFF_2026-10-27/env/ylmcl_cc_wrapper.bat`

### 2.3 安装一个版本

```bash
./target/release/ylmcl-cli.exe install \
  --version 1.8.9 \
  --game-dir D:/mc-test \
  --json
```

加 `--verbose` 会在 stderr 打出每次下载源尝试；默认关闭。

不传 `--concurrency` 时先读 exe 旁 `ylmcl-cli.json`（或 `YLMCL_CONFIG`），没有配置文件就用 `Guarded`：128 起跑、上限 128、只降不升。`--concurrency N`（1..=256）或预设 `low/balanced/fast/max` 是固定档；`--concurrency auto` 是 128→256 实验档。

不传 `--download-source` 时同样先读配置文件，再落到内置 `auto`（官方优先、BMCLAPI 兜底）。`official` 只走官方，`bmclapi` 镜像在前。

配置文件示例：

```json
{"concurrency":"auto","download_source":"bmclapi"}
```

### 2.4 启动一个已安装的版本

```bash
./target/release/ylmcl-cli.exe launch \
  --version 1.21.11 \
  --game-dir D:/mc-test \
  --java "C:/path/to/java.exe" \
  --player-name Dev \
  --memory-mb 2048 \
  --wait --timeout 120000
```

`--java` 省略时依次试 `JAVA_HOME`、`PATH` 与常见安装根，逐个探测主版本；找不到或版本不符会在错误里列出每个候选、来源与探测结果。默认只报 `process_started`（进程已启动）；加 `--wait` 才等退出码，超过 `--timeout` 会终止子进程。`--json` 输出 `state`（`process_started` / `exited`）、`pid`、`exit_code`、`timed_out` 与候选列表，没有“已进入游戏”这种未观测状态。

### 2.4 退出码

| 码 | 含义 |
|---|---|
| 0 | 成功 |
| 2 | 参数/配置错误 |
| 3 | 安装失败（含失败轮重跑后仍失败、熔断） |
| 130 | 用户取消（Ctrl+C） |

## 3. 开发进程

### 3.1 P0：迁移内核

| 阶段 | 内容 | 状态 | 迁移前提交 |
|---|---|---|---|
| P0-0 | 行为基线与 golden fixtures | 完成 | `239f61b` `e0c104a` |
| P0-1 | 安装事务与原子写 | 完成 | `663ec7f` |
| P0-2 | 统一下载管线 | 完成 | `558a15f` `63aef2b` `fad5348` |
| P0-3 | 纯函数 `resolve_install_plan` | 完成 | `074f153` |
| P0-4 | 安装编排器 | 完成 | `04c6587` + audit fix 1–8 |
| P0-5 | headless CLI + 真实 1.8.9 端到端 | 完成 | `d5ef78a` `37b6855` `0fd1cf0` `2fc6357` `a6efeef` `79e0654` `ba8951f` |
| P0-6 | 下载并发化 + 缓存 GC + 隔离返回 | 完成 | `83727b4` `d055235` `2c6fa9d` `f641d05` |
| P0-7 | 内核对齐与收敛（行为零变化） | 完成 | `86dc3be` |

### 3.2 维护轮：从“能装”到“可交付”

| 轮 | 主题 | 关键结果 | 提交 |
|---|---|---|---|
| 第 9 轮 | 安装内核性能与一致性 | 单次哈希、提交判据唯一、JVM/classpath 单权威、计时拆分、`--concurrency` 档位、取消优先 | `9cc0cf9` / `dd7d617` |
| 第 10 轮 | 自适应并发 | 4s 窗口、按吞吐/重试升降档、慢首字节与 body idle 分离、JSON 档位轨迹 | `a67af48` / `58a965b` |
| 第 11 轮 | 默认档与失败隔离 | 默认固定 128、`auto` 降为 128 起步护栏、单文件失败隔离、版本单一来源、update.json 契约（未接线） | `769edeb` / `44c4ed6` |
| 第 12 轮 | 护栏滞回与熔断 | 3 信号或 5% 重试率才减半、回退后首次 +32、连续 10 失败或 30% 失败率熔断、update 补 https/sha256/signature | `b43ddb4` / `cd33864` |
| 第 13 轮 | 默认护栏与止损 | 默认 `Guarded` 128 只降不升；`auto` 保留 128→256 实验档；熔断用 `AbortHandle` 中断在飞请求；失败事件拆成 `file_failed` + `failed{circuit_breaker}` | `e0583b8` / `084842a` |
| 第 14 轮 | 下载源韧性 | `auto/official/bmclapi` 三档、host 冷却、sha1 同源重试、失败轮缓存重跑、终止行唯一 | `979e5ff` / `58c0b65` |
| 第 15 轮 | 源记分竞争与冷却止损 | 候选按冷却/失败数/最近成功/实测吞吐排序；冷却不再喂熔断；<=60s 冷却等待到期；重试轮跳过未到期冷却；`--verbose` 替代 `YLMCL_TRACE_SOURCES` | `9f1b535` |
| 第 17 轮 | 共享内核安全收口与契约闭环 | 恢复只回滚本事务创建的文件（existed 标记）、路径别名/穿越校验、未知 manifest 版本保留、跨卷 part 发布、natives 整目录原子换、缓存复制代替硬链接、跨进程缓存锁与 GC 跳过；契约统一终态 JobTerminal、EventCoalescer 永不丢终态、命令 DTO 与版本边界 | `4e0e92c` / `08c55cc` |
| 第 18 轮 | 共享应用服务 B1 | `AppService` 统一 list_versions/start_install/cancel/status/wait；一次只跑一个安装任务，每任务独立取消与唯一终态；CLI 改走同一服务，JSON 行与退出码不变 | `523fb1d` |
| 第 19 轮 | 服务终态保证、natives 跟随提交、真实启动 | panic/取消/失败/成功都落到唯一终态，取消在 prepare 的 HTTP 轮询中生效；natives 走 `natives-pending.json` 日志随提交提交或回滚，遗留 `.<name>.previous-*` 下次运行收尾；事件经契约合并队列并显式报告丢弃量；`launch` 命令做 Java 探测、拼参数、起进程、拿退出码；CLI 不再直接依赖 download/orchestrator | `d2d0975` / `d8e8fc5` |
| 第 16 轮 | 冷却止损与契约 v1 | 重试轮冷却预算 4 分钟；冷却等待不占并发许可；冷却文案去调试格式；新 `ylmcl-contract`：单一事件/错误序列化、有界合并队列、四个命令、六类错误、`data-rust` 数据目录；`EventWriter` 终止行 claim；fixtures 干净检出 | `6f02969` |

测试数量随轮次变化：137 → 150 → 161 → 174 → 180 → 201 → 210 → 224 → 256 → 263 → 293 → **306**。

### 3.3 第 15 轮要点

- 源选择是记分竞争，不是固定顺序：冷却中 → 窗口失败数 → 实测吞吐（≥3 样本）→ 最近是否成功 → 原始顺序。无历史时 `auto` 官方前、`bmclapi` 镜像前。
- 冷却不是故障：`AllSourcesCooling` 不喂 `FailureCircuit`；最早冷却 ≤60s 时等到到期，超过上限才失败。失败轮只重跑非冷却原因的文件，未到期冷却逐文件发 `retry_skipped`。
- 冷却中的在飞成功不会解除冷却，冷却中的失败不会延长或重复播报；同一 host 每次冷却只打一条日志。
- `--verbose` 是唯一源尝试日志开关，默认关闭；不再读取 `YLMCL_TRACE_SOURCES`。
- 真机（网络不干净，只作连通性证据）：默认档 `EXIT=0` 101.857s，760 installed / 12 skipped，1 次 128→64 backoff；bmclapi 档 `EXIT=0` 71.631s，镜像 host 冷却 1 次后 651 个文件改走官方。交接前的 bmclapi 240s 未完成（571/772）与这些数字网络不同，**不作性能对比**。
- 残留：host 级冷却仍会放大共享 CDN 故障；冷却等待阻塞整文件；吞吐样本含 TLS/首字节；窗口测量口径未修。

### 3.4 第 16 轮要点

- 冷却止损分两档：第一轮仍只等 60s；失败重跑轮上限 240s，并在源码常量与 README 写明这是“最后一搏”。事务语义不变，真失败仍整轮不提交。
- 冷却等待不再先拿并发许可：先判定冷却是否能在预算内到期，到期后才排队取许可；等待期间可被取消/熔断 abort 打断。新增测试用 available_permits 计数验证。
- 用户可见冷却文案不再漏 Rust 调试格式：输出“78.6s”和去重后的域名清单，不再出现 Some(78.64s) 或 ["https://…"]。
- 新 crate ylmcl-contract 是唯一契约来源：InstallEvent 分类、事件 JSON、失败行、命令面、错误码、合并队列、数据目录都在这里；CLI 只做参数与输出，不再保留第二份序列化。
- 合并队列：16–50ms 窗口、有界容量；满时丢最旧的中间态并计数，终态永不丢。Tauri 层把 flush 结果送 `tauri::ipc::Channel`，第 20 轮已接线（见 3.8）。
- 命令面最小四个：list_versions / start_install(job_id) / cancel(job_id) / status(job_id)；错误码区分 InvalidArgument / NetworkFailed / SourceCooling / Cancelled / Committed / InstallFailed。
- 数据目录统一带 rust 后缀：便携 data-rust、系统 %APPDATA%\YLMCL-rust；游戏目录内仍是 <game>/.ylmcl。
- EventWriter 现在对终止事件 claim 后再写，Failed 不再只 observe；panic hook 共用同一个 TerminalGate，保证恰好一条终止行。
- fixtures/home 不再假设存在：launch_plan 与 install_plan_parity 先 create_dir_all，干净检出可跑。
- 真机（网络不干净，时间不作性能证据）：auto 档 208.007s、EXIT=0，760 installed / 12 skipped，498 个镜像 file_source、0 次冷却、final 208；bmclapi 档 89.551s、EXIT=0，637 个镜像 file_source、1 次镜像 host 冷却（187s），第一轮全部救回，没有触发重试轮。
- 残留：Tauri 壳未接、Channel 未实测；sha256/signature 只到形状层；自动更新未接线；窗口测量口径未修。

### 3.5 第 17 轮要点

A（内核安全，`4e0e92c`）：

- 恢复不再误删：apply 前把“目标原本是否存在”写进 `.applied` 标记（JSON `{sha1, existed}`）；回滚只删本事务创建的文件（`existed=false` 且内容仍是本事务写入的 sha1），旧裸 sha1 标记一律不授权删除，重复恢复幂等。
- 路径校验：recover 校验 manifest 每条相对路径；拒绝 ADS、结尾点/空格、控制字符与设备名别名（CON/NUL/COM1…）；未知 manifest 版本不删除任何东西，保留事务供人工恢复。
- 跨卷：staged part 先写到 staging 同卷的 incoming 文件再原子换名，part 在另一卷也能提交。
- natives：先解压到 `.<name>.tmp-<pid>`，再整目录原子换；失败把旧目录换回。natives 位于 `home/cache/natives`，不在事务 target_root 内，因此没有走 stage_file，这是本轮明确记录的偏离。
- 缓存：缓存 blob 改为复制进 staging（硬链接与源同 inode，跨卷 rename 必失败）；新增跨进程缓存锁（`create_new` + 30 分钟 stale 回收），覆盖缓存校验与下载，GC 跳过持锁 blob。

B（契约闭环，`08c55cc`）：

- 结果序列化收进契约（outcome、concurrency report、done/cancelled 行），CLI 再导出，`ylmcl_cli::outcome_to_json` 路径不变。
- `TerminalOutcome` + `JobTerminal`：done/failed/cancelled/panic/consumer_closed 只有一个赢家；CLI 全链共用一个实例，顺带去掉旧的多个 `TerminalGate`。
- `EventCoalescer`：Progress 合并且可丢，Control 满时返回 Backpressure 而不是丢状态，Terminal 永不丢且最后出队；disconnect 释放缓冲并计数。
- 命令 DTO（start/cancel/status/list_versions）与版本边界（`MIN_CONTRACT_VERSION..=CONTRACT_VERSION`、`check_peer_version`）：纯 serde、无 Tauri 类型、无假实现。
- 证据：`cargo test --workspace --offline -- --test-threads=1` → 256 passed / 0 failed / 1 ignored；`cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- 残留：EventCoalescer 尚未接到 CLI 事件通道（本轮只修语义与测试）；跨卷发布没有真实第二卷测试（逻辑覆盖，标记未实测）；命令 DTO 只是契约，应用服务与任务隔离未实现；Tauri 壳与前端仍未接线。

### 3.6 第 18 轮要点（B1 共享应用服务，`523fb1d`）

- 新 crate `ylmcl-app`：`AppService` 一次只允许一个安装任务；`start_install` 立即返回 job_id，`status` 返回真实进度/终态快照，`cancel` 只回答“已受理”，最终是否取消由 `wait`/事件流给出，两者不再混成一个字段。
- 元数据与计划只算一次：`crates/ylmcl-app/src/install.rs:124` 的 `prepare` 取 manifest → version → plan → asset index，再交给 `install_with_retry`；CLI 不再自己摸 manifest 或重复解析 asset index。
- CLI 仍负责参数与输出：`crates/ylmcl-cli/src/main.rs` 只做 DTO 映射、事件写行与退出码；`crates/ylmcl-cli/src/lib.rs` 删掉第二份 `resolve_version_url`。
- 证据（离线）：`cargo test -p ylmcl-app` → 8 passed；workspace → **263 passed / 0 failed / 1 ignored**；fmt/clippy 通过。真机 1.8.9（`--concurrency 32 --json`，BMCLAPI 兜底）EXIT=0，760 installed / 12 skipped / 734 asset objects / 145,856,984 bytes。
- 残留：只支持单安装任务，已结束任务只保留 4 个（`RETAINED_JOBS`）；`EventCoalescer` 还没接进 CLI 事件通道；Tauri 壳与前端仍未指向该服务。

### 3.7 第 19 轮要点（服务终态、natives 跟随提交、真实启动，`d2d0975` / `d8e8fc5`）

- 终态唯一：`crates/ylmcl-app/src/install.rs` 的 prepare 三次 HTTP 改走可取消请求（25ms 轮询取消），取消不再等比 60s 超时；pipeline panic 在派生任务里捕获并转成结构化失败，`status`/`wait` 对已死任务仍能回答；`CancelHandle` 是 CLI 唯一取消面，死代码 `cancellation_handle` 已删。
- natives 与提交同生共死：仍是“不进事务”的既定方案，但整棵树先解压到 `.<name>.staged`，在 stage marker 前写下 `.ylmcl/natives-pending.json`（记录 marker sha1）再换名；commit 成功 → finish，commit 失败 → 换回旧树并删日志；下次运行按 marker 判定“已提交/未提交”自动收尾。旧版发布方式留下的 `.<name>.previous-<pid>` 在 natives 阶段被收尾。
- 事件通道：契约的 `EventCoalescer` 接进服务的转发器，760 文件安装只发有界批次，并显式发出 `ProgressDropped`；订阅端完全不读时会先拿到 `Lagged(n)`，终态仍在环内。真机 1.21.11 安装（4669 文件）采样 CLI 工作集稳定在 67–72 MB，没有随文件数线性上涨。
- 真实启动链路：新增 `LaunchRequest`/`LaunchReport` 与 `AppService::launch`。Java 依次取 `--java` → `JAVA_HOME` → `PATH` → 常见安装根，逐个探测主版本，报告带每个候选的来源与判定依据；找不到或版本不符是明确的参数错误。命令行是 plan 的 JVM 参数 + 主类 + 游戏参数；`process_started` 与 `exited` 是两个状态，从不声称“已进入游戏”，`--wait` 轮询退出码，超时则终止子进程。
- 依赖边界：`crates/ylmcl-cli` 的 `Cargo.toml` 去掉 `ylmcl-download`/`ylmcl-orchestrator`；`InstallEvent`/`InstallState`/`SourceMode` 经 `ylmcl-contract` 暴露，安装与启动都经 `ylmcl-app`。原先由两条 CLI 测试覆盖的 metadata 复用逻辑在 `crates/ylmcl-app/src/metadata.rs` 有自己的单测。
- 证据（离线）：workspace **293 passed / 0 failed / 1 ignored**（21 target）；`cargo fmt --all -- --check` 与 `clippy --workspace --all-targets -D warnings` 通过；golden 未改。
- 真机：
  - 1.21.11 全量安装（`--concurrency auto`，共享缓存）：EXIT=0，4669 installed / 4591 asset objects / 553 MB，最终档位 54；二次安装 0 installed / 全跳过。
  - 启动：`launch --version 1.21.11 --java <delta(21)> --wait --timeout 120000` → 游戏窗口出现，关闭窗口后 `process 155820 exited with code 0`；同一命令 `--timeout 25000` 超时路径输出 `did not exit within 26653 ms and was terminated`。
  - Java 缺失：`launch --version 1.8.9` → `error: no Java 8 runtime answered; inspect: …`，EXIT=2。
  - 版本不符：`--java <Java 21 的 java.exe>` 配 1.8.9 → 错误里明确写 `(explicit --java: Java 21)`，EXIT=2。
  - 遗留 natives：把 `<game>/cache/natives/1.8.9` 改名成 `.1.8.9.previous-424242` 后重装 → 日志 `natives recovery: restored a legacy backup at …\cache\natives\1.8.9`，之后 siblings 清理干净。
- 残留：服务仍只支持单安装任务且只保留 4 个已结束任务；事件合并只在服务侧，Tauri 侧 `Channel` 适配未做；启动不处理账号（离线名直接透传），没有账号/皮肤校验；`in_game` 类状态刻意不存在，等日志/窗口观测再谈。

### 3.8 第 20 轮要点（natives 自证恢复、提交真相单一所有者、有界队列、Tauri Channel，`312f773` / `3c7abe9` / `683cb12`）

- 提交真相只有一个所有者：`crates/ylmcl-storage/src/install.rs` 新增 `CommitState` 与 `transaction_commit_state(state_dir, id)`（经 `crates/ylmcl-storage/src/lib.rs` 导出），只读 `.ylmcl-txn-<id>/manifest.json` 的 `state`。目录不存在回 `None`；目录在但无清单回 `Uncommitted`（只有暂存负载，任何目标都还没被替换）；清单版本或 id 对不上直接报错，不猜；id 含 `/`、`\`、`..` 在拼路径前就被拒。
- natives 恢复会自证，也会问事务本身：`crates/ylmcl-orchestrator/src/natives.rs` 的 `validate(journal, record, natives_root)` 要求 `destination` 的父目录就是本实例 `cache/natives`、叶子是普通文件名、`staged`/`previous` 必须等于由该名字派生的兄弟名，否则 `NativesJournalUnverified` 且日志与目标原样保留。`marker_sha1` 降级为诊断字段；marker 字节相同但事务未提交时，恢复会打印 `the marker bytes match but transaction … never committed` 并照常回滚（测试 `identical_marker_bytes_without_a_commit_roll_back` 点名这个场景）。
- 顺序也是证据：`install_inner` 把 natives 恢复提到 storage `recover` 之前——storage 恢复会删掉已提交事务目录，那是 natives 日志唯一能问的对象。
- 中间队列有界：`InstallOptions.progress` 改成有界 `mpsc::Sender`，新增 `progress_dropped: Option<Arc<AtomicU64>>` 与 `offer_progress(…)`（`try_send`，满则计数，不阻塞安装任务）；`crates/ylmcl-app/src/install.rs` 用 `config.progress_capacity`（默认 1024）建通道，`forward_events` 把“合并器丢弃 + 通道丢弃”合成一个 `ProgressDropped`，订阅端用 delivered + dropped 得到真实采样率，终态仍在流末尾。
- 壳与 Channel：`crates/ylmcl-contract/src/commands.rs` 新增 `JobEventDto`（`tag` = kind，Progress / ProgressDropped / Finished）与 `JobOutcomeDto`（`tag` = state，Succeeded / Cancelled / Failed），只加字段不改名。`frontend/src-tauri/src/lib.rs` 新增 `shell_data_dir()` 与 `ShellPaths`，`.setup` 建目录、把 `config.cache` 指到 `<data_dir>/cache`；`service::data_directory` 给前端读。`frontend/src/lib/tauriGateway.ts` 的 `nativeTransport.subscribeJob` 走 `Channel<JobEventDto>` + `invoke("subscribe_job", …)`，传输不支持时显式报错，不回退 mock。WebView2 缺失由 `frontend/src-tauri/src/main.rs` 的 `MessageBoxW` 给出可操作提示（含官方下载链接），不是白屏。
- 证据（离线）：workspace **306 passed / 0 failed / 1 ignored**（21 个测试 target，28 行 `test result`）；`cargo fmt --all -- --check`、`clippy --workspace --all-targets --offline -- -D warnings` 干净；golden 一字未改。壳 `cargo check --offline` 通过（tauri 2.12.5）；前端 `tsc -b`、`tsx --test tests/*.test.ts`（39 pass）、`prettier --check`、`vite build`（index 282.00 kB）全绿。
- 真机安装：1.8.9 EXIT=0，760 installed / 12 skipped / 734 asset objects / 145,856,984 bytes，末三条事件是 `committed` → `state:succeeded` → `done`，`transaction_id=55652-1793339595583820900-0`。1.21.11（独立目录，不传 `--concurrency`）EXIT=0，4669 installed / 4591 asset objects / 553,307,158 bytes，末条 `done` 是终态，`transaction_id=55836-1793339699822883100-0`。
- 真机启动：本机 `.minecraft/runtime` 只有 delta(21)/epsilon/gamma-snapshot(17)，**没有 Java 8**；`launch --version 1.8.9`（不带 `--java` 与带 `--java <Java 21>`）两次都是 EXIT=2，错误 `error: no Java 8 runtime answered; inspect: … (explicit --java: Java 21)`。1.8.9 的 EXIT=0 启动在本机不成立，已如实记录；改以 1.21.11 + delta(21) 验证启动链路：`process 55704` 起、日志到 `Render thread` 建完贴图集、60s 后 `did not exit within 60446 ms and was terminated`（超时终止路径）。
- 接手关系：`crates/ylmcl-orchestrator/tests/install_orchestrator.rs` 的 `publishing_natives_replaces_the_old_directory_in_one_swap` 与 `a_failed_swap_keeps_the_previous_natives_directory` 两条集成测试的语义，已由 `crates/ylmcl-orchestrator/src/natives.rs` 的 `publish_swaps_the_tree_and_leaves_the_journal` 与 `a_failed_swap_keeps_the_previous_tree` 两个单测接手。
- 新增/改动测试：storage `commit_state_is_none_when_no_record_exists`、`commit_state_is_answered_by_the_manifest_not_by_leftover_bytes`、`commit_state_refuses_ids_it_cannot_resolve_safely`、`commit_state_refuses_manifests_it_cannot_trust`、`recovery_never_deletes_a_preexisting_file_with_the_same_bytes`、`a_legacy_marker_never_authorizes_a_delete`、`recovery_removes_a_file_this_transaction_created_and_is_idempotent`、`recovery_restores_the_backup_twice_without_losing_it`、`a_future_manifest_version_is_kept_for_manual_recovery`、`windows_name_aliases_are_rejected`；natives `recover_rolls_back_when_the_transaction_never_committed`、`recover_keeps_the_tree_when_the_transaction_committed`、`identical_marker_bytes_without_a_commit_roll_back`、`a_journal_pointing_outside_the_natives_root_is_refused`、`a_forged_sibling_path_is_refused`、`publish_refuses_to_overwrite_an_unsettled_journal`、`publish_swaps_the_tree_and_leaves_the_journal`、`a_failed_swap_keeps_the_previous_tree`；app `a_stalled_consumer_leaves_a_bounded_queue_and_a_drop_count`、`progress_dtos_render_the_jobs_own_asset_directory`、`dropped_and_terminal_dtos_keep_their_identity`；contract `job_channel_messages_use_stable_tags_and_round_trip`、`a_succeeded_outcome_keeps_the_install_outcome_shape`。
- 残留（分两层看）：**结构保证**——提交真相只问清单、natives 路径自证（父目录 + 派生兄弟名）、通道有界且丢弃可数、终态唯一且仍在流末尾、CID 类不可信清单拒绝加载；**实测侥幸**——本机没有 Java 8，1.8.9 的启动没验成，1.21.11 只在 delta(21) 下跑过；`tauri::ipc::Channel` 只到 `cargo check` + 前端单测层，真实窗口里的事件流压力（长任务、断连重订阅、丢弃率）留到第 21 轮；跨卷发布仍只有逻辑覆盖、没有真实第二卷；`progress_dropped` 只在单测里被灌到饱和，真机没造出丢弃。
- 下一步：第 21 轮 M1 收口（壳内事件流压力实测、实例页的真实写路径、打包产物在新机可用），细项见 3.9 与 [`docs/ROADMAP.md`](../../ROADMAP.md)。

### 3.8a 第 20 轮续：库身份、权威快照、终态单次发布与 1.8.9 真机

- 实例文档的库身份含版本：`crates/ylmcl-core/src/install_plan.rs` 的 `instance_library_key` 原键是 `{group}:{artifact}:{classifier}{@ext}{|native}`，丢掉 version；1.8.9 里 osx-only 的 `lwjgl 2.9.2-nightly-20140822` 覆盖了 `2.9.4-nightly-20150209`，实例文档只写出 34 条库，启动报 `java.lang.NoClassDefFoundError: org/lwjgl/opengl/OpenGLException`。现在键为 `{group}:{artifact}:{version}:{classifier}{@ext}{|native}`，`crates/ylmcl-core/tests/instance_document.rs` 的 `libraries_of_two_versions_are_both_kept_in_the_instance_document` 断言两个版本同时保留、坐标完全相同的一条仍然合并。官方 1.8.9 文档 37 条库在新键下 0 重复（不含 version 时恰好 3 组重复：lwjgl / lwjgl_util / lwjgl-platform）。classpath 侧本来就用完整路径去重（`crates/ylmcl-core/src/libraries.rs:388-429 build_classpath`），不存在同类缺陷。
- 任务权威快照：`crates/ylmcl-contract/src/commands.rs` 的 `JobStatusSnapshot` 新增 `outcome`、`failed_files`（最多 64 条，同 target 只更新 message）、`failed_files_dropped`、`reason`；全部是 additive 字段（since contract version 20），空时省略，旧形状 `{"job_id":"job-1","state":"committed"}` 仍可解析。
- 终态单次发布：`crates/ylmcl-app/src/job.rs` 的 `finish()` 用 `finished: AtomicBool` 的 `swap` 抢占，第二次终态写入直接返回，reason 在 outcome 之前落位。
- 行为表（三行都有测试）：

| 场景 | 期望 | 证据 |
| --- | --- | --- |
| 迟订阅：任务结束后才 `subscribe` | 不重放历史，`Err(broadcast::error::TryRecvError::Empty)`；快照给出 committed + outcome，可重复读 | `crates/ylmcl-app/tests/app_service.rs` 的 `a_reconnect_after_the_end_reads_the_terminal_fact_from_the_snapshot`、`a_job_answers_its_terminal_facts_without_any_subscriber` |
| 断连重连：运行中掉线再订阅 | 新订阅者从下一条事件继续，终态不丢；Running 时 outcome/reason 都是 None | `a_late_subscriber_joins_a_running_job_and_reaches_the_terminal_event` |
| 取消与失败同时发生 | prepare 阶段取消优先（`crates/ylmcl-app/src/install.rs:392-400` 注释）；进入安装后按 orchestrator 实际返回：`OrchestratorError::Cancelled` → Cancelled，其余 → Failed | `a_cancelled_job_says_who_stopped_it`、`a_failed_job_names_its_files_and_its_reason` |

- 五类兼容差异落点（只定位置，不写实现；与 `docs/COMPATIBILITY.md` 的模块边界一致）：来源 → contract `SourceMode` + `AppConfig.manifest_url` + `crates/ylmcl-app/src/metadata.rs`；格式与继承 → `crates/ylmcl-core/src/install_plan.rs:317 VersionGraph`、`:409 pub trait LoaderAdapter`、`:432 LoaderRegistry`、`:758 merge_instance_arguments`、`crates/ylmcl-core/src/launch.rs:342 inheritsFrom`；安装器步骤 → `install_plan.rs:211 natives`、`crates/ylmcl-orchestrator/src/natives.rs`、`crates/ylmcl-app/src/install.rs`；Java 与平台 → `install_plan.rs:167 JavaRequirement`；目录布局 → `install_plan.rs:269 PlanPaths`、`:52 TargetRoot`、`:179 PlanLayout`、contract `lib.rs:935 data_dir` / `:945 select_data_dir`、壳 `shell_data_dir`。规则与占位符只有一处：`crates/ylmcl-core/src/context.rs:109 rule_matches`、`crates/ylmcl-core/src/arguments.rs:27`。第三处重复记欠账（归 launch）：`install_plan.rs:758 merge_instance_arguments` 与 `launch.rs:345-380` 各有一套实例参数继承。
- 真机（2026-10-30，本机补装 Temurin JRE 8u504 到 `target/test-tmp/java8`）：1.8.9 安装 EXIT=0（760 installed / 12 skipped / 734 asset objects / 145,856,984 bytes；实例文档现在 37 条库，同时保留 2.9.4 与 2.9.2）；启动 `launch --version 1.8.9 --java <JRE8> --wait --timeout 180000` 进主菜单后点 Quit Game，日志 `Stopping!` → `SoundSystem shutting down...` → `process 65212 exited with code 0` → `LAUNCH_EXIT=0`。
- 前台取回的做法（否则模拟点击一律无效）：先 `SetWindowPos(HWND_TOPMOST)`，再 `keybd_event` 模拟 ALT 按下/抬起打开 `SetForegroundWindow` 的合法性，只有这时 `GetForegroundWindow()` 才等于游戏窗口，之后的鼠标按压才被 LWJGL 接收；DPI 侧必须先 `SetProcessDpiAwarenessContext(-4)`，否则 `GetWindowRect` 返回 1.5 缩放后的坐标。
- 残留（续 3.8 的两层说法）：**结构保证**——库身份含版本、快照不依赖订阅、终态唯一、natives 路径自证、通道有界；**实测侥幸**——1.8.9 的退出靠脚本模拟输入而不是人类手点，窗口前台由 ALT 技巧才拿回；`concurrency` 首个窗口容易冲到 128 并报 `the guardrail never settles`，未深究；发现但未改的缺陷：`crates/ylmcl-cli/src/main.rs:281` 在 `report.timed_out == true` 时仍返回 `EXIT_OK`，被超时终止的游戏读起来像成功，需在 launch 面单独定退出码并加测试。
- 两条集成测试的接手关系不变，仍是 3.8 里写的 `publishing_natives_replaces_the_old_directory_in_one_swap` / `a_failed_swap_keeps_the_previous_natives_directory` → `publish_swaps_the_tree_and_leaves_the_journal` / `a_failed_swap_keeps_the_previous_tree`（`crates/ylmcl-orchestrator/src/natives.rs`）。
### 3.9 下一步与服务端扩展计划

完整阶段、需求与验收边界见 [`docs/ROADMAP.md`](../../ROADMAP.md)。

1. 第一目标是 **Windows x64 的一个原版离线真实启动闭环**：选择本地 Java、创建实例、安装、启动到标题/测试世界、正常退出、重开后二次启动。计划默认验收组合为 1.20.1 + Java 17，尚待真机认证；之后接微软登录。
2. 第 17 轮已提交安全/契约实现，先独立复审并完成可复现原生构建；实现完成与集成验收分开记录。
3. 最小应用服务已存在（`ylmcl-app`，第 18 轮），CLI 已改走同一入口；Tauri 壳与 React Gateway 下一步接它，不重做页面。Java/实例/进程先按模块组织，按实际复用再拆 crate。
   这里的模块化指职责分层；安装、Java、账号与运行等必要功能保留内建并直接复用，不做逐功能插件化。
4. 服务端套件保留正式需求，放在客户端闭环后：按需安装、扫描/导入、模块管理、手动备份与恢复；随后自动备份/Paper、模组服务端。默认包不携带服务端业务产物。
5. 四 agent 的 owner/reviewer、模块所有权、B0–B5 门禁及可并行范围以路线图为准；核查证据见 [`docs/ARCHITECTURE-AUDIT-2026-10-29.md`](../verification/ARCHITECTURE-AUDIT-2026-10-29.md)。

## 4. 架构

### 4.1 数据流

```text
version_manifest.json
        │
        ▼
VersionGraph（core：继承、rules、libraries、assets、natives）
        │  resolve_install_plan（纯计划）
        ▼
InstallPlan（PlannedFile[] + natives + asset index + warnings）
        │
        ├── DownloadManager（download：多源、重试、续传、sha1 门禁）
        │        │  blob 落缓存
        │        ▼
        └── InstallOrchestrator（orchestrator：staging → commit → marker）
                 │  锁、恢复、natives 解压、虚拟 assets
                 ▼
            InstallEvent 流（NDJSON）
                 │
                 ▼
      ylmcl-app（单任务、快照、终态）→ ylmcl-cli（参数/输出/退出码）
```

### 4.2 分层边界

| 层 | crate | 职责 | 不该做的事 |
|---|---|---|---|
| 计划 | `ylmcl-core` | 版本继承、rules、库/ natives / assets、classpath、JVM/game args、instance document | 不主动联网；不落盘安装 |
| 文件安全 | `ylmcl-storage` | 同卷临时文件、SHA-1、原子替换、JSON 事务、安装事务与恢复 | 不依赖 HTTP/UI |
| 下载 | `ylmcl-download` | 多源、重试/退避、断点续传、host 冷却、最终哈希门禁 | 不决定安装顺序 |
| 编排 | `ylmcl-orchestrator` | 安装状态机、锁、恢复、sidecar、assets/natives、marker、事件 | 不实现 Minecraft 格式规则 |
| 契约 | `ylmcl-contract` | 事件分类与 JSON、失败行、命令面、错误码、合并队列、数据目录 | 不持有业务状态；不依赖 Tauri |
| 应用 | `ylmcl-app` | 元数据与计划装配、单安装任务、进度快照、取消与终态 | 不依赖 Tauri；不重复解析 manifest/asset index |
| 入口 | `ylmcl-cli` | 参数、配置、NDJSON 输出、退出码、panic 终止行 | 不直接写游戏文件；不复制契约序列化 |

### 4.3 关键契约

- **内容只认 sha1**：下载完成先校验 sha1 与大小，再原子替换；失败保留旧文件。
- **提交判据唯一**：事务 `state == Committed` 才算提交；恢复只回滚有 `.applied` 标记的条目。
- **锁覆盖 commit**：安装锁从开始一直持有到提交结束，避免两个进程交错提交。
- **终止行唯一**：`done` / `failed` / `cancelled` / panic 由 `TerminalGate` 竞争同一条终止行；panic 写 `failed` + `internal error`。
- **默认并发是止损**：`Guarded` 128 只降不升；`auto` 才是实验档。
- **镜像只服务有 sha1 的文件**：无 sha1 的老库只走官方，避免无法校验的镜像内容。

## 5. 工程目录索引

### 5.1 目录树

```text
ylmcl-rust/
├── Cargo.toml                     # 7 个 crate 的 workspace
├── Cargo.lock
├── README.md                      # 本文件：状态、开发进程、目录索引
├── .gitignore
├── agents/                        # 四 agent 协作区（共同大事/共享日志/各自笔记）
│   ├── README.md                  # 人类命令的共同大事、分工、协作规则
│   ├── LOG.md                     # 共享顺序日志，W-001 起
│   ├── ds-executor/NOTES.md       # 实现立场与证据
│   ├── ds-reviewer/NOTES.md       # DeepSeek 审查立场与证据
│   ├── gpt-reviewer/NOTES.md      # 全仓审查立场与证据
│   └── gpt-executor/NOTES.md      # 第二实现/交叉修复立场与证据
├── docs/
│   ├── ENGINEERING.md             # 第 9–14 轮详细工程汇报、证据、验收记录
│   └── REVIEW-2026-10-29.md       # 全仓审查报告（F01–F19）
├── crates/
│   ├── ylmcl-core/                # 计划层（8 src + 4 tests）
│   ├── ylmcl-storage/             # 文件安全/事务层（7 src + 4 tests）
│   ├── ylmcl-download/            # HTTP 下载层（6 src + 2 tests + 1 example）
│   ├── ylmcl-orchestrator/        # 安装编排层（4 src + 1 test）
│   ├── ylmcl-contract/            # IPC 契约 v1（1 src）
│   ├── ylmcl-cli/                 # 命令入口（5 src + 2 tests）
│   └── ylmcl-app/                 # 共享应用服务（4 src + 1 test）
└── fixtures/
    ├── README.md                  # oracle 说明
    ├── game/                      # 本地 6 个版本目录、7 个 version JSON、4 个 .gitkeep
    ├── golden/launch-plans.json   # 5 个 golden 场景
    ├── home/                      # 用户目录挂载点（保留 .gitkeep）
    └── temp/                      # 临时目录挂载点（保留 .gitkeep）
```

### 5.2 `ylmcl-core`（计划层）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-core/src/lib.rs` | 模块声明与公共 API 再导出（plan/launch/libraries）。 |
| `crates/ylmcl-core/src/values.rs` | JSON 取值、`SafeRelativePath`、`args_array`、`read_json`、offline UUID、版本号辅助。 |
| `crates/ylmcl-core/src/context.rs` | `LaunchProfile`、`RuleEnvironment`、`is_allowed`，处理 os/feature 规则。 |
| `crates/ylmcl-core/src/error.rs` | 统一 `PlanError` / `PlanResult`，覆盖版本、规则、路径、库、资源错误。 |
| `crates/ylmcl-core/src/arguments.rs` | JVM/game 参数构建、`default-user-jvm` 合并、内存覆盖、GC 冲突检查、变量替换。 |
| `crates/ylmcl-core/src/libraries.rs` | 库合并、Maven 坐标/URL、classifier/native 选择、安全相对路径、共享 classpath。 |
| `crates/ylmcl-core/src/install_plan.rs` | `resolve_install_plan` / `resolve_instance_document`；产出 `InstallPlan`、assets、natives、warnings。 |
| `crates/ylmcl-core/src/launch.rs` | `LaunchPlan`、legacy launch plan、classpath/JVM/game args、主类与 assets 目录。 |

### 5.3 `ylmcl-storage`（文件安全/事务层）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-storage/src/lib.rs` | 模块与公共导出（checksum、atomic、install、json、download）。 |
| `crates/ylmcl-storage/src/atomic.rs` | `AtomicFile`：同目录临时文件、fsync、原子替换、失败清理。 |
| `crates/ylmcl-storage/src/checksum.rs` | `Integrity`、流式 SHA-1、文件哈希、大小校验。 |
| `crates/ylmcl-storage/src/download.rs` | 单文件流式下载原语：超时、取消、写临时文件、校验后发布。 |
| `crates/ylmcl-storage/src/error.rs` | `StorageError`（IO/校验/事务/路径）。 |
| `crates/ylmcl-storage/src/install.rs` | 安装事务：staging、`.applied` 标记、commit、rollback、recover、staged part。 |
| `crates/ylmcl-storage/src/json.rs` | JSON 事务：先写临时文件，commit 替换，rollback 恢复/删除。 |
| `crates/ylmcl-storage/tests/atomic_file.rs` | 原子替换、校验失败保留旧文件、并发写、临时文件位置。 |
| `crates/ylmcl-storage/tests/download_file.rs` | 下载校验、超时、取消、失败不发布。 |
| `crates/ylmcl-storage/tests/install_transaction.rs` | 提交/回滚/恢复、路径穿越、`.applied` 判据、staged part。 |
| `crates/ylmcl-storage/tests/json_transaction.rs` | JSON 提交、回滚、坏 JSON 不覆盖、重复提交。 |

### 5.4 `ylmcl-download`（HTTP 下载层）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-download/src/lib.rs` | 模块与公共导出（manager、mirror、health、gc）。 |
| `crates/ylmcl-download/src/manager.rs` | `DownloadManager`：多源循环、重试/退避、`.part` 续传、首字节/空闲超时、sha1 门禁、`AbortHandle`、并发信号量。 |
| `crates/ylmcl-download/src/mirror.rs` | `DownloadSourceMode` 与 BMCLAPI 路径映射、官方/镜像排序、去重。 |
| `crates/ylmcl-download/src/health.rs` | host 记分与冷却：3 分钟窗口 4 次失败冷却 2–5 分钟，再犯翻倍、上限 30 分钟；按冷却/失败数/最近成功/实测吞吐排序；冷却中不再被在飞成功解除。 |
| `crates/ylmcl-download/src/gc.rs` | 下载缓存 GC：闲置时间 + 总容量上限，best-effort 删除。 |
| `crates/ylmcl-download/src/error.rs` | `DownloadError`（HTTP、校验、冷却、取消、熔断）。 |
| `crates/ylmcl-download/examples/mojang_smoke.rs` | 真实 Mojang 下载冒烟示例（需要网络）。 |
| `crates/ylmcl-download/tests/common/mod.rs` | 本地 mock HTTP server：路由、Range、延迟、stall、429。 |
| `crates/ylmcl-download/tests/download.rs` | 22 个下载测试：重试、镜像、校验、续传、超时、取消、冷却等待/许可、abort。 |

### 5.5 `ylmcl-orchestrator`（安装编排层）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-orchestrator/src/lib.rs` | 安装状态机：`install` / `install_with_retry`、事件、锁、恢复、sidecar、assets、natives、marker、熔断、缓存 GC。 |
| `crates/ylmcl-orchestrator/src/adaptive.rs` | 并发护栏：`guarded()` 128 只降；`default()` auto 128→256；窗口判定、+16/+32、冷却。 |
| `crates/ylmcl-orchestrator/src/lock.rs` | 跨进程安装锁与陈旧锁处理。 |
| `crates/ylmcl-orchestrator/src/zip.rs` | 轻量 ZIP 读取，只解 natives，拒绝路径逃逸与解压炸弹上限。 |
| `crates/ylmcl-orchestrator/tests/install_orchestrator.rs` | 44 个端到端测试 + 1 个 ignored：事务、锁、恢复、assets、natives、失败隔离、熔断、重跑、镜像事件、冷却跳过/等待、并发。 |

### 5.6 `ylmcl-cli`（命令入口）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-cli/src/main.rs` | 入口：解析参数、调用 `AppService`、写事件/终止行、退出码；不再自己取 manifest 或解析 asset index。 |
| `crates/ylmcl-cli/src/lib.rs` | 参数解析、usage、退出码、人类可读输出；事件序列化与 `TerminalGate` 委托 `ylmcl-contract`。 |
| `crates/ylmcl-cli/src/config.rs` | 并发档位与下载源：命令行 > 配置文件 > 内置默认；`Guarded/Auto/Fixed`；严格配置校验。 |
| `crates/ylmcl-cli/src/update.rs` | update.json 契约（schema 1、product、https、sha256、signature、四种结局）；**未接线**。 |
| `crates/ylmcl-cli/src/version.rs` | 单一版本来源：`ylmcl-rust` + `CARGO_PKG_VERSION`，供 `--version`/UA/更新检查。 |
| `crates/ylmcl-cli/tests/cli_args.rs` | 21 个参数/事件 JSON/终止行测试。 |
| `crates/ylmcl-cli/tests/terminal_line.rs` | panic 时恰好一条终止行。 |

### 5.7 `ylmcl-app`（共享应用服务）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-app/src/lib.rs` | `AppConfig`、`AppService`：`list_versions`、`start_install`、`cancel`、`status`、`wait`、`subscribe`；单任务闸门与 4 个已结束任务保留。 |
| `crates/ylmcl-app/src/job.rs` | 每个任务的取消令牌、进度快照、唯一终态（`Succeeded`/`Cancelled`/`Failed`）与事件行。 |
| `crates/ylmcl-app/src/metadata.rs` | manifest 拉取、版本 URL 解析、manifest 版本列表投影。 |
| `crates/ylmcl-app/src/install.rs` | 配置解析、manifest→version→plan→asset index 的一次装配、orchestrator 调用、事件转发与错误到 `CommandError` 的映射。 |
| `crates/ylmcl-app/tests/app_service.rs` | 离线 HTTP fixture 上的成功/失败/取消/重复启动/状态查询。 |

这个 crate 不依赖 Tauri，也不起子进程；它把 CLI 原先自己拼的下载/计划/编排流程收成一处，壳以后只做 UI 与通道适配。

### 5.8 `ylmcl-contract`（IPC 契约 v1）

| 文件 | 作用 |
|---|---|
| `crates/ylmcl-contract/src/lib.rs` | 唯一契约来源：`CONTRACT_VERSION`；`InstallEvent` 分类与 `TerminalGate`；事件/失败行 JSON；`EventCoalescer`（16–50ms、有界、丢中间态保终态）；`ErrorCode`/`CommandError`；四个 `Command`；`VersionSummary`/`JobStatus`；`data-rust` / `YLMCL-rust` / `.ylmcl` 数据目录选择。 |

这个 crate 不依赖 Tauri，也不持有业务状态；Tauri 壳以后只需要把 `EventCoalescer` 的 flush 结果送进 `tauri::ipc::Channel`，并把 `Command` 分发给安装器。

### 5.9 `fixtures`

| 路径 | 作用 |
|---|---|
| `fixtures/game/versions/1.20.1/1.20.1.json` | 原版基准。 |
| `fixtures/game/versions/1.20.1-forge-47.4.10/` | Forge 继承与 loader 适配；含 `YLMCL.json`。 |
| `fixtures/game/versions/26.2-Fabric 0.19.5/26.2-Fabric 0.19.5.json` | Fabric 新版本格式。 |
| `fixtures/game/versions/26.3/26.3.json` | 新版本格式与 `default-user-jvm`。 |
| `fixtures/game/versions/ATM10/ATM10.json` | 大型整合包/NeoForge。 |
| `fixtures/game/versions/Fabulously Optimized/Fabulously Optimized.json` | 整合包 overlay。 |
| `fixtures/game/assets/virtual/{5,17,32,legacy}/.gitkeep` | 虚拟 assets 目录占位。 |
| `fixtures/golden/launch-plans.json` | 5 个旧启动器 launch plan 对照（classpath/JVM/game args）。 |
| `fixtures/home/cache/.gitkeep`、`fixtures/temp/.gitkeep` | 保留 home/temp 挂载点，保证干净检出也能跑 launch_plan。 |
| `fixtures/README.md` | oracle 再生成步骤。 |

`fixtures/home`、`fixtures/temp` 通过 `.gitkeep` 保留（Git 不跟踪空目录）；测试把 home 当用户目录、temp 当临时目录。

## 6. 测试地图

### 6.1 单元测试（在 `src` 内）

| 文件 | 数量 | 覆盖 |
|---|---:|---|
| `crates/ylmcl-core/src/arguments.rs` | 3 | JVM 参数合并、内存覆盖、GC 冲突。 |
| `crates/ylmcl-core/src/launch.rs` | 4 | launch plan 组合、classpath、assets。 |
| `crates/ylmcl-core/src/libraries.rs` | 5 | 库策略、classifier、URL、路径安全。 |
| `crates/ylmcl-storage/src/install.rs` | 12 | 事务路径/恢复判据、existed 标记、旧标记不授权删除、幂等恢复、路径别名。 |
| `crates/ylmcl-download/src/gc.rs` | 4 | 缓存闲置/容量清理、持锁 blob 不回收。 |
| `crates/ylmcl-download/src/lock.rs` | 2 | 缓存锁互斥、stale 锁回收。 |
| `crates/ylmcl-download/src/health.rs` | 12 | 冷却窗口、过期、翻倍、成功清零、记分排序、冷却不被在飞成功解除、冷却中失败不重播。 |
| `crates/ylmcl-download/src/mirror.rs` | 5 | 六类映射、未知 host、三档排序、去重。 |
| `crates/ylmcl-download/src/error.rs` | 2 | 冷却文案不含调试格式、未知等待可读。 |
| `crates/ylmcl-orchestrator/src/adaptive.rs` | 12 | 护栏起点、滞回、回退步长、永不 settle、只降不升。 |
| `crates/ylmcl-orchestrator/src/lib.rs` | 20 | 熔断计数、并发窗口、事件。 |
| `crates/ylmcl-orchestrator/src/natives.rs` | 14 | natives 日志的 publish/finish/rollback、按 marker 判定收尾、遗留备份清扫。 |
| `crates/ylmcl-orchestrator/src/zip.rs` | 2 | ZIP 路径逃逸、解压上限。 |
| `crates/ylmcl-cli/src/config.rs` | 6 | 预设/自由值、auto、配置文件优先级、严格校验。 |
| `crates/ylmcl-cli/src/main.rs` | 4 | 档位/下载源到契约 DTO 的映射、熔断错误到结构化失败、退出码。 |
| `crates/ylmcl-cli/src/update.rs` | 8 | 版本比较、六种坏清单、product、四种结局、sha256/signature。 |
| `crates/ylmcl-cli/src/version.rs` | 1 | 单一版本来源。 |
| `crates/ylmcl-contract/src/lib.rs` | 30 | 契约常量/命令/错误码/合并队列/截断/数据目录选择、终态竞争、合并队列饱和、序列化快照、启动报告 JSON 不发明状态。 |
| `crates/ylmcl-contract/src/commands.rs` | 10 | 命令 DTO 序列化、版本兼容判定、启动请求/报告往返与可选字段缺省。 |
| `crates/ylmcl-app/src/launch.rs` | 6 | Java 版本解析、显式 `--java` 的优先级与错误来源、等待退出码、超时终止、未安装版本拒绝。 |
| `crates/ylmcl-app/src/metadata.rs` | 5 | manifest 版本定位、缺字段投影、未知版本报参数错误。 |
| `crates/ylmcl-app/src/install.rs` | 1 | 事件风暴下的有界合并与丢弃计数。 |
| `crates/ylmcl-app/src/job.rs` | 2 | 任务事件 DTO：progress 带本任务自己的 assets 目录、丢弃与终态身份。 |

### 6.2 集成测试（`tests/`）

| 文件 | 数量 | 覆盖 |
|---|---:|---|
| `crates/ylmcl-core/tests/classpath.rs` | 2 | 外部可注入 classpath、危险相对路径拒绝。 |
| `crates/ylmcl-core/tests/install_plan_parity.rs` | 16 | golden 对齐、默认 JVM、GC 冲突、loader 适配、assets、URL 回退。 |
| `crates/ylmcl-core/tests/instance_document.rs` | 2 | 独立实例文档、文件夹 id/主类校验。 |
| `crates/ylmcl-core/tests/launch_plan.rs` | 2 | launch golden、1024MB 堆参数。 |
| `crates/ylmcl-storage/tests/atomic_file.rs` | 5 | 原子替换/校验/并发/临时文件。 |
| `crates/ylmcl-storage/tests/download_file.rs` | 6 | 校验、超时、取消、不发布坏文件。 |
| `crates/ylmcl-storage/tests/install_transaction.rs` | 15 | 提交/回滚/恢复、硬链接备份、路径逃逸、staged part。 |
| `crates/ylmcl-storage/tests/json_transaction.rs` | 5 | JSON 事务。 |
| `crates/ylmcl-download/tests/download.rs` | 22 | 多源/重试/续传/超时/冷却等待/abort/校验/许可。 |
| `crates/ylmcl-orchestrator/tests/install_orchestrator.rs` | 47（+1 ignored） | 端到端安装、锁、恢复、assets、natives（含 commit 失败换回旧树）、失败、熔断、重跑、冷却跳过/等待、并发。 |
| `crates/ylmcl-cli/tests/cli_args.rs` | 25 | 参数、event JSON、终止行、分类穷举、CLI 与契约共用序列化、launch 专属/install 专属 flag 互相拒绝。 |
| `crates/ylmcl-cli/tests/terminal_line.rs` | 1 | panic 单终止行。
| `crates/ylmcl-app/tests/app_service.rs` | 11 | 离线 HTTP fixture：列版本、成功提交快照、结构化失败、取消受理与终态、prepare 期间取消、panic 仍唯一终态、慢订阅者拿到 Lagged、重复启动拒绝、状态/未知任务、空请求。 |

合计 307 个测试属性：**306 passed + 1 ignored**（`real_mojang_plan_smoke`），分布在 21 个测试 target（去重后不含 0 测试的 doc-test 空壳）。

## 7. 设计决策与已知边界

### 7.1 版本与产品线

- Rust 线产品标识是 `ylmcl-rust`，版本来自 `CARGO_PKG_VERSION`；C# 线是独立版本空间。
- 对照基准冻结在交接时刻的 **C# `v2.0.0-dev.19`**（`src/VersionStamp.cs:7`）。C# 线之后的改动属于另一条线的新特性，不构成 Rust 线的欠账。
- Rust CLI 现在能安装与启动（离线名，无账号校验）；账号、实例管理与 UI 仍是 P1 之后的事。

### 7.2 并发

- 不传 `--concurrency`：`Guarded`，128 起跑、上限 128、只降不升。
- `--concurrency auto`：128 起跑、可 +16/+32 上探到 256，有压力才降；实验档，不是默认。
- 固定 N：编排与下载都按 N，不进入自适应。
- 窗口测量只统计窗口内完成的下载；跨窗口在飞字节仍未计入，是已知口径问题。
- 默认 128 的上限=起点是**止损决策**，不是“128 最快”的结论；历史单次采样 128=56.3s 与 128=85.5s 结论相反，待干净网络 3 次中位数复测。

### 7.3 下载源

- 默认 `auto`：无历史时官方在前、BMCLAPI 兜底；镜像只用于带 sha1 的文件。`bmclapi` 无历史时镜像在前、官方兜底。
- 候选不是固定顺序：按“是否冷却中 → 窗口失败数 → 最近是否成功 → 实测吞吐”排序；没有历史时保持配置顺序。实测吞吐至少 3 个样本后才参与排序，避免首包抖动直接换源。
- host 冷却：3 分钟窗口 4 次失败 → 冷却 2–5 分钟，再犯翻倍，上限 30 分钟；冷却期间不再发起新请求，已在飞的成功不会解除冷却，同一 host 每次冷却只打一条日志。
- 冷却不是故障：`AllSourcesCooling` 不喂 `FailureCircuit`；最早冷却 ≤60s 时等它到期，超过上限才失败并带原因。失败轮只重跑非冷却原因的文件，未到期冷却的文件发 `retry_skipped`。
- 冷却粒度是 host，不是路径。共享 CDN 上一个 host 承载大量 assets 时，故障仍会被放大成 `AllSourcesCooling`；第 14 轮真机 125/134 个失败由此产生，后续仍需每 host 限流/网络 IO 双信号量。
- 真机数字只作连通性证据：交接前 bmclapi 240s 未完成（571/772）、787 次镜像请求、8 次冷却；本轮最终代码 bmclapi 冷跑 71.6s 完成（760 installed / 12 skipped，镜像 host 冷却 1 次后 651 个文件走官方）。网络不干净，**不作性能对比**。
- “默认镜像请求数=0”“关掉官方域名仍装完”仍只有 mock 测试证据；本轮 auto 冷跑因镜像实测更快而大量走镜像，属于记分竞争结果，不是兜底失败。

### 7.4 IPC 契约 v1

- 事件与错误只有一处定义、一处序列化：`crates/ylmcl-contract/src/lib.rs`；CLI 与将来的 Tauri 壳都调它，禁止各自再写一份 JSON。
- 持续进度用 `EventCoalescer` 合并：16–50ms 窗口、有界队列；队列满时丢最旧的中间态并计数，`Failed` 终态永不丢。壳层应把 flush 结果写入 `tauri::ipc::Channel`，而不是 `emit`。
- 事件里不出现 `Instant`/`Duration`/`PathBuf` 直出；路径与消息分别限制 640/1024 JSON 字节，单行远小于 4096。
- 命令面固定四个：`list_versions` / `start_install`（返回 job_id）/ `cancel` / `status`。
- 错误码六类：`InvalidArgument` / `NetworkFailed` / `SourceCooling` / `Cancelled` / `Committed` / `InstallFailed`；`From<OrchestratorError>` 保留取消与冷却的区分。
- 现状：契约 crate 已落地并有单测；Tauri 壳与 `Channel` 适配尚未接线，所以“CLI 与壳共用”目前由 CLI 与 contract 的同一函数保证，壳接入时必须直接调用，不得复制。

### 7.5 更新契约

- `update.rs` 只定义 schema/比较/四种结局，**没有接线**：不加 `--check-update`、不加 UI、启动路径不联网。
- `sha256` 只校验 64 hex 形状，不比对文件；`signature` 只保留字符串，不验签。
- 清单格式错误必须报错；只有网络传输失败可以静默。

### 7.6 数据目录

已在 `ylmcl-contract` 落地，必须带 `rust` 后缀：便携 `data-rust`，系统 `%APPDATA%\YLMCL-rust`；游戏目录内仍是 `<game>/.ylmcl`。选择规则是“已有 `data-rust` 就用便携，否则系统目录”，不要与 C# 线共用。Tauri 壳在 `.setup` 里一次性算出它（`shell_data_dir`：exe 目录 → `select_data_dir` → 便携/system 二选一），建好目录、把缓存指到 `<data_dir>/cache`，再以 `ShellPaths` 交给命令；前端只调 `data_directory` 读取，不自己拼路径。

## 8. 常见改动入口

| 想改什么 | 先看 | 必须补的测试 |
|---|---|---|
| 版本规则/库/资产计划 | `crates/ylmcl-core/src/install_plan.rs` | `crates/ylmcl-core/tests/install_plan_parity.rs` |
| JVM/game 参数 | `crates/ylmcl-core/src/arguments.rs` | 同文件单测 + `launch_plan.rs` |
| 下载重试/续传/镜像 | `crates/ylmcl-download/src/manager.rs`、`mirror.rs` | `crates/ylmcl-download/tests/download.rs` |
| host 冷却 | `crates/ylmcl-download/src/health.rs` | 同文件单测 + 下载冷却测试 |
| 安装事务/恢复 | `crates/ylmcl-storage/src/install.rs` | `install_transaction.rs` |
| 安装顺序/事件 | `crates/ylmcl-orchestrator/src/lib.rs` | `install_orchestrator.rs` |
| 并发护栏 | `crates/ylmcl-orchestrator/src/adaptive.rs` | 同文件单测 + CLI 档位测试 |
| CLI 参数/NDJSON | `crates/ylmcl-cli/src/lib.rs` | `cli_args.rs`、`terminal_line.rs` |
| 安装任务/快照/取消终态 | `crates/ylmcl-app/src/lib.rs` | `crates/ylmcl-app/tests/app_service.rs` |
| IPC 事件/命令/错误码 | `crates/ylmcl-contract/src/lib.rs` | 同文件单测 + `cli_args.rs` 的共用序列化测试 |
| 更新契约 | `crates/ylmcl-cli/src/update.rs` | 同文件单测（接线前不碰启动路径） |

## 9. 文档与维护约定

- [`docs/ROADMAP.md`](../../ROADMAP.md)：当前目标、模块边界、交付阶段与四 agent 协作的唯一计划来源。
- [`docs/ARCHITECTURE-AUDIT-2026-10-29.md`](../verification/ARCHITECTURE-AUDIT-2026-10-29.md)：本轮全局核查快照、验证边界与方向风险。

- 本 README：状态、开发进程、架构、逐文件索引、测试地图、边界。
- [`docs/ENGINEERING.md`](ENGINEERING.md)：第 9–14 轮详细工程汇报（stage/commit/scope/delta/evidence/status/residual/next/review）、真机数字、验收记录。
- [`docs/REVIEW-2026-10-29.md`](../verification/REVIEW-2026-10-29.md)：全仓审查报告 F01–F19，含干净检出与 fixtures 缺口。
- [`agents/README.md`](../../../agents/README.md)：人类命令的“共同大事”、四 agent 分工与协作规则。
- [`agents/LOG.md`](../../../agents/LOG.md)：四 agent 共享的顺序日志（W-001 起），每轮五段式索引，不写详细过程。
- `agents/<agent>/NOTES.md`：各 agent 的立场、`file:line` 证据与分歧；只追加。
- `fixtures/README.md`：golden oracle 的再生成步骤。

维护约定：

1. 每轮一个代码提交 + 一个文档提交；提交信息写清范围与行为变化。
2. README 每轮更新：当前快照、工程汇报、下一步；对话里只发简报。
3. 测试地板只升不降；不删除、不跳过、不弱化既有测试（`real_mojang_plan_smoke` 仍保持 ignored）。
4. `fixtures/golden`、`fixtures/game`、旧 `harness/LaunchOracle.cs` 是行为基准，不为通过测试而改。
5. 不加外部依赖；版本比较、更新校验、ZIP 读取都自己实现。
6. 每次工作/审查结束，必须在 `agents/LOG.md` 追加 `W-NNN` 五段式条目，并在自己 `agents/<agent>/NOTES.md` 留下 `file:line` 证据；缺一不算验收（人类明确豁免除外）。
7. 审查 AI 给执行 AI 的指挥卡/提示词只在对话中生成给人类，不写进 `agents/`；`agents/` 只记录做法、理由与证据，不写对别人的祈使句。

## 10. 来源

本项目从 `ylmcl_work` 仓库的 `rust/` workspace 迁出：

- 历史快照：`ylmcl_work` @ `979e5ff`（第 14 轮代码）
- 第 14 轮文档：`58c0b65`
- 迁出时间：2026-10-29
- 原路径：`ylmcl_work/rust`
- 独立项目初始提交：`406160a`（导入迁移快照）

迁移后本目录独立维护；C# 产品线与迁移总文档仍留在 `ylmcl_work`。本目录内的代码、测试与 fixtures 是 Rust 线的当前工作副本。
