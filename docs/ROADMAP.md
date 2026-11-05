# 当前路线与接续

更新：2026-11-05。唯一现行计划；本次只整理文档/协调展示，不合入未验生产代码。历史长路线与原编号见[归档索引](archive/context-2026-11-05/README.md)。

## 1. 目标与成功口径

Rust内核、共享AppService、CLI/Tauri与React构成客户端；必要功能内建但低耦合、高内聚。先离线内部闭环，再微软账号；下载安装管理启动全流程逐组合验证。长期保有其他启动器兼容范围并集的适配潜力，不将固定验收组合写成版本白名单。

## 2. 当前基线

- **main产品基线**：本整理从 `2aaf4c9` 出发；M1/M2及M3/M4预览、真实界面修复已在主线。后续规则/文档提交不代表新增产品功能。
- **待接收W6候选**：`codex/integration-w6`，产品 `b9ae3ef1f798034090e7d89f866d988d7a560a7e`，验收记录 `0889b6d`。它尚未进入main；其他身份根树里的旧CURRENT不能代表该候选不存在。
- **候选验证**：root572/0/1、front95/0、独立Tauri9/0；fmt/Clippy、资源和native构建通过。仅绑定该候选，不给main背书。
- **真实原生**：两次进程RID8192；设置页保存成功，独立launcher.json确认仅官方、并发16、1MiB/s及测试目录；正常退出后重开。重开设置页遭工具几何信息错误，恢复显示、非法反馈与公网任务仍未验。前端来源 `159de9b` / W-130。
- **旧制品**：v0.1.0标签/成品不随新源码自动更新；见 [Release报告](RELEASE-V0.1.0.md)。本轮不推送、不创建Release。

当前证据细节见 [W6验收快照](W6-INTEGRATION.md)。主线、候选、已生成制品、已公开发布四件事分别核对。

## 3. 不变的架构边界

- React → Gateway/DTO → Tauri → AppService；CLI → 同一AppService。Rust contract是序列化权威，壳不重建业务规则，preview/native不静默切换。
- core：版本图/组件/规则；storage：校验、原子事务与恢复；download：来源健康/下载/缓存；orchestrator：步骤/natives/安装器进程；app：用例与各任务所有者。
- 安装、导入、授权、游戏会话各自拥有状态/资源；成功、失败、取消、panic与资源释放同权。界面断连不等于业务失败。
- 新来源/加载器差异落既有VersionGraph、LoaderAdapter/Registry及具名adapter，下载/事务/任务共享；不造UniversalPlan或第二套注册中心。见 [ARCHITECTURE](ARCHITECTURE.md)、[INTERFACES](INTERFACES.md)、[COMPATIBILITY](COMPATIBILITY.md)。

## 4. 已完成阶段与证据边界

- M1：Windows x64、原版1.20.1、Java17，离线安装→世界→退出→重开后二启有历史证据；CPU和干净Windows门未关闭。
- M2：微软设备码公共客户端链、CurrentUser DPAPI、续期、账号/正版启动已验收；不自动扩展为所有在线会话/环境已验。
- M3/M4：跨代原版、Fabric、Forge/NeoForge、mrpack、版本隔离代码已形成预览。固定组合的真实世界/自然退出/维修与Java8缺口按矩阵，不以安装成功冒充支持。
- Fabric旧remap失败已在Medium环境推进到标题初始化级；世界/退出/重开仍未验。安装器产物复用及修复来源见W6报告。

阶段来源按需查 [M3/M4交付边界](M3-M4-PLAN.md)、[M2历史验收](archive/verification/ACCEPTANCE-M2-2026-11-03.md) 与 [支持矩阵](../fixtures/m3/support-matrix.json)。main矩阵可能早于未合候选，核对来源SHA后再裁定。

## 5. 发布门保持独立

未关闭：原生重开后的设置展示/实际任务观察、真实公网下载及在线服务器、部分游戏世界链、Java8环境、CPU预算、干净Windows、第二用户不可读及长时资源。M1历史CPU1.9484%高于单逻辑核1%预算，不改预算来通过。

不得因新功能或main合并自动关闭发布门。构建、测试、进程启动、进入世界分别记录；Release必须用户明确命令。

## 6. 当前轮实现的准确范围

