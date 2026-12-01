# 主仓当前交接 · 2026-12-01

主仓即本次工作树，分支 `main`。本轮产品 `d29613993f6075f8f34dfcf5be69adf162aa003b`：修正 Mod 长行横向拉伸；安装结果、失败修复和单文件收据就地操作；服主台有独立主题、仪表与窄窗目标选择。保留接手的 33 个已跟踪改动和 2 个未跟踪文件（下载、版本封面、运行时等），预览含这些已有工作，只提交本轮差异。无候选树、无在途审查、无推送或发布。

## 已集成的本地交付

下表的候选树均在主仓 `workspaces/` 下，分支均为 `codex/<树名>`。证据目录均相对于 `<workspace>-suite-validation/`。

| 工程 / 候选树 | 产品代码 → 候选 HEAD | 已验与取证入口 |
| --- | --- | --- |
| 客户端与服主视觉 · 主仓 `main` | `d296139` | 普通用户 Windows 隔离候选见 `operator-desk-eaea56a/本轮实机对照.html` 和同目录两个快捷方式（同一份测试数据、可两端切换）。真实安装 Fabric 1.20.1 + Sodium，读回收据摘要；最终桌面复查安装目标、Mod 右侧操作、按收据返回与双端切换。测试 JVM 核过实例与全局命令失败、保存返回、同实例新尝试；签名套件实窗核过双主题、服务器注册、启停、配置、备份和终端。125 项前端测试、preview/native 构建、10 组浏览器、独立 Tauri 13 项；本轮未改根 Rust、未重跑根 Rust。证据 `player.json`、`operator.json`、`repair-final.log`、`repair-global.log`、`window-verified.log`、`browser-final.log`。 |
| 玩家后端 · `player-backend` | `2502665`（同一提交） | 正常 CLI 安装复用已有原版材料，跨版 Range 重建、故障实验、真实区域文件试恢复。接入原改动后的主仓：根 Rust 868 项、独立 Tauri 13 项、前端 121 项及 Clippy 通过。见 `player-backend-4d4660a/acceptance-2502665.json` 和[接线说明](../docs/PLAYER-BACKEND.md)。 |
| 服主套件 · `server-engineering` | `d6b57e2` → `2ab45ca` | Paper、Java 21、LuckPerms 实测维护、备份、权限和可写试恢复，独立测试服与副本的箱子内容分别读回。见 `server-engineering-4897571/acceptance-d6b57e2.json`；可打开同目录 `Windows-0.2.0-d6b57e2/` 的工作台快捷方式。 |
| 客户端 · `client-engineering-candidate` | `8110114` → `7391165` | 普通用户 Windows 真窗验证启动窗口交接、日志、资源补回、朋友对单与 Modrinth 续页。见 `client-engineering-44747161/acceptance-8110114.json`；同目录 `Windows-8110114/` 有桌面、CLI 和原版手动验收快捷方式。 |

## 下一步与未验边界

- 延续第三版[玩家流程](../docs/PLAYER-JOURNEYS.md)与第二版[玩家工作台](../docs/PLAYER-WORKBENCH.md)。本轮签名套件为隔离开发预览，未绑定正式更新源。北岸值守服为新目录中的 Paper 1.21.1，已接入、真实创建备份，交付时停服；未对日常服务器操作，未验证该服玩家入服、整套插件或世界恢复。玩家收据匹配不等于已在游戏内加载。

- 客户端日常视觉重构已落地，游戏时刻与本地包成员估算已接线。故障试验副本、个人性能对照、世界验收卡、环境撤销等尚未完成玩家图形入口；不做边下边玩。已测的是材料流量与指定步骤，不是整包加速或真实帧时间收益。
- 游戏内进入世界、背包与玩法、保存退出留给用户验收。桌面冷下载到就绪已实测一组 Fabric；真实 Minecraft 进程进入世界与保存退出未验。仍缺隔离卸载、真人微软账号和 CurseForge 凭据流程、GTNH／NeoForge 及多 Java 组合的完整实机覆盖；详见[Java 管理](../docs/JAVA-MANAGEMENT.md)与[失败反例](FAILURES.md)。
- 服主侧的物理掉电、真实外部数据库与世界的一致时点、其他核心／权限插件和低端硬件长期负载未验。两端后续范围从[产品路线](../docs/ROADMAP.md)进入。

其余本地树、分支与 HEAD 用 `git worktree list` 查，不据此认定有在途任务。完整旧交接（各候选、工件位置、散列、未完项与逐轮验收）可用 `git show 9512bcf64a33441380559dc2c139ab2ddcd3a5d5:agents/CURRENT.md` 读取。
