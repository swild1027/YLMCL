# 主仓当前交接 · 2026-12-01

主仓即本次工作树，分支 `main`。本轮游戏侧适配器与 Rust 预览入口代码 `586d15ae0deeafed2af8e1426d4f0d80c100652d`，操作工具 `b2fad23`；从干净源归档构建交付二进制，不混入主仓原有的 33 个已跟踪修改和 2 个未跟踪文件。无新候选工作树、推送或 Release。正式工作台仍只创建停服世界回退点。

## 已集成的本地交付

下表的候选树均在主仓 `workspaces/` 下，分支均为 `codex/<树名>`。证据目录均相对于 `<workspace>-suite-validation/`。

| 工程 / 候选树 | 产品代码 → 候选 HEAD | 已验与取证入口 |
| --- | --- | --- |
| Forge 在线固定世界 · 主仓 `main` | `586d15a` → `b2fad23` | [实验与试用证据](../docs/research/hot-backup-forge-1.20.1.md)。`forge-capture-20261201-220752/YLMCL-Forge1201-热备份开发预览.zip`。Forge 47.4.0 / Hocraft-Sv 2.0.6 官方清单 86 个 JAR，实际 Forge 客户端，六点、两点逐文件恢复并重进服，玩家/箱子/下界/Create 转速一致；干净代码再次独立复验于 `pack-bhAq7S`。体积对照 `pack-c57nvY/scale.json`；朋友配置脱敏专测 `reference-kits/fabric-external-auth-75481baf/run-hJ8bNm`。干净套件常规 17/预览 18 过，各 1 忽略，预览 Clippy 过；未跑全仓 Rust、客户端前端或 Tauri。 |
| 在线备份实测 · 主仓 `main` | `81d5d00`（仅研究） | [实验与复核](../docs/research/hot-backup-paper-1.21.1.md)。`hot-capture-b96f197/bench-1QIVpd/metrics.json`：24 个性能窗口、2 个恢复对照。另有独立常规复测和引擎失败后恢复保存回执；10 份临时卷影全部释放。套件 19 项通过，实验专用入口默认忽略；未改玩家前端、Tauri 或发布程序。服主提供的 ZIP 只当配置测试数据，每轮回归复用仓外脱敏副本；本轮 `reference-kits/fabric-external-auth-75481baf/run-6Kc2ah/result.json` 通过，未访问正式服。 |
| 轻量备份 · 主仓 `main` | `f36e25b` | `light-backups-95efc7f/世界回退点 · 北岸存档试验服.lnk`、同目录 `占用实测与面板截图.html` 和[实现说明](../docs/WORLD-POINTS.md)。两组隔离 Paper 三维度世界各留 30 份，NTFS 文件分配实测约 4.93 / 16.60 MiB（区域文件时间戳变更／每次新增 512 KiB 不可重复数据）。第 1、15、30 份逐文件 SHA-256 读回，两组均验证原服回退与撤回；局部变更组三份还原副本在 Java 21 / Paper 1.21.1 就绪、保存、正常退出。见 `space-verified.log`、`paper-restores.json`、`delivery-window.log`、`delivery-preview.log`。根 Rust 限并行后 880 过、7 忽略，Clippy 通过；最终套件 19 项；独立 Tauri 13、前端 125 与 native 前端构建。第一次根测试并行构建时遇 Windows 提交内存不足；无须变更编译或系统配置。 |
| 服主工作台 · 主仓 `main` | `23acd1d` | `operator-workspace-0106d82/服主工作台 · 北岸生存服.lnk`、同目录 `界面实拍.html`、`preview.json`。普通用户实窗，独立 Paper 1.21.1 样例备份配置为 12、当前为 20；没有启动这台 Paper。受控 JVM 查名单留在玩家页、告警上下文、备份预览与单文件另存不动原服、局部恢复、交班与配置草稿、万行终端、模块换版通过。两个面板经本地 HTTP 契约对端和实窗验过目标、认证、权限、配置/输出、断线不重发；翼龙短 ID 换绑拒绝。详见 `workspace-acceptance.log`、`sample-ready.log` 与[现行工作台](../docs/SERVER-WORKSPACE.md)。根 Rust 878 过、7 忽略及 Clippy；最后绑定身份收紧后独立复跑套件 17 项和 Clippy。独立 Tauri 13、前端 125、preview/native 构建及 10 组浏览器回归通过。 |
| 玩家界面 · 主仓 `main` | `d296139` | 安装结果、失败修复、文件收据与 Mod 长行、服主主题的上一版候选及实机证据在 `operator-desk-eaea56a/`。这次没有改玩家业务。 |
| 玩家后端 · `player-backend` | `2502665`（同一提交） | 正常 CLI 安装复用已有原版材料，跨版 Range 重建、故障实验、真实区域文件试恢复。接入原改动后的主仓：根 Rust 868 项、独立 Tauri 13 项、前端 121 项及 Clippy 通过。见 `player-backend-4d4660a/acceptance-2502665.json` 和[接线说明](../docs/PLAYER-BACKEND.md)。 |
| 服主套件 · `server-engineering` | `d6b57e2` → `2ab45ca` | Paper、Java 21、LuckPerms 实测维护、备份、权限和可写试恢复，独立测试服与副本的箱子内容分别读回。见 `server-engineering-4897571/acceptance-d6b57e2.json`；可打开同目录 `Windows-0.2.0-d6b57e2/` 的工作台快捷方式。 |
| 客户端 · `client-engineering-candidate` | `8110114` → `7391165` | 普通用户 Windows 真窗验证启动窗口交接、日志、资源补回、朋友对单与 Modrinth 续页。见 `client-engineering-44747161/acceptance-8110114.json`；同目录 `Windows-8110114/` 有桌面、CLI 和原版手动验收快捷方式。 |

