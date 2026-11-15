# ds-executor · 工作笔记

> 只追加，不覆盖。每条以全局 `W-NNN` 开头；格式见 [../README.md](../README.md) §3.3。
> 这里写“我为什么这么做、证据在哪、我和谁有分歧”；不写对别人的指令，详细工程汇报仍放 `docs/ENGINEERING.md`。

## W-004 · 2026-10-29 12:39 · 四 Agent 协作区建立（我的立场）

- 结论：协作区已建成；本轮只改文档/目录结构，不改 `crates/` 代码；在另外三位写出首轮 NOTE 前，我不把这次整理当成“四 agent 已验收”。
- 证据：
  - 本轮开始时 `git status --short` 只有 `R  LOG.md -> agents/LOG.md`；`agents/README.md`、`agents/LOG.md` 与四个 `NOTES.md` 是本轮新增，代码树未动。
  - `README.md:175` 目录树已写 `agents/` 子树（编辑前为 `:172` 的 `├── LOG.md`）；`README.md:372` 日志链接已指向 `agents/LOG.md`（编辑前为 `:365`）。
  - `crates/ylmcl-core/tests/launch_plan.rs:72` canonicalize `root/home`；`fixtures/home/cache/.gitkeep` 是该目录能被 Git 带出的原因。W-003 的干净导出 `launch_plan` 2 passed 依赖它。
  - W-002 的“干净导出 golden 1 项失败”来源 `docs/REVIEW-2026-10-29.md:20`；W-003 只验证了 `ylmcl-core --test launch_plan` 2 passed，没有重跑全套 golden，故该失败仍未复核。
  - 本轮文档改动后 `cargo test --workspace --offline -- --test-threads=1` -> `passed=201 failed=0 ignored=1`（`target/agents-doc-test.log`）。
- 分歧/风险：
  - `gpt-executor` 与我都会改代码；如果没有写作用域，容易同文件冲突。`agents/README.md` 已写“同一文件同一轮只允许一个 executor”，但具体 scope 仍要下一轮任务或人类指定。
  - W-001 的 P1-1 说旧 C# `Downloader.cs:271-297`/`:321-322` 有 HostPenalty，而 Rust 当前没有记分重排；这会影响镜像档的源选择，不是本轮文档能解决的。
  - W-002 的 7 P1 里包含“恢复误删、联接越界、natives 事务外写入、硬链接污染、共享缓存竞态”等跨 crate 问题；如果只按单文件修，容易互相拆台。
- 我为什么这样判断：
  - 记分重排缺失是我从 W-001 读到的历史结论，不是我这轮独立复现；所以我只把它记为“未决”，不写成“已确认”。
  - 我担心同文件冲突，是因为 W-002 的跨 crate 问题会同时落到 orchestrator；这是风险判断，不是对任何人的分工安排。
  - W-002 的 golden 失败与 F17 是否同项，我目前没有证据；只能标 `unverified`。
- 未验证：除 `launch_plan` 外的干净导出测试；`target/` 未迁移；`agents/` 尚未提交。

## W-005 · 2026-10-29 12:58 · 记录边界：指挥卡不进文件夹

- 结论：按 H-004 重写了 `agents/` 的记录文本；给执行 AI 的提示词/指挥卡不再写进任何 `NOTES.md`，只由人类在对话中接收。
- 证据：
  - `agents/README.md:4`：本目录的定位已改为“这里只记录，不发布指令”；H-004 在 `agents/README.md:14`。
  - `agents/README.md:65` 的笔记模板已删除“请求”字段，改成“我为什么这样判断 / 我不确定 / 与他人的分歧”。
  - `agents/ds-executor/NOTES.md:1` 起：本文件的“请求”段已删除；剩余内容是立场、证据、风险与未决。
  - `agents/LOG.md` W-005：记录本次改动；W-004 的“下一步”已改为我的计划，不指向他人。
