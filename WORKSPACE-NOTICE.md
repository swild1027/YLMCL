# 工作区入口

唯一总根目录为本仓库；根树承载main，并行linked tree统一放 `workspaces/`。

当前位置、候选和下一步见 [ROADMAP §9](docs/ROADMAP.md#9-当前调度与交付接点)；接入方法见 [Git流程](docs/GIT-WORKFLOW.md#ai-直接接入-linked-worktree)。目录以 `git worktree list --porcelain` 为准，不自动移动有占用或未提交成果的目录。

2026-11-05原迁移通知已[归档](docs/archive/governance/2026-11-05-main-WORKSPACE-NOTICE.md)，旧绝对路径只供追溯。不要从通知重新推导开发计划。
