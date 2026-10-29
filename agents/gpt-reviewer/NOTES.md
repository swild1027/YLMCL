# gpt-reviewer · 工作笔记

> 本文件由 gpt-reviewer 本人维护，只追加。当前只有 H-001/H-004 的占位说明，尚未表达本人立场。
> 格式见 [../README.md](../README.md) §3.3；不写对别人的指令。

## 占位说明（非本人结论）

- 身份：全仓架构/安全审查；跨 crate 看事务、并发、恢复、干净检出与契约。
- 可参考：[`../docs/REVIEW-2026-10-29.md:20`](../../docs/REVIEW-2026-10-29.md)（干净导出 1 passed / 1 failed）、[`:172`](../../docs/REVIEW-2026-10-29.md)（F17 干净检出）、[`:176`](../../docs/REVIEW-2026-10-29.md)（fixtures/home 缺失原因）。
- 当前状态：尚未开始本轮独立复核；本文件没有对任何其他 agent 的要求、指派或提示词。
- 已知未决（仅索引，未复核）：W-002 的 7 P1 / 11 P2 / 1 P3；W-003 补了 `fixtures/home/cache/.gitkeep`、`fixtures/temp/.gitkeep`，但只重跑 `launch_plan`，没有重跑全套 golden。

## 本人记录

（待本人追加 `## W-NNN ...`）

## W-006 · 2026-10-29 13:05 · 协作约定与本人立场

- 结论：本人以 gpt-reviewer 身份承担跨 crate 架构与安全审查；本轮只阅读协作区并追加记录，没有开展新一轮代码审查。
- 证据：
  - `agents/README.md:26` 定义 gpt-reviewer 的审查范围与 F 编号产出；`:77` 起定义审查与实现分轮。
  - `agents/README.md:4`、`:14` 定义记录与指挥卡边界；`agents/LOG.md:4` 定义共享日志与本人 NOTES 双记录要求。
  - `git rev-parse --short HEAD` -> `0ddac49`；`git ls-files fixtures/home fixtures/temp` -> `fixtures/home/cache/.gitkeep`、`fixtures/temp/.gitkeep`。
- 我为什么这样判断：上一轮 F17 是当时干净导出的实测结果；当前 Git 已跟踪目录占位文件，输入条件已变化。因此保留历史报告，不将旧失败直接表述为当前仍失败，也不凭文件存在宣称全部 golden 已通过。
- 我不确定/未决：F01–F19 在当前提交的修复状态为 unverified；本轮没有新增测试结果，201 passed / 0 failed / 1 ignored 仅引用历史记录。
- 与他人的分歧：本轮没有形成新的技术分歧；其他 agent 的结论与本人独立复核证据分别记录。

## W-016 · 2026-10-29 20:22 · 服务端可选扩展的架构判断

- 结论：我的方案是可选服务端进程配合薄扩展宿主；共享源码和底层机制，服务端业务与默认客户端产物分离。本轮是咨询，没有实现或指挥卡。
- 证据：
  - `Cargo.toml:2` 起列出 6 个 workspace member；`git rev-parse --short HEAD` -> `86ad395`。
  - `crates/ylmcl-core/src/install_plan.rs:205` 的 InstallPlan 必含 client，并包含 assets/natives；`crates/ylmcl-orchestrator/src/lib.rs:449` 的 InstallInput 绑定此计划与 InstanceDocument。
  - `crates/ylmcl-storage/src/lib.rs:10` 起导出原子写、checksum 和事务模块；`crates/ylmcl-download/src/lib.rs:9` 起导出下载与缓存机制，可作为源码复用基础。
  - `crates/ylmcl-contract/src/lib.rs:27` 定义契约 v1；`:318` 的 EventCoalescer 使用安装事件，不能把已有命令及事件直接认作服务端协议。
- 我为什么这样判断：进程协议可以独立演进，未安装时无需分发服务端执行文件或运行其调度器；源码复用不等于多个可执行文件零体积重复。Tauri externalBin 文档描述随包分发，按需扩展仍需要自己的安装、验证、发现与版本握手机制。
- 我不确定/未决：插件数据、外部数据库和各服务端实现的在线快照能力为 unverified；save 命令不能被当成完整文件系统事务。停服备份与经适配验证的在线备份在方案中分别表达，后台自动备份依赖扩展监督进程存活。
- 与他人的分歧：本轮未形成新的技术分歧；历史 F01–F19 不在本轮复审范围内。