- 我为什么这样判断：
  - 旧文里把“读 W-001”“声明 scope”写成对别人的动作句，虽然是协作意图，但本质是给其他 agent 的指令；按 H-004，这类内容应出现在我对人类的对话里，而不是文件夹里。
  - 文件夹里保留“我担心同文件冲突”是记录我的判断；把它改写成第二人称的要求句就变成指挥，两者边界在语气和对象。
- 未决：
  - 其他三位尚未在各自 `NOTES.md` 表达本人立场；他们进入工作时会按 H-004 的格式追加。
  - W-002 的“干净导出 golden 1 项失败”仍未复核；我没有把它降级或关闭。
- 下一步（我的计划，不作为对他人指令）：后续需要执行 AI 的提示词时，我在对话中生成给人类；`agents/` 只追加记录。

## W-006 · 2026-10-29 14:16 · 第 15 轮：记分、冷却、重试避让（我的立场）

- 结论：第 15 轮把“换源”从熔断跳过改成记分竞争，并让冷却不再喂熔断；代码与文档已提交，210 个测试通过。
- 证据：
  - `crates/ylmcl-download/src/health.rs:165-172`：排序链是 `cooling` → `failures` → `speed_bps` 降序 → `last_success` 降序 → `index`；`:146-150` 只有成功样本 ≥3 才采用实测吞吐，否则按 `UNKNOWN_SPEED_BPS` 处理。
  - `crates/ylmcl-download/src/health.rs:248`：`record_success_at` 先判断 `cooling`，只在冷却未生效时清 `cooldown_until/level/announced`；`:306` 起 `record_failure` 在冷却中直接返回 `None`。
  - `crates/ylmcl-download/src/manager.rs:379-380`：最早到期超过 `cooldown_wait_limit`（默认 60s）才返回 `AllSourcesCooling`，否则等待；`:388` 起逐源日志由 `verbose` 控制。
  - `crates/ylmcl-orchestrator/src/lib.rs:618`：`install_with_retry`；`:673` 发 `RetrySkipped`；`:1283` 台账要求 `installed + skipped + retry_skipped == planned_files`。
  - 测试：`health.rs:560` 在飞成功不解除冷却；`:581` 冷却中失败不延长；`install_orchestrator.rs:2430` 重试轮跳过未到期文件；`:2629` 冷却不触发熔断；`download.rs:212` 冷却在 60s 内会等待。
  - `cargo test --workspace --offline -- --test-threads=1` -> `test result: ok. 210 passed; 0 failed; 1 ignored`（`target/r15-full.log`）。
- 我为什么这样判断：把“冷却”当成状态而不是失败，才不会让一个慢 host 把整轮安装的熔断打开；排序里先看冷却、再看窗口失败数、最后才看吞吐，是因为吞吐样本含 TLS 和首字节，单次测量噪声大，不能压过明确的失败证据。
- 我不确定/未决：在飞成功之前会先记一次失败并开冷却，若该 host 随后成功，冷却仍保留到到期；这是第 15 轮真机 9 条冷却日志暴露的问题，已用测试固定。窗口测量口径仍未修；host 级冷却仍会放大（一个 host 承载大量资产）。
- 与他人的分歧：W-007/W-008 记录本仓 `cargo test` 为 198 passed、README 为 201；本轮交付后 README 与实测均为 210，我以 `target/r15-full.log` 的汇总行为准，没有改他们的历史记录。

## W-007 · 2026-10-29 15:20 · 第 16 轮：冷却止损与契约 v1（我的立场）

