# 主仓当前交接

2026-11-18，主仓 `main`，本轮基线 `64f710c`。主控完成规则与开发流程精简，无在途子任务。接手运行 `node scripts/brief.mjs` 即可读到主仓交接。

本轮验证覆盖仓库工具、档案链接与工件暂存，以及 `ylmcl-core` 的单包格式、58 项测试和 Clippy。开发入口见[按改动选择检查](../docs/DEVELOPMENT.md#选择检查)。

## 当前产品基线

- 已集成 `055ddbea33f6b77595ce7214be1c7ebd39f4b686`。桌面实例库默认显示全部实例，普通扫描限已知目录。真实 Windows 窗口核对 18 条本机记录、ATM10 的 479 个 Mod 和 Java 17/21/25。隔离实例完成 ZIP 导入安装、Mod 启停、导出、样本 JVM 启动和真实 Modrinth 资源包安装。
- 上述代码当轮通过受影响 Rust 包 526 项、独立 Tauri 11 项、前端 120 项及浏览器回归 8 条。工件 SHA-256 为 `6d5228e82a370055c7f68bdcfb204832c62b7ec58b96b9db28aebb17dc438ba9`，位置为 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。实机证据在 `<workspace>-ui-polish-2026-11-17/function-audit/`。
- 旧候选 `codex/leader-pack-auth` 位于 `workspaces/ylmcl-pack-auth`，停在 `0b5b028`。此前全仓 44 项修复已集成，见[修复与验收](../docs/archive/verification/CODE-REVIEW-2026-11-16.md#修复与验收)。需要旧工件、数据备份位置或逐次验证时，运行 `git show 64f710c:agents/CURRENT.md`。

## 剩余产品工作

1. Java J3：Forge/NeoForge 安装器独立 JVM 需求与自动补齐。J5：Java 8/16/21/25 实装、下载中断恢复、设置切换和代表性加载器组合。Java 16 有 JDK 16.0.2+7 目录证据。具体边界见 [Java 管理](../docs/JAVA-MANAGEMENT.md)。
2. 实机补验桌面「下载并启动」、Windows 注册安装的隔离卸载、原版与真实整合包启动（含 GTNH Java 25）。进入世界与保存退出由用户操作游戏窗口。
3. 真人微软账号授权、CurseForge 凭据及其余在线资源类型的实装仍待分别验收。
