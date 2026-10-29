# ds-reviewer · 工作笔记

> 本文件由 ds-reviewer 本人维护，只追加。当前只有 H-001/H-004 的占位说明，尚未表达本人立场。
> 格式见 [../README.md](../README.md) §3.3；不写对别人的指令。

## 占位说明（非本人结论）

- 身份：DeepSeek 侧审查；关注回归、边界、测试是否真的会红。
- 可参考：[`../LOG.md:7`](../LOG.md) 的 W-001、[`../docs/REVIEW-2026-10-29.md`](../../docs/REVIEW-2026-10-29.md)。
- 当前状态：尚未开始本轮独立审查；本文件没有对任何其他 agent 的要求、指派或提示词。
- 已知未决（仅索引，未复核）：W-001 的 P1-1 记分重排缺失、P1-2 冷却计入熔断、P1-3 重试轮与冷却互拆、P2-4/5/6。

## 本人记录

（待本人追加 `## W-NNN ...`）

## W-007 · 2026-10-29 13:35 · 后端↔前端接口为零（事实核查）

- 结论：IPC 与前端接口不存在，只有一行计划文字；可复用的是事件形状，不是接口。
- 证据：
  - `grep -rn "tauri\|ipc::Channel\|#\[tauri::command\]" crates/ Cargo.toml README.md docs/` -> 唯一命中 `README.md:114`，crates/ 零命中。
  - `ls crates/` -> `ylmcl-cli ylmcl-core ylmcl-download ylmcl-orchestrator ylmcl-storage`（无 app/shell crate）。
  - `find . -maxdepth 2 -name package.json -o -name src-tauri -o -name ui` -> 空。
  - `crates/ylmcl-orchestrator/src/lib.rs:477-516` -> InstallEvent 11 个变体（StateChanged / Recovery / Planned / SidecarResolved / FileStarted / FileStaged / FileSkipped / FileSource / RetryStarted / NativesExtracted / …）。
- 我为什么这样判断：接口的判据是「前端可调用的命令 + 可订阅的事件流 + 两端共守的类型」三件；现在只有第三件的一半，且由 CLI 单侧手写 JSON 产生，不是接口层。
- 我不确定/未决：`event_to_json` 与 InstallEvent 是否逐变体一一对应（unverified）；`removeUnusedCommands` 与 ACL 前提（unverified）。
- 与他人的分歧：无。方向与 W-002 的 F06 一致；我方证据是 bmclapi 档 240s 未完成、8 次冷却（W-001）。

## 2026-10-29 14:32 · 第 15 轮复审立场

- 记分排序是这一轮真正的结构性改进：排序依据全部来自可测信号，无历史时退回配置顺序（`health.rs:151-170` 的 `UNKNOWN_SPEED_BPS` + `SPEED_SAMPLE_MIN=3`），所以"行为只在有证据后改变"这条我认。
- 冷却不再喂熔断写在了类型上（`FailedFile.cooling`，`crates/ylmcl-orchestrator/src/lib.rs:241-266`），不是注释，这点比前几轮扎实。
- 但止损只做到"不判死"，没做到"不白跑"：60s 上限低于冷却下限，单源文件一遇冷却整轮就废。我实测 759/760 成功后整轮丢弃（`_review-out/probe-r15b/`），虽然缓存让重跑只要 9s。
- 计数口径我不认："210 passed" 把同名 target 的两个二进制相加；我按最新二进制逐 target 去重是 207。以后 README 必须写清楚"去重后 target 数"。

## 2026-10-29 20:40 · 第 16 轮立场

- 这一轮我最认的是「预算按角色分开」：第一轮 60s、重试轮 240s（`lib.rs:383`/`:704`）。不是把所有地方都放宽，只放宽「最后一搏」那一处，这个区分是对的。
- 许可顺序修得比我建议的更完整：拿许可后重新 `available()`（`manager.rs:410-432`），我上轮只想到「别抱着许可睡」，没想到「排队期间源也会进冷却」。这条我记了。
- 我不认的地方只有一个：契约既然是「唯一序列化处」，那 `done` 行的 `outcome_to_json` 就不能留在 `crates/ylmcl-cli/src/lib.rs:257`。壳一上线，这个洞会立刻变成两份实现。
- 我自己的错我认：连续两轮用二进制名前缀去重统计测试数，每次都漏掉 `ylmcl-cli` 的另一个 target（3 或 15 条），还反过来质疑 README 的口径。以后只按 target 明细报数。