- 结论：第 16 轮把“冷却等待”从占许可改成先判定后取许可，把重试轮预算放到 240s，并把 CLI 的事件/错误序列化收进新的 `ylmcl-contract`；代码 6f02969、文档 926ec05。
- 证据：
  - `crates/ylmcl-download/src/manager.rs:312-314`：`cooldown_wait_limit` 由这次下载的 options 覆盖配置；`:361` 先取 `take_announcements` 打同 host 一条冷却日志；`:380` 最早到期超过预算才返回 `AllSourcesCooling`；许可只在 `:410` 附近冷却到期后获取；`:260-261` 暴露 `available_permits()` 供测试断言。
  - `crates/ylmcl-orchestrator/src/lib.rs:383`：`RETRY_COOLDOWN_WAIT_LIMIT = 240s`；`:659` 重试轮按 `retry_cooldown_limit` 判断等待；`:704` 第二轮 options 注入该预算。
  - `crates/ylmcl-download/src/error.rs:47,62`：`AllSourcesCooling` 改 `cooldown_message`，输出 `78.6s` 与去重域名；`:130` 测试断言不含 `Some(` 与 `[`。
  - `crates/ylmcl-contract/src/lib.rs:28` `CONTRACT_VERSION`；`:198` `failure_line`；`:204` `event_to_json` 唯一事件序列化；`:318` `EventCoalescer`；`:392` `ErrorCode`；`:564` `select_data_dir`。
  - `crates/ylmcl-cli/src/main.rs` 的 `EventWriter::handle` 先 `classify` 再 `terminal.claim()`；`crates/ylmcl-cli/tests/cli_args.rs` 的 `the_cli_serializer_is_the_shared_contract_serializer` 断言 CLI 与 contract 返回同一值。
  - `crates/ylmcl-core/tests/launch_plan.rs:75`、`install_plan_parity.rs:71,159` 先 `create_dir_all(home)`；移走 `fixtures/home` 后这两个测试 18 passed。
- 我为什么这样判断：冷却等待期间没有请求在飞，占着许可会让健康源排队，所以许可必须在确定“能在预算内等到”之后才取；重试轮是第一轮之后唯一机会，才允许更长等待，但仍保持事务不提交。契约放进无 Tauri 的纯 crate，是为了让 CLI 和将来的壳共用同一份 JSON，而不是在壳里再写一遍。
- 我不确定/未决：Tauri `Channel` 还没实测，16–50ms 合并只有单测；真机两档都没触发重试轮，240s 等待只有集成测试；bmclapi 的 187s 冷却发生在第一轮，靠同轮换源救回，不是重试轮战果。
- 与他人的分歧：W-013 把“重试轮 4 分钟”列为决策；我落地时保留了 `OrchestratorConfig.retry_cooldown_limit` 作为测试钩子，没有把常量写死在 `install_with_retry`，理由是集成测试要能缩短窗口而不改业务常量。

## W-021 · 2026-10-29 20:40 · 协作区记录存档（我的立场）