## 下一步与未验边界

- 正式版仍为停服取点。Forge 1.20.1 开发预览仅供测试服，取点仍在游戏线程全量复制与复读；未做自动接管、其他加载器、自动轮换或云端助手。下一步优先验证提前分批落盘、缩短最终取点窗口，不能取消一致性确认。翼龙 1.x 支持按授权创建/列出原生面板备份；MCSManager 仅提交停服目录 ZIP，看到文件不等于已校验。签名 Windows 真窗搭配本地 HTTP 契约对端；未拿公网面板的账号做生产联调，不支持远程回滚、网页定制或云主机电源操作。实际占用受世界内容、变化方式与文件系统影响，测试不代表线上 TPS、真实玩家入服或负载下延迟。

- 客户端日常视觉重构已落地，游戏时刻与本地包成员估算已接线。故障试验副本、个人性能对照、世界验收卡、环境撤销等尚未完成玩家图形入口；不做边下边玩。已测的是材料流量与指定步骤，不是整包加速或真实帧时间收益。
- 游戏内进入世界、背包与玩法、保存退出留给用户验收。桌面冷下载到就绪已实测一组 Fabric；真实 Minecraft 进程进入世界与保存退出未验。仍缺隔离卸载、真人微软账号和 CurseForge 凭据流程、GTNH／NeoForge 及多 Java 组合的完整实机覆盖；详见[Java 管理](../docs/JAVA-MANAGEMENT.md)与[失败反例](FAILURES.md)。
- 服主侧的物理掉电、真实外部数据库与世界的一致时点、其他核心／权限插件和低端硬件长期负载未验。两端后续范围从[产品路线](../docs/ROADMAP.md)进入。

其余本地树、分支与 HEAD 用 `git worktree list` 查，不据此认定有在途任务。完整旧交接（各候选、工件位置、散列、未完项与逐轮验收）可用 `git show 9512bcf64a33441380559dc2c139ab2ddcd3a5d5:agents/CURRENT.md` 读取。
