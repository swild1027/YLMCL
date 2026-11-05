# 接手资料归档索引 · 2026-11-05

这里保存被精简入口替代的历史正文，**不进入默认接手阅读集**。当前计划只看 [ROADMAP](../../ROADMAP.md)，当前规则只看 [AGENTS](../../../AGENTS.md) 与 [PROTOCOL](../../../agents/PROTOCOL.md)。

## 两个来源，不混同

- main快照 `2aaf4c90d1f996cff5f461c5e10ff98d73257764`：[旧路线](../planning/2026-11-05-main-ROADMAP.md)、[H决定及旧规范](../governance/2026-11-05-w6-README.md)、[共享LOG](../journals/2026-11-05-w6-LOG.md)、[原迁移通知](../governance/2026-11-05-main-WORKSPACE-NOTICE.md)。
- W6候选收口 `0889b6d3a90571bd978c2dedbc5ac7ea17ac72e5`：[更完整的W日志](../journals/2026-11-05-w6-LOG.md)、[H索引](../governance/2026-11-05-w6-README.md)、[主控表达](../journals/2026-11-05-w6-leader-NOTES.md)、[当时路线](../planning/2026-11-05-w6-ROADMAP.md)。候选生产输入是b9ae3ef，未因本归档进入main。
- 四身份历史表达：[leader](../journals/2026-11-05-w6-leader-NOTES.md)、[后端](../journals/2026-11-05-main-ds-executor-NOTES.md)、[质量](../journals/2026-11-05-main-ds-reviewer-NOTES.md)、[前端](../journals/2026-11-05-main-gpt-executor-NOTES.md)。旧角色/专题按规划、验收和前端分类；原路径保留短跳转。

## 精确追溯方法

1. 知道W/H号：只在上述对应LOG/README查该条；同号有多个来源时同时带身份与SHA，不推测为一条。
2. 找原文件/旧行号：读取 [manifest.json](manifest.json) 的source_commit/source_path；用 `git show <SHA>:<原路径>`。归档内部相对链接按原目录解释，不能据旧链接把历史任务当新待办。
3. manifest给源字节/归档字节SHA-256。transformations显式标明本机标识遮蔽、链接重定位/换行和以较完整快照去重；redacted专指脱敏。原始字节仍在对应Git提交，未重写历史。

原文W/H编号、当时结论与未验项保留，不重新编号已发生记录。本次活动LOG保留W131作为取号高水位；协调工具仍按本树取号，跨树落笔须核对别处，不声称全局锁。

旧CURRENT没有代改：main中其他身份的M1快照不代表当前任务。实际交付位置与下一步直接见ROADMAP §9，不必翻完这里才能接手。
