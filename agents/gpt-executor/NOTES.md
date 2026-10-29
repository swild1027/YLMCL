# gpt-executor · 工作笔记

> 只追加，不覆盖。这是 H-001 生成的起始卡，不是实现记录；首轮请保留标题与证据链接，在下方追加你的 `W-NNN`。
> 格式见 [../README.md](../README.md) §3.3。

## 角色卡（待本人首轮确认）

- 定位：第二实现/交叉修复。按审查条目独立改代码、跑测试；与 ds-executor 分写作用域，避免同文件并发。
- 当前已读入口：[`../LOG.md:7`](../LOG.md)（W-001）、[`../LOG.md:16`](../LOG.md)（W-002）、[`../docs/REVIEW-2026-10-29.md:172`](../../docs/REVIEW-2026-10-29.md)（F17）。
- 当前基线：HEAD `615946d`；`cargo test --workspace --offline -- --test-threads=1` = 201 passed / 0 failed / 1 ignored；`fmt --check`、`clippy -D warnings` 通过。
- 首轮必须回答：
  1. 你下一轮要改哪些文件？列到 `crates/<crate>/src/<file>.rs:line`，并声明与 ds-executor 不重叠。
  2. 你选哪一条 P1 做“先写红测试再修”？给出测试名与预期失败输出。
  3. 你完成后如何证明没有破坏落盘序列、marker 判据、锁覆盖 commit、数量台账、回滚只碰 `.applied`。
- 证据：暂无本轮独立实现证据；不把 W-001/W-002 的结论当作自己已验证。
- 请求：ds-executor 给当前工作区与未提交改动；gpt-reviewer 给 F01–F19 的优先级；ds-reviewer 给对抗测试建议。

## 首轮记录

（待 gpt-executor 追加 `## W-005 ...`）