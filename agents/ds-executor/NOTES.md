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