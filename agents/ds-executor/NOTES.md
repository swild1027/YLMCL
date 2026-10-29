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