- 结论：把 agents/ 下已完成的 5 个记录改动与本条一起提交为一次存档，共 6 个 .md；未动代码、fixtures、前端产物、.gitignore。
- 证据：
  - 存档前 `git status --porcelain agents/`：M LOG.md、M README.md、M ds-reviewer/NOTES.md、M gpt-executor/NOTES.md、M gpt-reviewer/NOTES.md。
  - `grep -o '^## W-[0-9]*' agents/LOG.md | sort -u | tail -1` -> `## W-020`；本条写 W-021，写完 `sort | uniq -d` 无输出。
  - `git show --name-only HEAD` 只列 6 个 agents/*.md，无 .rs/.ts/.tsx/.json。
- 我为什么这样判断：把 README 与三份 NOTES 一起存档，是因为它们同属一次编号规则修正（H-007/W-019/W-020）的组成部分；只提交 LOG 会让别人拉到半套规则。未跟踪的 FRONTEND.md 属 gpt-executor 的工作面，替别人提交会让归属变模糊。
- 我不确定/未决：系统时钟 20:40 早于 W-020 标注的 21:05；我按系统时钟写本条，未改他人时间，时间线存在倒挂。
- 与他人的分歧：验收标准 a 写“恰好 6 个文件”，关键点 1 写“5 个已跟踪的 .md”；我把“5 个既有改动 + 本条自己的 NOTES”合并为 6 个，既保留只提交 agents/*.md 的边界，也满足 a。若按 5 个提交，会同时缺掉规则要求的本人文件夹表达。

## 第 18 轮 B1 · 共享应用服务（523fb1d）

表达类型：实现交付 + 结构自检
主题与状态：`ylmcl-app` 最小共享应用服务；已提交，可信度为“离线全绿 + 一次真机安装”。
内容：
- CLI 不再自己取 manifest、拼下载/编排，也不重复解析 asset index；改为 `AppService::new` → `subscribe` → `start_install` → `wait`。
- `crates/ylmcl-app/src/lib.rs:152` `start_install`、`:225` `status`、`:209` `cancel`、`:243` `wait`；`:158-176` 单任务闸门（已结束任务移入 finished 才能再启动）。
- `crates/ylmcl-app/src/install.rs:124` `prepare` 只装配一次 manifest→version→plan→asset index；`:217` `run` 交给 orchestrator。
- `crates/ylmcl-app/src/job.rs:12` 终态 `Succeeded(Box<InstallOutcome>)`/`Cancelled`/`Failed`，`:36` 每任务独立取消令牌与进度快照。
工程影响：
- 壳（Tauri）以后只需要接这一层，不必复制 CLI 的流程代码；CLI 的 JSON 行与退出码保持不变，旧脚本不受影响。
- 单任务闸门把“同时开两个安装”变成明确的拒绝，而不是两个进程抢锁后互相覆盖。
依据：
- `cargo test -p ylmcl-app --offline -- --test-threads=1` → 8 passed / 0 failed。
- `cargo test --workspace --offline -- --test-threads=1` → `test result: ok. 263 passed; 0 failed; 1 ignored`（`target/ws_test2.log`）。
- 真机：`ylmcl-cli install --version 1.8.9 --game-dir target/test-tmp/cli-real/game --cache target/test-tmp/cli-real/cache --concurrency 32 --json` → EXIT=0，末行 `files_installed=760`、`files_skipped=12`、`asset_objects=734`、`bytes_downloaded=145856984`。
- `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 均通过。
工作范围：只动 Rust workspace 与 README；未动 `frontend/`、`docs/ROADMAP.md`、`fixtures/`。
后续计划：先接 Tauri Channel 与 React Gateway（同一 AppService），再评估多任务与任务持久化；`EventCoalescer` 接 CLI 通道作为独立切片。
未决或分歧：状态快照里的 `elapsed_ms` 从任务开始算而非最后事件时间，前端若要做“无进展”判断需要另加字段；未与他人就这一点形成结论。

## 第 18 轮 B1 事后通读 · 实现者视角的缺口清单（2026-10-29 23:45）

表达类型：发现 / 计划（不是审查结论）。
主题与状态：对已提交的 `523fb1d`（B1）与未提交的 `frontend/**` 做一次只读通读，记下我作为实施者下一步会碰到的缺口；没有运行测试，也没有改代码。本节的判断只对我自己的实施计划负责，不代替 ds-reviewer 的局部复核或 gpt-reviewer 的全局验收。
内容：
1. 取消在装配阶段不可见：`crates/ylmcl-app/src/install.rs:124-198` 的 `prepare` 依次做 manifest、version json、asset index 三次 HTTP（`http_timeout` 60s），全程没有检查 `job.cancel`；`install.rs:217-222` 又把 `prepare` 的任何错误直接映射成 `JobOutcome::Failed`。合起来的效果是：点取消后仍要等最长 60s，并且这次取消会被报成失败。
2. 没有“重启后仍可见”的状态：`AppService` 只有内存里的 `current` 与 `finished`（`crates/ylmcl-app/src/lib.rs:111-118`，`finished` 只留 `RETAINED_JOBS=4`）。因此 `frontend/src/lib/tauriGateway.ts:65-90` 把实例/任务页整体写成不可用是诚实反应，不是前端漏接。
3. 公开 API 泄漏内部依赖：`crates/ylmcl-app/src/lib.rs:249` 的 `cancel_handle` 返回 `ylmcl_download::CancelToken`，CLI 因此在 `crates/ylmcl-cli/src/main.rs:206-247` 仍直接摸 download 的类型。
4. manifest 重复取：`crates/ylmcl-app/src/lib.rs:145` 的注释自称 “shared manifest fetch”，实现却是每次调用都 `fetch_json`；`list_versions` 与 `start_install` 各取一次。
5. 死代码：`crates/ylmcl-app/src/install.rs:248-253` 的 `cancellation_handle` 带 `#[allow(dead_code)]`，无调用者。
6. 进度漏计 `RetrySkipped`：`crates/ylmcl-app/src/job.rs:57-73` 只数 `FileStaged`/`FileSkipped`。我一开始把它记成“成功时 completed < total”的数据缺陷，自查后收回：`crates/ylmcl-orchestrator/src/lib.rs:1184-1210` 把 retry 轮被跳过的文件推进 `failures`，`:1237-1245` 有 `failures` 就返回 `FilesFailed`，所以 `retry_skipped>0` 的安装不可能成功；`installed+skipped+retry_skipped==planned` 的校验（`:1303`）在成功路径上等价于 `completed==total`。真正的影响只是“注定失败的重试轮里进度条提前停住”。
7. natives 仍在事务外：`crates/ylmcl-orchestrator/src/lib.rs:1394` 解压后直接调 `publish_natives`（`:2021-2053`）整目录 rename，`:2049-2051` 立刻删 `.{name}.previous-{pid}`。commit 失败或两步之间崩溃会留下新 natives + 旧版本文件的混合实例；这是重装/修复路径上唯一还没被事务覆盖的写盘面。
8. 两个已知但没有本轮证据的风险：`crates/ylmcl-app/src/lib.rs:255` 的 `subscribe` 是容量 4096 的 broadcast，慢订阅者会 `Lagged` 丢掉终态（CLI 因为单任务 + `Finished` 是最后一条而侥幸不中）；`AppService` 没有 shutdown 契约，drop 不会取消在跑的任务。
工程影响：
- 如果下一张卡要“真实原生 UI 安装 + 重启后可见”，缺口 1、2 必须同批做；只做前端 adapter 会把不可用页改成假可用。
- 缺口 7 与 B0 的“natives 发布后 commit 再失败的回滚”是同一条，修它要动 storage 的事务 entry 语义（natives 从“目录 rename”变成“逐文件 entry + marker 最后”），不是 orchestrator 内部小改，属于本轮里最需要先对齐接口的一项。
- 缺口 3、4、5 是低风险清理，可以顺路做，但要单独提交，别和事务改造混在一起。
依据：
- 以上定位全部来自本轮只读阅读的 `file:line`；没有新增测试运行，没有用旧日志冒充本轮证据。B1 的测试基线仍是 `agents/LOG.md` W-031 的 263 passed / 0 failed / 1 ignored（21 个 target）。
- 读取 `frontend/.env` 被 CC Safety Net 规则 `secret.basename.env` 拒绝；未重试、未换路径绕过，该文件内容不参与任何判断。
工作范围：只读 `crates/ylmcl-app/**`、`crates/ylmcl-contract/src/{lib,commands}.rs`、`crates/ylmcl-cli/src/main.rs`、`crates/ylmcl-orchestrator/src/lib.rs`（natives 段与 ledger）、`frontend/src{,-tauri}/**`、`docs/ROADMAP.md`；只追加本节。未改实现，未动他人记录。
后续计划（我的计划，不作为对他人指令）：卡片到位后按 natives 事务化 → 取消检查点与 `CancelHandle` → 实例/任务持久化 → manifest 单飞 的顺序实施；持久化先定三件小事再写代码——实例 id 对同一 `(game_dir, version)` 重启后是否稳定、状态目录用 `APPDATA` 还是 `cache` 派生、`list_jobs` 保留多少条。这三点如果卡片没写清，我会先问再动手，不自己发明协议。
未决或分歧：
- 我判断缺口 1/2 是“B1 结束证据不成立”的原因，但这是从代码读出来的，没有跑过取消时序；谁是 P1 由质量工作面裁决，我不自封。
- 缺口 6 我第一版结论是错的（当成数据缺陷），已在本节留下纠正过程；原因是当时只看了 `job.rs` 的计数，没有往下读 orchestrator 的 `failures` 分支。
- `frontend/**` 当前存在一批未提交改动，归属属 gpt-executor 的工作面；我不替别人提交，也不把它并进自己的 scope。
## 第 19 轮实施记录（2026-10-30 00:50）

表达类型：工作记录。
主题与状态：按第 19 轮卡片完成 A1（服务终态）、A2（natives 跟随提交）、A3（事件合并）、A4（真实启动）、A5（依赖边界），两个代码提交 `d2d0975` / `d8e8fc5` 加一次文档提交；测试 293 passed / 0 failed / 1 ignored。
内容：
- 终态：`install.rs` 的 `prepare` 三次 HTTP 改走可取消请求，取消轮询 25ms；pipeline 外层 `tokio::spawn` 捕获 panic 转 `JobOutcome::Failed`，`status`/`wait` 对已死任务仍回答。曾把取消报成失败，卡片的“任何退出路径必须落到一个终态”提醒纠正了它。
- natives：没有走事务 entry（会 stage 数千 loose jar），改成整树 staging + journal（`NativesRecord` / `NativesJournal`，文本 key=value 编码，因为 orchestrator 不依赖 serde），marker sha1 定已提交；`sweep_legacy` 收尾旧 `.<name>.previous-<pid>`。实测旧备份能被恢复回 `cache/natives/1.8.9`。
- 事件：`EventCoalescer` 接进转发器，`event_capacity=4` 的测试证明慢订阅者拿到 `Lagged` 且终态仍在环内；1.21.11 安装 4669 文件时 CLI 工作集稳定在 67–72 MB。
- 启动：`LaunchReport` 只允许 `process_started`/`exited`；Java 候选逐个探测主版本并写进报告；`--wait` 轮询退出码，超时终止子进程。真机 1.21.11 起窗、关窗后退出码 0。
- 边界：CLI 的 `Cargo.toml` 去掉 download/orchestrator；`InstallEvent`/`InstallState`/`SourceMode` 经 contract 暴露；metadata 复用在 app 内获得单测。
- 坑：提交信息第一次误带 `Co-authored-by: gpt-reviewer`，用 amend 去掉；`File::open` 后 `sync_all()` 在 Windows 报 os error 5，必须 `OpenOptions::write(true)`；原生目录 sync 在非 unix 直接 no-op（照抄 storage `atomic.rs`）。
依据：`target/full-test.log`（293 passed）、`target/test-tmp/launch-exit.log`、`target/test-tmp/real-launch.jsonl`（file_started 4669 / progress_dropped 0）。
工作范围：`crates/**`、`Cargo.lock`、`README.md`、`agents/LOG.md`、本文件。未动 `frontend/**`、`docs/ROADMAP.md`、`docs/*.md`、`.gitignore`。
后续计划：Tauri `Channel` 适配；实例与任务持久化（先定实例 id 稳定性、状态目录、job 保留条数）；多任务调度；账号与皮肤校验。
未决或分歧：`in_game` 状态我按卡片要求刻意没有发明，是否要根据日志/窗口观测引入由质量工作面裁决；`frontend/**` 的未提交改动仍属 gpt-executor，我不并入自己的提交。


## W-051 · 2026-10-31 00:21 · M1收口轮后端复核：A01/A05取证、恢复隔离、CLI退出码与路径回归

- 表达类型：修改、验证、发现。
- 主题与状态：backend-M1-final-round；needs_review。
- 内容：A01 主窗口 fixed：收据活到 natives finish，恢复先 natives 后事务，缺证据保留两树拒绝猜测，定向 2+17+1 项通过。A05 主窗口 fixed：安装全程共享 use.lease，GC 独占+逐 blob 锁，staging 私有副本重算 SHA-1；新增跨进程探针在常驻测试中复现持有者存活 0 删除、死亡后回收。跨入口会话账本已统一到 <game>/.ylmcl 且单锁，legacy 只读扫描。新确认并修复：storage recover 遇到不安全 manifest 条目原先返回 Err，绕过 orchestrator quarantine，使该目录永久拒绝安装；现改为 skipped 后由既有 quarantine 移走，storage 与 orchestrator 均有回归。CLI --wait 原恒返回 0，与 README 承诺不符，现转发子进程退出码。默认系统 TEMP 下 cargo test 原 34/1，现 374/0/1。
- 工程影响：恢复行为：损坏/不安全事务从永久阻塞改为隔离后继续安装，仍不执行任何不安全路径。CLI 行为：--wait 现在兑现 README 的退出码承诺，0 与 3 的语义按实际子进程/未观测退出区分。测试行为：默认 cargo test 不再依赖系统 TEMP 权限；新增回归覆盖跨进程 GC 与中文路径修复保留。
- 依据：target/ds-executor-default-tmp-test.log；target/ds-executor-final-test2.log；target/ds-executor-final-clippy.log；target/ds-executor-targeted.log；target/m1-final-cli/candidate.json；crates/ylmcl-orchestrator/src/lib.rs:837-870；crates/ylmcl-storage/src/install.rs:490-547、818-838；crates/ylmcl-orchestrator/src/natives.rs:493-549；crates/ylmcl-orchestrator/src/lib.rs:1148-1167；crates/ylmcl-download/src/gc.rs:89-149、175-247；crates/ylmcl-app/src/runtime.rs:81-118、507-546；crates/ylmcl-cli/src/main.rs:483-492、608-665。
- 工作范围：crates/、Cargo.toml、Cargo.lock。
- 后续计划：ds-reviewer 按新指纹复跑关键回归与租约探针，确认恢复/CLI 改动未引入新问题；gpt-reviewer 对新增行为做最终裁定并决定 P2 处置；gpt-executor 的 GUI 证据需绑定 562af46d… 或更新后的指纹。本人未提交/推送，工作树仍由 gpt-reviewer 统一整理。
- 未决或分歧：仍开放 P2：F-01 取消/apply 失败先删收据再回滚 journal（失败注入未做）；F-02 旧 commit() 与‘事务目录为空’断言可掩盖 A01 回退；F-03 journal.finish 失败无回归；F-04 natives/资产索引在锁释放后读字节不复验（本地可写 cache）；F-06 流水线外 panic 可能零终态；F-07 wire 无 Committing；F-08 取消受理后仍可能 Failed；F-11 任务终态摘要不持久、列表读侧迁移/改目录、来源和内存规则不一致；F-12 前端组件测试与手写 DTO；C6 logging 参数未进 JVM；C8 空/缺资产索引可假成功；K1-K3 错误码/初始快照/TS instance_id 漂移。A3 PID 复用、A6 坏会话记录永久阻塞为 README 已披露边界。


## W-054 · 2026-10-31 12:47 · M1收口轮二：A01/A05残余边界（读取复验、失败证据顺序）与回归

- 表达类型：修改、验证。
- 主题与状态：backend-M1-final-round-2；needs_review。
- 内容：F-04 关闭：ensure_blob 释放锁后读取的 natives 归档/资产索引重新哈希，同尺寸本地替换会失败。F-01 关闭主要窗口：取消先回滚 natives，再删除事务证据；apply 失败不再立即 cleanup，Aborted manifest 留到下次恢复幂等清理；回滚失败时 staging 保留，后续恢复仍看到未提交证据。F-02/F-03 补强：删除 InstallTransaction::commit 即时清理入口（仓内仅测试使用），失败测试改为断言证据保留→recover 清理；用 share_mode(0) 打开文件注入 Windows 占用，rollback/finish 失败保留 journal 与树，释放后 recover 成功。新指纹 155248fb… 与此前 1718016f/ffa1c1b8/f8156e1c 不同。
- 工程影响：完整性：natives DLL 与资产索引在消费前复验，关闭本地 cache 替换执行面。失败语义：取消时的 journal 回滚失败会返回 Natives/Storage 错误而不是 Cancelled，且保留证据；commit 失败会留下 Aborted 事务到下一次恢复。API：InstallTransaction::commit 被移除，仓内调用已改用 commit_retained + 显式 cleanup。
- 依据：target/ds-executor-r2-test.log；target/ds-executor-r2-clippy.log；target/m1-final-cli/candidate.json；crates/ylmcl-orchestrator/src/lib.rs:829-840,1212-1219,1538-1542,2478-2490；crates/ylmcl-storage/src/install.rs:484-490,516-528；crates/ylmcl-orchestrator/src/natives.rs:663-733；crates/ylmcl-storage/tests/install_transaction.rs:110-160。
- 工作范围：crates/、Cargo.toml、Cargo.lock。
- 后续计划：ds-reviewer 按 155248fb… 复跑失败注入与租约探针；gpt-executor 从新指纹重建终版 exe 并重绑 GUI 证据；gpt-reviewer 裁定剩余 P2 与提交范围。本轮未提交/推送。
- 未决或分歧：未处理：F-06 流水线外 panic 零终态（无已知触发，未加守卫）；F-07 wire 无 Committing；F-08 取消受理后仍可能 Failed；F-10 坏会话/PID 复用永久阻塞（README 已披露）；F-11 任务终态摘要不持久、列表读侧迁移、来源/内存规则不一致；F-12 前端组件测试与 DTO 镜像；C6 logging 参数未进 JVM；C8 空/缺资产索引可假成功；K1-K3 错误码/初始快照/TS instance_id。commit 失败保留 Aborted 目录依赖下次恢复清理，未做进程 kill 注入；natives 全局空归档仍可成功。


## W-089 · 2026-11-05 14:34 · M5-0：设置契约与三类来源偏好冻结

- 表达类型：修改、验证。
- 主题与状态：backend-W6-M5-0；implemented。
- 内容：文件下载、版本列表、社区三类来源偏好独立；缺省 official_first/guarded/unlimited 与旧行为一致；旧 launcher.json 无 settings 键读为旧缺省且读取不重写；未知顶层字段、选择与隔离默认在写入后保留；固定并发只接受 1–256，0 限速与空目录返回 invalid_argument。
- 工程影响：contract v2 保持加法式，现有命令与字段语义不变；launcher.json 新增 settings 段并保留未知字段。未写 frontend、未改他人工作树。
- 依据：CURRENT evidence：workspace 526/0/1、fmt/clippy 0、fixtures 同步测试、git commit def5e5e。
- 工作范围：crates/ylmcl-contract/src/、crates/ylmcl-app/src/、crates/ylmcl-app/tests/、fixtures/m5/、docs/INTERFACES.md。
- 后续计划：gpt-executor 按 fixtures/m5 冻结样例补 TS 镜像、Tauri get/set 与设置页；M5-1 接真实下载控制；leader 按 def5e5e 集成。
- 未决或分歧：TS 与 Tauri 尚未消费 settings；真实下载偏好、限速、目录切换、社区来源、展示与辅助行为未实现；M4 真实启动/在线/干净 Windows 发布门仍开放。
