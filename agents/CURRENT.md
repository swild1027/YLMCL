# 主仓当前交接 · 2026-12-01

主仓即本次工作树，分支 `main`。服主工作台交付基线 `23acd1d3dd9859221c8841384be47a3dac90a72f`：按服务器与对象重组服主工作台，提供备份单文件核对与另存，接入 MCSManager 和翼龙 1.x Client API。本轮仅补充 [AGENTS.md](../AGENTS.md) 的工具与效率提示，代码基线为 `95efc7f417f8a482cc3b9dff19223c566e579386`；文档检查已过，未跑产品回归。接手前的未提交改动原样保留；本轮未建候选树、发起审查、推送或发布。

## 已集成的本地交付

下表的候选树均在主仓 `workspaces/` 下，分支均为 `codex/<树名>`。证据目录均相对于 `<workspace>-suite-validation/`。

| 工程 / 候选树 | 产品代码 → 候选 HEAD | 已验与取证入口 |
| --- | --- | --- |
| 服主工作台 · 主仓 `main` | `23acd1d` | `operator-workspace-0106d82/服主工作台 · 北岸生存服.lnk`、同目录 `界面实拍.html`、`preview.json`。普通用户实窗，独立 Paper 1.21.1 样例备份配置为 12、当前为 20；没有启动这台 Paper。受控 JVM 查名单留在玩家页、告警上下文、备份预览与单文件另存不动原服、局部恢复、交班与配置草稿、万行终端、模块换版通过。两个面板经本地 HTTP 契约对端和实窗验过目标、认证、权限、配置/输出、断线不重发；翼龙短 ID 换绑拒绝。详见 `workspace-acceptance.log`、`sample-ready.log` 与[现行工作台](../docs/SERVER-WORKSPACE.md)。根 Rust 878 过、7 忽略及 Clippy；最后绑定身份收紧后独立复跑套件 17 项和 Clippy。独立 Tauri 13、前端 125、preview/native 构建及 10 组浏览器回归通过。 |
| 玩家界面 · 主仓 `main` | `d296139` | 安装结果、失败修复、文件收据与 Mod 长行、服主主题的上一版候选及实机证据在 `operator-desk-eaea56a/`。这次没有改玩家业务。 |
| 玩家后端 · `player-backend` | `2502665`（同一提交） | 正常 CLI 安装复用已有原版材料，跨版 Range 重建、故障实验、真实区域文件试恢复。接入原改动后的主仓：根 Rust 868 项、独立 Tauri 13 项、前端 121 项及 Clippy 通过。见 `player-backend-4d4660a/acceptance-2502665.json` 和[接线说明](../docs/PLAYER-BACKEND.md)。 |
| 服主套件 · `server-engineering` | `d6b57e2` → `2ab45ca` | Paper、Java 21、LuckPerms 实测维护、备份、权限和可写试恢复，独立测试服与副本的箱子内容分别读回。见 `server-engineering-4897571/acceptance-d6b57e2.json`；可打开同目录 `Windows-0.2.0-d6b57e2/` 的工作台快捷方式。 |
| 客户端 · `client-engineering-candidate` | `8110114` → `7391165` | 普通用户 Windows 真窗验证启动窗口交接、日志、资源补回、朋友对单与 Modrinth 续页。见 `client-engineering-44747161/acceptance-8110114.json`；同目录 `Windows-8110114/` 有桌面、CLI 和原版手动验收快捷方式。 |

## 下一步与未验边界

- 首版远程只连接公开面板 API 的指定游戏实例，不做 SSH、裸机接管、私有商家网页兼容、远程回滚或 ECS 电源操作。真实公网 MCSManager、翼龙面板及各家反代、权限定制尚待用授权部署验收；受控接口不是线上联调。试玩包只使用本地测试签名。此前玩家能力见[玩家流程](../docs/PLAYER-JOURNEYS.md)和[玩家工作台](../docs/PLAYER-WORKBENCH.md)。

- 客户端日常视觉重构已落地，游戏时刻与本地包成员估算已接线。故障试验副本、个人性能对照、世界验收卡、环境撤销等尚未完成玩家图形入口；不做边下边玩。已测的是材料流量与指定步骤，不是整包加速或真实帧时间收益。
- 游戏内进入世界、背包与玩法、保存退出留给用户验收。桌面冷下载到就绪已实测一组 Fabric；真实 Minecraft 进程进入世界与保存退出未验。仍缺隔离卸载、真人微软账号和 CurseForge 凭据流程、GTNH／NeoForge 及多 Java 组合的完整实机覆盖；详见[Java 管理](../docs/JAVA-MANAGEMENT.md)与[失败反例](FAILURES.md)。
- 服主侧的物理掉电、真实外部数据库与世界的一致时点、其他核心／权限插件和低端硬件长期负载未验。两端后续范围从[产品路线](../docs/ROADMAP.md)进入。

其余本地树、分支与 HEAD 用 `git worktree list` 查，不据此认定有在途任务。完整旧交接（各候选、工件位置、散列、未完项与逐轮验收）可用 `git show 9512bcf64a33441380559dc2c139ab2ddcd3a5d5:agents/CURRENT.md` 读取。
