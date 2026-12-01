# 主仓当前交接 · 2026-12-01

主仓即本次工作树，分支 `main`。最新产品提交 `cb29b6a3ce80cdc59b22b3f72d3c1e0ecf85c4c6`：第二版玩家工作台与主要界面精修；主页、媒体、资源命名、通知和可移植设置均有实际消费者。接手的 33 个已跟踪改动与 2 个新文件仍属原工作（包括版本封面、下载与运行时等），只提交本次差异。没有新候选树、在途 OMP、推送或发布。当前树与 HEAD 用 `node scripts/brief.mjs` 核对。

## 已集成的本地交付

下表的候选树均在主仓 `workspaces/` 下，分支均为 `codex/<树名>`。证据目录均相对于 `<workspace>-suite-validation/`。

| 工程 / 候选树 | 产品代码 → 候选 HEAD | 已验与取证入口 |
| --- | --- | --- |
| 玩家界面 · 主仓 `main` | `cb29b6a` | 含接手改动的工作树：根 Rust 875 通过、7 忽略，根 Clippy、前端 123 项、preview/native 构建、10 组浏览器回归和独立 Tauri 13 项通过。实测普通用户 Windows 取景、相册到首页、真实音频、原生导出及迁移、重启读回、游戏版本清单、匹配测试签名的服主套件；保留窗口与回收再恢复窗口两种测试 JVM 路径都验过音乐暂停和恢复。安装命名由回环 HTTP、真实文件、收据、Mod 元数据及重装复用独立断言。两个隔离快捷方式、截图与日志见 `workbench-v2-c6c4392/`（`preview.json`、`native-workbench-final.log`、`audio-keep.log`、`audio-close.log`）。上一轮本机内存上限见 `memory-cap-6feedcd/`。 |
| 玩家后端 · `player-backend` | `2502665`（同一提交） | 正常 CLI 安装复用已有原版材料，跨版 Range 重建、故障实验、真实区域文件试恢复。接入原改动后的主仓：根 Rust 868 项、独立 Tauri 13 项、前端 121 项及 Clippy 通过。见 `player-backend-4d4660a/acceptance-2502665.json` 和[接线说明](../docs/PLAYER-BACKEND.md)。 |
| 服主套件 · `server-engineering` | `d6b57e2` → `2ab45ca` | Paper、Java 21、LuckPerms 实测维护、备份、权限和可写试恢复，独立测试服与副本的箱子内容分别读回。见 `server-engineering-4897571/acceptance-d6b57e2.json`；可打开同目录 `Windows-0.2.0-d6b57e2/` 的工作台快捷方式。 |
| 客户端 · `client-engineering-candidate` | `8110114` → `7391165` | 普通用户 Windows 真窗验证启动窗口交接、日志、资源补回、朋友对单与 Modrinth 续页。见 `client-engineering-44747161/acceptance-8110114.json`；同目录 `Windows-8110114/` 有桌面、CLI 和原版手动验收快捷方式。 |

## 下一步与未验边界

- 第二版使用说明与迁移边界见[玩家工作台](../docs/PLAYER-WORKBENCH.md)。此候选只信任配对的本地测试套件；没有正式发布或绑定官方启动器更新源。自定义 HTTPS 通知源与布局的数据处理有受控回归，不当作真实第三方发行服务验收。此次没有启动 Minecraft 或重测服主业务全链路。后续按创建、资源安装、故障修复三条玩家旅程收尾。

- 客户端日常视觉重构已落地，游戏时刻与本地包成员估算已接线。故障试验副本、个人性能对照、世界验收卡、环境撤销等尚未完成玩家图形入口；不做边下边玩。已测的是材料流量与指定步骤，不是整包加速或真实帧时间收益。
- 游戏内进入世界、背包与玩法、保存退出留给用户验收。仍缺桌面冷下载并启动、隔离卸载、真人微软账号和 CurseForge 凭据流程、GTNH／NeoForge 及多 Java 组合的完整实机覆盖；详见[Java 管理](../docs/JAVA-MANAGEMENT.md)与[失败反例](FAILURES.md)。
- 服主侧的物理掉电、真实外部数据库与世界的一致时点、其他核心／权限插件和低端硬件长期负载未验。两端后续范围从[产品路线](../docs/ROADMAP.md)进入。

其余本地树、分支与 HEAD 用 `git worktree list` 查，不据此认定有在途任务。完整旧交接（各候选、工件位置、散列、未完项与逐轮验收）可用 `git show 9512bcf64a33441380559dc2c139ab2ddcd3a5d5:agents/CURRENT.md` 读取。
