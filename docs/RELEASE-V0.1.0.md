# YLMCL v0.1.0 验收与 Release 报告

日期：2026-11-04。验收/集成：gpt-reviewer。版本：`v0.1.0`。

## 1. 最终裁定

**前后端已完成同版集成，Release 工程、当前自动化回归与真实原生窗口验收通过，可以交付 v0.1.0 早期预览成品。**

这不是“所有游戏组合均可玩”或“所有发布环境均通过”的声明。支持范围以 [支持矩阵](../fixtures/m3/support-matrix.json) 为准；真实游戏世界、在线服务器、干净 Windows 与第二用户等没有新证据的项目保持未验。

来源为 HEAD `7d91b664bae8b6726826f9ca8c044f76c931582b` 加已接管的前后工作树成果，快照 SHA-256 为 `a3bf938209faecf4bf346173e53357bf0079f34111f0c924919cded1115183c6`。正式集成提交、最终目标提交和成品散列由同版 `artifact-manifest.json` 记录；不使用旧 M2/W5 候选代替本次 Release。

## 2. 本次集中审查与修复

| 项目 | 当前裁定 |
|---|---|
| Q-02：账号错误阻断离线启动 | 已修。微软启动在账号不可用时仍禁用；用户可主动选择“使用实例离线身份启动”，没有静默降级。前端回归覆盖。 |
| Q-03：凭据删除失败后的重试 | 当前代码已有同租约删除与重试回归；未重复修复。 |
| Q-04：CLI 实例启动无账号 | 已修。`instance launch --account <ID>` 已完成解析、作用域校验与 AppService 转发；非启动动作拒绝该参数。 |
| Q-20/Q-21：默认隔离策略读取与未保存编辑 | 已有 `Promise.allSettled` 和编辑代次守卫；本次 TypeScript/构建通过，实际原生窗口可运行。具体损坏配置和编辑交互仍以窗口专项证据为准。 |
| Q-11：Low 完整性/GamePP 共存 | 本次成品经独立目录暂存，真实窗口进程为 Medium RID 8192，GamePP 相关 9 个进程保持运行；不扩大为所有覆盖层版本均已验证。 |
| Q-12：成果仅存于未提交工作树 | 已通过专用分支、精确暂存和正式集成提交解决；运行期 CURRENT、长日志及本机质量证据不混入产品提交。 |
| 其他历史低/中优先级问题 | 未因 Release 自动关闭。旧行号/旧代码结论不直接当当前缺陷；无证据的新问题未虚增。 |

结构上保持 `React → Gateway/DTO → Tauri → AppService` 与 `CLI → 同一 AppService`。contract v2 继续加法式兼容；版本隔离由 core/app 决定，前端不复制分类或布局规则；安装器子进程由 orchestrator 管理；账号、实例、安装任务与游戏会话仍分别拥有状态。

## 3. 验证结果

| 范围 | 当前候选实测 |
|---|---|
| 根 Rust workspace | **510 passed / 0 failed / 1 ignored**；fmt 与全 workspace Clippy `-D warnings` 通过 |
| 前端 | **87 passed / 0 failed**；TypeScript、preview 构建通过；1644 modules |
| 独立 Tauri workspace | **9 passed / 0 failed**（lib 5、main 2、账号验证 2）；fmt、Clippy 与锁定测试通过 |
| repository | 统一 `repository` 入口通过；Node **17/0**，暂存脚本 **3/0** |
| 构建 | 锁定 CLI release 与 Tauri native release 均成功；bundle 保持关闭，不冒充安装器 |
| 版本 | CLI 输出 `ylmcl-rust 0.1.0`；原生 ProductVersion/FileVersion 均为 `0.1.0` |
| 真实原生窗口 | PID 49684；标题 YLMCL；有效窗口句柄；`responding=true`；实际进程 RID 8192；正常关闭并退出 |
| 共存 | 窗口运行期间 GamePP 相关 9 个进程保持运行，没有关闭用户软件或修改 ACL |

首次 Rust 构建曾因新临时目录不存在而链接失败，创建目录后全量通过；不是业务失败。暂存工具已兼容 Windows PowerShell 与 PowerShell 7，统一检查入口使用本机实际可用宿主，未安装额外运行时或修改持久系统执行策略。

## 4. Release 成品