- 来源/并发：文件、版本列表、社区策略分别持久；现有文件/列表和固定并发由后端消费，任务启动快照只影响后续任务。社区策略不作用于认证。
- 总限速：安装器jar、工具及计划文件共享同一DownloadManager额度；受控HTTP已有聚合、取消、校验、上限回归。限速中的在途文件保留许可以约束连接/缓冲；桶锁不跨await，不承诺所有小文件抢先。
- 目录：请求cache > 显式持久cache_dir > AppConfig，**持久cache_dir仅供安装**，导入仍用原AppConfig缓存。target_dir仅是无实例且请求没给game_dir的后备，不迁移实例或旧缓存；新探针不覆盖用户文件。
- 前端展示/辅助偏好可保存，不等于对应业务已接通；旧缺省与显式持久值分开，单纯选择实例/隔离不固化M5默认。

## 7. 当前轮与后续

<a id="m5-download-community"></a>
**W6/M5下载收口：候选已实现，待补同版业务验收。** M5-0/M5-1不要从零重派；先完成§9接点，当前不扩大社区页面。

- M5-2：至少一个真实社区来源的查询/详情/文件下载，明确资源ID、依赖、hash和访问限制。复用传输健康，不绕过API权限；首个来源选定后后端先交最小契约，前端再并行。
- M5-3：Mod译名/文件名展示与过滤；只改显示，不改变文件、依赖、启用和组件事实。
- M5-4：游戏更新提示和新实例首次中文；不自动升级或每次覆盖用户配置。
- M5-5：可信启动器更新提示、公告已读、缓存相关验证及集中收口；不自动替换程序。

详细功能语义仍见 [M5专项](M5-DOWNLOAD-COMMUNITY-PLAN.md)，阶段状态只在本文。性能用相同任务64/128/256的吞吐、失败率、资源和hash测量，不以并发数字宣传速度。

## 8. 后置独立路线

服务端B4/B5是按需套件，不进默认客户端依赖。先Java原版安装/有限扫描/启停/日志/EULA/手动停服备份恢复，再自动备份/保留策略与Paper等；复用共享crate原语，私有服务端计划留套件。方案 [SERVER-SUITE](SERVER-SUITE.md) 尚不等于已实施。

全加载器代际、更多导入、自动Java、第三方认证、跨平台、云同步和自动更新不进入本轮关键路径。保留扩展边界，不提前造空框架。

## 9. 当前调度与交付接点

**主控leader先收证据，其他人可并行准备；不要求所有人串行等待。** 根main仅此次文档/规则整理，产品接收在专用集成树进行。

- leader：`workspaces/ylmcl-w6-integration` / `codex/integration-w6`，收口0889b6d；下一步只补同版窗口恢复和任务观察，满足后再裁定main。别重做已通过的全套历史检查。
- gpt-executor：`workspaces/ylmcl-gpt-w6-second` / `codex/gpt-executor-w6-second`，记录159de9b。下一步在独立测试窗口确认重开后的已保存值、非法输入及后续任务可观察行为。工具拒绝输入就让出，不能循环抢桌面。
- ds-executor：已交限速/探针修补 `be2cd89` / `594cd22`，在 `workspaces/ylmcl-ds-w6-download-fix`。生产已接入候选，不能重复派修；该树曾有session变更，接替者先brief核对，主控不冒用外来token。新后端切片须另定唯一scope。
- ds-reviewer：确认的旧缺省、目录探针和安装器共享限速修补已定向复核；只在新SHA/缺陷出现时补交集复核，不自动全仓巡检。

共享wire由后端唯一owner定义，前端消费固定样例；新接口先小提交，后端实现与前端消费随后并行。交付：SHA、scope、接口变化、检查统计、未验及未提交归属。日志重号用来源提交+身份区分，不能据编号猜先后。

实际目录以 `git worktree list --porcelain` 为准。新树统一 `workspaces/`；旧 sibling `ylmcl-ds-review-w6` / `ylmcl-gpt-m5-0` 曾被占用，没确认释放就保留。目录移动不证明任务完成，静态CURRENT无session也不证明无人写入。

## 10. 验证与维护

统一检查入口 [DEVELOPMENT](DEVELOPMENT.md)；根workspace、frontend、独立Tauri和真实业务分别验。数据/世界/凭据不进入fixtures或Git，不削弱golden/断言。结构自检：耦合方向、状态/资源唯一所有者、重复规则/序列化；必要功能内建也须可独立维护。

## 11. 按需历史

旧§2/§7/§9、M1/M2细步、W0–W5与旧指挥安排均保存在 [原文归档](archive/context-2026-11-05/README.md)。这些是已发生的顺序和证据，不是重新执行的任务。当前事实冲突时先核对§2的main/候选与最新用户决定，不拼接不同SHA的完成口径。
