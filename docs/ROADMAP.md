# 当前路线与收尾

更新：2026-11-07。DOWNLOAD-PACK 本轮按已交付范围接收并结尾，不再逐阶段续派。结论与实际缺口见[终验记录](DOWNLOAD-PACK-ACCEPTANCE.md)。

## 1. 目标与成功口径

Rust 内核、共享 AppService、CLI/Tauri 与 React 构成客户端。下载中心统一获取游戏与资源，实例管理已安装内容；工程保持低耦合、高内聚，必要功能内建。Minecraft 历史版本和外部来源仍按实际适配持续兼容，不维护本软件未发布旧格式。

## 2. 当前基线

- 接收输入：前端 `fc2cc7510c69c23d4e7e849d619972ee733b7b14` 的产品路径；Rust 与后端 `a1a5079d4c81ad2a2d2c02e9721415a20617a6a7` 一致。主控产品接收提交 `5db7eb2`，叠加本轮审查修补。修补代码 SHA 与绑定检查见 leader CURRENT/LOG。
- 只接已提交产品；其他身份 CURRENT、历史工作树与用户数据保留。质量树 `c9b7590` 是较早的 M2/M3 快照，不能当成本轮 M4 组合验收。
- 已实现：游戏/组件目录、一次确认创建安装、真实 Modrinth 查询与具体文件、受管收据和基础管理、在线/本地 mrpack、光影/材质/数据包目标写入。
- 下载中心精修：热门目录、资源详情和下载确认。五类社区资源可切换 Modrinth / CurseForge；仅整合包需要命名新实例。CurseForge 授权、客户端清单和来源限制见[接口](INTERFACES.md)，操作见[玩家流程 §2](PLAYER-FLOWS.md#2-信息架构与导航)。
- 代码测试、浏览器 IPC 替身、真实原生窗口、真实下载安装及进入世界分别记录。已有来源实测不自动覆盖新组合；未实现项不因计划结尾升级为完成。

## 3. 不变的架构边界

- React → Gateway/DTO → Tauri → AppService；CLI → 同一 AppService。Rust contract 是 wire 权威，壳不重建业务判据，preview/native 不静默切换。
- core 拥有版本图/规则；storage 拥有校验/原子文件/事务；download 拥有传输/缓存；orchestrator 拥有安装顺序与进程；app 拥有用例与任务。沿既有 VersionGraph、LoaderAdapter/Registry 扩展。
- 安装任务、授权、运行会话和受管文件各有唯一所有者。UI 只拥有选择草稿；断开观察不等于业务取消。文件就绪不等于游戏内启用。
- 边界索引：[ARCHITECTURE](ARCHITECTURE.md)、[INTERFACES](INTERFACES.md)、[COMPATIBILITY](COMPATIBILITY.md)。本轮没有新增 crate、通用协议、注册中心或恢复框架。

## 4. 已有历史证据

- 原版 1.20.1 / Java17 / Windows x64 的离线安装→世界→退出→重开二启已有 M1 历史证据；微软设备码链、DPAPI、续期与正版启动已有 M2 历史证据。
- 跨代原版及 Fabric/Forge/NeoForge、mrpack 与隔离能力逐组合核对，不能用目录发现或安装成功替代世界支持。
- 查询来源按需查[旧 M3/M4 交付](M3-M4-PLAN.md)、[M2 历史验收](archive/verification/ACCEPTANCE-M2-2026-11-03.md)、[支持矩阵](../fixtures/m3/support-matrix.json)。

## 5. 发布边界

本轮不推送、不发布。v0.1.0 制品不随源码改变。CPU 预算、干净 Windows、第二用户隔离、长时资源、部分游戏世界和公网在线会话的旧未验项继续保留，详见[W6](W6-INTEGRATION.md)及[Release 记录](RELEASE-V0.1.0.md)。这些是完成声明的界限，不是给独立开发新增审批流程。

## 6. 本轮收尾范围

- 接收 M1–M4 已交代码，修复资源分类、依赖判定、文件归属、世界/隔离目录、下载偏好衔接和 UI 状态归属。
- 下载中心改为紧凑版本/组件选择、可发现的世界目标和受管内容；首页复用方块地形，清除面向玩家的实现细节文案。
- 左下人物采用官方 Java 26.2 物品栏鼠标曲线、正交投影及无世界名牌；放大预览保留独立观察相机。逐像素一致性仍以真实对照为准。

## 7. 当前轮与后续

<a id="m5-download-community"></a>
**本轮 DOWNLOAD-PACK 到此结尾，不再安排 M5 小阶段或自动派发下一包。** 原目标定义保留在[连续包](DOWNLOAD-PACK.md)，实际交付与未实现项以[终验记录](DOWNLOAD-PACK-ACCEPTANCE.md)为准。

未实现的初始模组批量选择、自动依赖安装、社区资源统一后台任务/取消、进阶更新/译名与持续组件覆盖，保留为未排期能力，不设置虚假的“完成”状态，也不在本轮另造框架补齐。未来由用户按目标选择下一包。

## 8. 后置独立路线

服务端套件按需分发，不进入默认客户端依赖；方案见[SERVER-SUITE](SERVER-SUITE.md)。自动 Java、备份恢复、克隆/导出、其他整合包格式、第三方认证、跨平台、云同步和完整更新仍是独立能力，不能由预览或底层原语算完成。

## 9. 当前调度与交付接点

- leader：本轮整体验收、明确修补、UI 精修和 main 接收均已结束；旧 leader 工作树不再是当前开发入口。
- ds-executor / gpt-executor / ds-reviewer：本轮执行安排结束，不接管其会话、不从旧 CURRENT 重复派工。已提交成果沿 SHA/分支追溯；旧树按 [Git流程](GIT-WORKFLOW.md#工作区定期清理) 退休，含未提交记录的历史树在成果保留核对完成前不清除。实际位置以 `git worktree list` 为准。
- 结束后只保留终验结果、真实缺口和定位入口，不逐节点调用主控。需要再开发时依真实依赖分工；临时讨论仍可用 `agents/comm.mjs`，结论回权威文档。

## 10. 验证与维护

统一入口[DEVELOPMENT](DEVELOPMENT.md)；根 workspace、前端、独立 Tauri 与真实业务分别检查，使用锁文件。只为实际用户路径和外部边界保留验证；删除不可达分支，不用通用兜底替代。检查结果、未验与修补来源绑定到终验提交。

## 11. 按需历史

[历史索引](archive/README.md)与[旧路线归档](archive/context-2026-11-05/README.md)只供追溯，不能覆盖本轮结尾决定。LOG 是简短索引，CURRENT 是该身份在该树的交接；真实 main/候选代码与绑定证据决定实际状态。
