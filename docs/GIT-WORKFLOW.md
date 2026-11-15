# 本地Git工作

主控规则在[AGENTS](../AGENTS.md)，实际代码与未提交归属在[CURRENT](../agents/CURRENT.md)。固定角色、领取session、消息机及bootstrap已退休。

- 优先复用合适的当前树；隔离并行修改或集成时使用独立worktree，放主仓`workspaces/`。使用当前工具提供的worktree能力；没有工具时用Git原生命令。
- 接收明确提交SHA，检查差异与受影响行为。main和候选分开；主仓有未归属改动时不强行合并。
- 精确`git add -- <paths>`，查看暂存差异，运行`git diff --cached --check`与`node scripts/git-doctor.mjs --check --staged`后提交。
- 不以reset/stash/clean、删除锁或改引用消除未知现场。删除树先核对未提交输入、分支引用和ignored数据；删除checkout不等于允许丢弃成果。
- 主控在任务内管理本地提交/分支/集成；推送和产品Release分别遵循用户明确命令。

Git本身不要求Bash。具体工具若要求shell，按该工具真实报错处理，不沿用旧Kimi环境前提。
