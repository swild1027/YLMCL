# 工作区迁移通知

日期：2026-11-05
发布人：leader

`ylmcl-rust` 现在是唯一总工作区。根目录是权威主工作树并承载 `main`；并行 Git worktree 统一放在：

```text
[USER_HOME]\Documents\deepseek-harness\default-workspace\ylmcl-rust\workspaces\
```

## 各位现在去哪里接手

- 主控/最新共同入口：`ylmcl-rust`
- M5/W6 协调：`ylmcl-rust\workspaces\ylmcl-w6-coordination`
- M5/W6 集成：`ylmcl-rust\workspaces\ylmcl-w6-integration`
- 调度规则：`ylmcl-rust\workspaces\ylmcl-dispatch-rule`
- M5 后端：`ylmcl-rust\workspaces\ylmcl-m5-0`
- M5-1 后端：`ylmcl-rust\workspaces\ylmcl-ds-m5-1`
- M5-1 复核：`ylmcl-rust\workspaces\ylmcl-ds-review-w6` 目标位置；当前仍临时位于旧路径，见下方例外
- M5 前端：`ylmcl-rust\workspaces\ylmcl-gpt-m5-0` 目标位置；当前仍临时位于旧路径，见下方例外
- M5 前端补充/验证：同名 `ylmcl-gpt-m5-*`、`ylmcl-gpt-w6-*` 目录均已迁入 `workspaces/`
- M4 收口与 W6 兼容/下载修复：同名 `ylmcl-ds-*` 目录均已迁入 `workspaces/`
- v0.1.0 历史集成：`ylmcl-rust\workspaces\ylmcl-v0-1-0-integration`
- 旧原生产品修复：`ylmcl-rust\workspaces\ylmcl-native-product`
- 根目录上原来的质量报告改动：`ylmcl-rust\workspaces\ylmcl-pre-v0-1-0-main`

## 临时例外

以下两个目录仍被活动句柄占用，暂时留在 default-workspace 同级，内容、分支和未提交改动均未丢失：

```text
[USER_HOME]\Documents\deepseek-harness\default-workspace\ylmcl-ds-review-w6
[USER_HOME]\Documents\deepseek-harness\default-workspace\ylmcl-gpt-m5-0
```

释放相关进程/会话后，在 `ylmcl-rust` 运行：

```powershell
git worktree move ..\ylmcl-ds-review-w6 workspaces\ylmcl-ds-review-w6
git worktree move ..\ylmcl-gpt-m5-0 workspaces\ylmcl-gpt-m5-0
```

不要使用强制删除；若移动仍失败，先保留现场并报告占用进程。

## 规则

- 新 linked worktree 一律创建在 `ylmcl-rust\workspaces\ylmcl-<topic>`。
- 不再在 default-workspace 下创建 `ylmcl-*` 同级目录。
- 各工作树中的未提交改动、`target/`、测试实例和证据随原目录迁移；移动后先运行 `git status --short --branch` 核对。
- 旧 `ylmcl-main-v0-1-0` 已移除；其 target 已备份到 `ylmcl-rust\target\main-v0-1-0`。
- 根 `target/`、WebView、node_modules、测试数据和实例仍按原规则保留，不递归清空。