最终目录为 `%LOCALAPPDATA%\YLMCL\releases\v0.1.0\`。产品文件使用通用名称，内容散列如下：

| 成品 | 文件名 | SHA-256 |
|---|---|---|
| 原生桌面 | `YLMCL.exe` | `14cdf14df56910187d6d42e0b6f7afa1316ab0d59ea6a83722d7a7d81aa3dcc4` |
| CLI | `ylmcl-cli.exe` | `69d54f5c9f39e68dd939e081051b8fd3073d66d54aaa9fd94f8c23fc35ea707c` |

便携 ZIP、`SHA256SUMS.txt` 与 `artifact-manifest.json` 的实际大小、散列、提交和源码指纹以最终 manifest 为准。ZIP 只包含桌面 exe、CLI 和公开发布说明，不包含账号、DPAPI 凭据、实例、世界、游戏/Java 包、日志、WebView 数据、node_modules 或构建缓存。

这些是无签名单文件/便携成品，需要 Windows x64、WebView2 和与游戏/安装器匹配的用户 Java；不是签名安装器，不提供自动更新。

## 5. 能力与限制

- 原版 1.20.1 的微软账号、真实安装与单人世界有 M2 证据；M1 的自然退出/二次启动证据保留其历史范围。
- 原版 1.8.9/1.21.1 有真实安装证据；1.8.9 没有本机 Java 8 运行验收。
- Fabric 0.20.1 有来源与安装证据，但当前在 Fabric 自己的 remap 写入阶段失败，不宣称可玩。
- Forge 1.20.1-47.2.0 与 NeoForge 21.1.265 的真实安装器步骤和产物校验有证据；完整标题/世界/自然退出/重开仍需对应实测。
- 本地 Modrinth `.mrpack` 有导入、51 个受管文件校验和用户 overrides 归属证据；没有据此宣称所有整合包或在线包源已支持。
- 五种版本隔离策略与实例覆盖已实现并有矩阵/布局测试；既有实例不会因全局默认变化被静默迁移或合并。
- M5 的下载、社区与辅助功能属于后续计划，不是本 Release 已实现能力。

## 6. 未关闭项目

1. 真实 Forge/NeoForge/Fabric/FO 的完整游戏内流程，以及在线验证服务器会话。
2. 干净 Windows、第二 Windows 用户不可读、完整系统冷缓存和长时负载验证。
3. Fabric remap、Java 8 环境、安装器无 outputs 步骤的重复执行优化。
4. 脱离监督后的持续日志过滤，以及报告中的其他非阻断低/中优先级维护项。

本次没有执行新的真实账号授权、游戏内操作、干净环境测试或远程上传。发布渠道为本地可交付成品；GitHub 推送、标签推送和远端 Release 不在本次结果中冒充已执行。

## 7. 原生界面缺陷更正（后续修复切片）

用户实际打开成品后发现：真实模式把完整首页、人物和皮肤入口裁成了测试壳。这推翻了“原生界面已具备完整产品交互”的理解，但不推翻上述绑定旧制品的进程/构建证据。旧 `v0.1.0` 成品与其散列保持不变，不能把它们当作本修复后的成品。

修复切片恢复了左侧 WebGL 人物与鼠标跟随，增加按真实账号/实例保存的本地 PNG 外观，接通真实创建、选择、编辑、组件、隔离、安装、启动、运行会话与日志界面；下载页不再要求手工查询测试任务。契约仍以 Rust 为权威，实例、账号、外观和运行状态分别归现有服务所有，不以 preview/localStorage 代替真实业务。

验证：Rust workspace **514 passed / 0 failed / 1 ignored**；前端 **94 passed / 0 failed**，preview/native 构建通过；独立 Tauri **9 passed / 0 failed**，fmt、Clippy 和原生构建通过。实际 Medium 窗口中使用隔离的“原生验收”测试实例完成创建、人物切换、旋转、默认 Alex 与 PNG 保存；重开后恢复实例、选择和皮肤。未接触真实账号或现有游戏实例。

原生 `.mrpack` 拖放已使用 Tauri 实际路径事件、导入后选择和安装调用接通，并有输入/顺序回归；当前自动化工具的跨窗口坐标与焦点限制未能送达有效鼠标拖放，因此**实际拖包仍需一次人工复核**，不宣称已实测通过。官方在线皮肤上传、社区资源和 M5 辅助功能没有借本次修复宣称完成。

补充：repository 统一入口中的 `worktree-bootstrap.test.mjs` 在 `coordinator.workspace().root` 断言失败；干净 main 基线 `43b0a21` 也复现，与本 UI 切片无关。本轮未修改该工具或测试，保留单独修复入口，不把其他分项通过写成全仓统一门通过。
