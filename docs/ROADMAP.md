# 当前路线与调度

2026-11-07 用户确认开工 [本机版本库与版本设置](LOCAL-VERSIONS-PACK.md)。DOWNLOAD-PACK 已按交付范围收尾，结论与实际缺口见[终验记录](DOWNLOAD-PACK-ACCEPTANCE.md)。

## 1. 目标与成功口径

Rust 内核、共享 AppService、CLI/Tauri 与 React 构成客户端。下载中心统一获取游戏与资源，实例管理已安装内容；工程保持低耦合、高内聚，必要功能内建。Minecraft 历史版本和外部来源仍按实际适配持续兼容，不维护本软件未发布旧格式。

## 2. 当前基线

- 当前共享 main 为 `a885ce6`；LittleSkin、扩展整合包导入和统一后台下载仍在 `codex/leader-pack-auth` / `workspaces/ylmcl-pack-auth`，最新产品候选 `98bf8d2`，尚未合入 main。优化切片与受测主流程已终验；共享 main 的其他身份未提交协作记录保留，未在脏主树更新 main。以下本机版本包基线与旧交付为历史接点。
- 本机版本包的产品基线为 main `f5a5e72aea039809357b3aeade89b96c628a7d66`。计划接收后，各角色从开工卡指定的已提交 SHA 接入。新增功能的候选与验收证据由各 owner 和质量绑定实际 SHA。
- 上一轮产品接收提交为 `5db7eb2`，其后有下载中心精修、CurseForge 接入、验证修补和工作树卫生记录。旧质量树 `c9b7590` 属于 M2/M3 历史快照。上一轮交付 SHA 和证据按[终验记录](DOWNLOAD-PACK-ACCEPTANCE.md)追溯。
- 已实现：游戏/组件目录、一次确认创建安装、真实 Modrinth 查询与具体文件、受管收据和基础管理、在线/本地 mrpack、光影/材质/数据包目标写入。
- 下载中心精修：热门目录、资源详情和下载确认。五类社区资源可切换 Modrinth / CurseForge；仅整合包需要命名新实例。CurseForge 授权、客户端清单和来源限制见[接口](INTERFACES.md)，操作见[玩家流程 §2](PLAYER-FLOWS.md#2-信息架构与导航)。
- 代码测试、浏览器 IPC 替身、真实原生窗口、真实下载安装及进入世界分别记录。已有来源实测不自动覆盖新组合；未实现项不因计划结尾升级为完成。
- LOCAL-VERSIONS-PACK 的接收产品为 `2635c6d`。原候选 `64952ef` 的终验退回及其后主控复验均见[本包终验记录](LOCAL-VERSIONS-PACK-ACCEPTANCE.md)。

## 3. 不变的架构边界

- React → Gateway/DTO → Tauri → AppService；CLI → 同一 AppService。Rust contract 是 wire 权威，壳不重建业务判据，preview/native 不静默切换。
- core 拥有版本图/规则；storage 拥有校验/原子文件/事务；download 拥有传输/缓存；orchestrator 拥有安装顺序与进程；app 拥有用例与任务。沿既有 VersionGraph、LoaderAdapter/Registry 扩展。
- 安装任务、授权、运行会话和受管文件各有唯一所有者。UI 只拥有选择草稿；断开观察不等于业务取消。文件就绪不等于游戏内启用。
- 边界索引为 [ARCHITECTURE](ARCHITECTURE.md)、[INTERFACES](INTERFACES.md)、[COMPATIBILITY](COMPATIBILITY.md)。本机版本功能沿现有 crate、版本解析、任务和文件事务实现。

## 4. 已有历史证据

- 原版 1.20.1 / Java17 / Windows x64 的离线安装→世界→退出→重开二启已有 M1 历史证据；微软设备码链、DPAPI、续期与正版启动已有 M2 历史证据。
- 跨代原版及 Fabric/Forge/NeoForge、mrpack 与隔离能力逐组合核对，不能用目录发现或安装成功替代世界支持。
- 查询来源按需查[旧 M3/M4 交付](M3-M4-PLAN.md)、[M2 历史验收](archive/verification/ACCEPTANCE-M2-2026-11-03.md)、[支持矩阵](../fixtures/m3/support-matrix.json)。

## 5. 发布边界

本轮不推送、不发布。v0.1.0 制品不随源码改变。CPU 预算、干净 Windows、第二用户隔离、长时资源、部分游戏世界和公网在线会话的旧未验项继续保留，详见[W6](W6-INTEGRATION.md)及[Release 记录](RELEASE-V0.1.0.md)。这些是完成声明的界限，不是给独立开发新增审批流程。

## 6. 上轮收尾范围

- 接收 M1–M4 已交代码，修复资源分类、依赖判定、文件归属、世界/隔离目录、下载偏好衔接和 UI 状态归属。
- 下载中心改为紧凑版本/组件选择、可发现的世界目标和受管内容；首页复用方块地形，清除面向玩家的实现细节文案。
- 左下人物采用官方 Java 26.2 物品栏鼠标曲线、正交投影及无世界名牌；放大预览保留独立观察相机。逐像素一致性仍以真实对照为准。

## 7. 当前轮与后续

**DOWNLOAD-ENGINE 本轮优化与 D7 受测主流程终验完成，产品候选 `98bf8d2`。** D1–D6 及小文件一次写入基础上，修整发布后清理、重复摘要/复制、内核锁、下载补槽、状态锁内持久化和提交后 GC。最终根 workspace 813、前端116、独立Tauri7通过；原版空缓存实装、公开FO三组交错A/B、两者进世界保存退出通过。本地512件样本P50/P95减少2.88%/5.75%，公网整体提速未证实。真实授权、公开Solder世界和长时稳定性保持未验。共享main脏树中的他人成果保留，候选未自动合入。当前接点见 §9，证据见 [VALIDATION](DOWNLOAD-ENGINE-VALIDATION.md)。

**TRANSFER-CONTROL · 2026-11-10 · leader 独立修复，产品 `3ac8e95`。** 在线整合包曾在确认弹窗中等待整个导入，忙碌状态同时禁用关闭/取消，且导入、资源安装和 Mod 更新没有接入安装 Job 的控制通道。这是本轮需要撤销的实际锁死设计；前轮图标/帧采样验收没有覆盖此入口的操作闭环。

当前下载入口提交后立即收起确认窗，以 280 ms 过渡提示任务进入右下角。游戏、整合包、社区资源和 Mod 更新共用一个任务页；按实际任务展示阶段，完成、暂停、取消与失败保留准确状态，不为每种类型另开进度页。异步结果不会关闭后来打开的新对话框。共用 Dialog 删除忙碌锁关闭接口，另检查了资源管理、本地导入、版本编辑、Mod 更新和本机删除；已开始的删除允许关闭并明确删除仍继续。

AppService 持有资源/导入传输登记，与已有安装 Job 共用暂停、继续和取消入口；退出同时取消并等待这些任务。网络/解压写入响应控制，失败后先等待所有 writer 结束，再清理导入实例并解除其选中状态，保留其他实例选择。暂停关闭 HTTP 连接并保留可校验前缀，继续通过 Range 请求恢复；获取清单信息的请求也在继续时重建，暂停不消耗失败重试次数。安装器执行及最终提交阶段不假装暂停，页面导航和退出保持可用，提交后的事实仍由已有事务决定。

相关验证：前端 111；App lib/service/resource/transfer 共 270；下载器/编排 lib 共 102；下载集成与断线暂停恢复共 29，通过。新增断线测试验证超出超时时间后从 8 KiB 继续、校验一致且仍为一次失败预算；元信息也有暂停跨超时验证。一个已有墙钟限速用例曾在并行负载下出现 868 ms / 900 ms 阈值失败，未改断言，单例及最终串行组合复跑通过。四个相关 crate 的 Clippy 全目标检查通过。

原生过程证据保存在本树 `target/transfer-control-*`：真实“卓越优化”49 文件流程验证了单页阶段、暂停，并发现旧连接在长暂停后失效的问题，随后用主动断线和 Range 夹具回归修复。最终 `3ac8e95` 原生产物 SHA-256 为 `bafdcdfe2834441d2015f6f76b796570642b301b434adc1e9322e3857869ed43`，实际进程完整性 RID 8192；新包窗口验证立即收窗、280 ms 过渡、暂停 12 秒文件不再增长、继续后恢复写入、跨页和取消、清理实例及选中状态、暂停时关闭并确认进程退出。日志 `target/transfer-control-final-ui-accepted.log`，脚本 `target/transfer-control-final-cdp.mjs`，产物登记 `target/transfer-control-final-stage.json`。本轮不把受控传输验收当作整包安装成功、进入世界或全品类兼容证明。

**LittleSkin 与客户端整合包兼容已开工。** 基线 `a885ce6`。主控候选 `0d07c52` 含本地 Modrinth/CurseForge 清单识别、桌面文件选择和拖放，以及可复现 ZIP 样本。主控用 CLI 复验最小 CurseForge 包导入和无清单包拒绝，真实 CurseForge 依赖下载、原生窗口和进世界待验。LittleSkin 主控候选 `e0aeb7f` 按旧版 Yggdrasil 外置登录接入账号、角色绑定、DPAPI 会话、启动前验证刷新和校验过的 authlib-injector。真实账号登录和联机待验。[LittleSkin 客户端官方说明](https://manual.littleskin.cn/yggdrasil/client)。Prism/MultiMC 的自定义组件和补丁单列验证。

<a id="m5-download-community"></a>
DOWNLOAD-PACK 已结束。原目标定义保留在[连续包](DOWNLOAD-PACK.md)，实际交付与未实现项以[终验记录](DOWNLOAD-PACK-ACCEPTANCE.md)为准。初始模组批量选择、自动依赖安装、社区资源统一后台任务与取消、进阶译名和持续组件覆盖留待以后排期。

**本轮 LOCAL-VERSIONS-PACK 已终验。** 主控以 PCL2 的玩家路径重构同窗导航、版本库和四栏设置，完成首次自动扫描、手动扫描与添加、三类版本和封面、真实 Mod 管理及基础导出。原版与 Fabric 进入世界，自动进入回环测试服和导出脚本完成复验。已有证据和实测边界见[终验记录](LOCAL-VERSIONS-PACK-ACCEPTANCE.md)。

**启动器界面精修由主控独立交付。** 产品提交 `963f976` 把游戏实例和版本设置接回 YLMCL 主外壳。标题右侧的版本池选择器支持悬停、点击和键盘，列表和搜索始终只作用于所选目录。共享动效覆盖页面、栏目、展开收起和常用对话框。原生设置提供全局外观与减少动态效果，常用路径支持系统浏览和直接编辑，内存与并发支持滑块和精确数值。

## 8. 后置独立路线

服务端套件按需分发，方案见 [SERVER-SUITE](SERVER-SUITE.md)。自动 Java、备份恢复、实例克隆、基础 ZIP 之外的导出与回导、第三方认证、跨平台、云同步和完整更新各自排期。

## 9. 当前调度与交付接点

**DOWNLOAD-ENGINE 当前产品 `98bf8d2`，本轮优化切片与受测主流程验收通过。** 主控在 `workspaces/ylmcl-pack-auth` / `codex/leader-pack-auth` 交付修整与最终证据；没有待运行的本轮基准或测试窗口。main仍为`a885ce6`，其未提交的其他身份协作记录不由本轮覆盖或代提交；待主树干净后按独立集成流程接收明确SHA，不推送、不Release。计划见 [PLAN](DOWNLOAD-ENGINE-PLAN.md)，当前 wire/消费接口见 [INTERFACES](DOWNLOAD-ENGINE-INTERFACES.md)，复跑方式和限制见 [VALIDATION](DOWNLOAD-ENGINE-VALIDATION.md)。

| Owner | 当前交付与状态 | 下一步边界 |
| --- | --- | --- |
| leader | 完成性能/架构修整、最终检查、三组公开实装与原版/FO世界核验；代码与证据均提交。 | 保留候选，主树干净后按明确SHA集成；长期/授权/其他公开格式不扩大宣称。 |
| ds-executor / OMP 后端 | 完成缓存锁、摘要、异步边界与热路径文本复核；leader按源码裁定并实施。 | 本轮无待执行实现。 |
| gpt-executor / OMP 前端 | 完成任务持久化、GC字段消费者和真实窗口控制范围复核。 | 本轮无待执行实现。 |
| ds-reviewer / OMP 审查 | 完成发布/GC边界、Retry-After恢复与性能结论口径复核。 | 本轮文本复核已收取；实际跑测由leader承担。 |

三位辅助角色在 OMP 按需提供文本工作，没有本候选终端执行能力；原执行树/旧会话保持现场，不能据旧 CURRENT 重派已交功能，也不能把 OMP 意见算成独立跑测。后续以真实依赖拆出能减少主控工作量的具体任务。

**D6 收口及 D7 当前结果。** 生产保留单流，分片原型只在每连接受限时获益。最终原生按钮P95 28.8 ms；原版空缓存Auto/4提交3,644件用346.575 s；FO三组基线/候选全部实装成功，总耗时中位124.315/125.933 s，未证明公网提速。原版与FO均进世界、保存、exit0，FO窗口由用户操作，主控核日志。512件本地最终20对样本P50 3,807.002→3,697.512 ms，P95 4,133.988→3,896.134 ms。详见 [当前终验](DOWNLOAD-ENGINE-VALIDATION.md#2026-11-11-性能与架构修整终验)，旧D7未验记录保留其原时间与输入。

D1 现在按 origin 独立采样与调整，元信息和文件共享请求/字节预算。D2 全部现有 FileHash 均可复用缓存，已验证文件保留，任务配方、缓存根和单记录租约支持关闭后继续。D3 由现有 Job 投影稳定任务与单次执行，前端只显示事实；完整整合包在一个任务内导入并安装。D4 最多 8 个已知工件与 sidecar/索引解析重叠，正常暂存消费同一结果，任何出口先汇合，实例提交顺序不变。

D4 历史验证：根 workspace 809 通过、3 忽略、0 失败，两个被忽略的受控基准另行运行通过；全目标 Clippy 与格式通过。前端 116 通过、native 构建通过；独立 Tauri 11 测试、全目标 Clippy、格式和原生编译通过。真实窗口完成接受后收窗、实际暂停/继续/取消、页面重载、暂停退出、重开待继续、相同任务新执行和原实例复用。D7 的计数见当前验收记录。

固定 8/16/32/64/128 各 20 次的联合预算样本支持保守配置，当前来源初值为 16；该实验同时改变网络与准备窗口，不能单独确定来源最优值；全局 Guarded/Auto 上限仍分别为 128/256。另一次预取开/关各 20 次，P50 从 481.5 ms 到 315.6 ms，P95 从 501.6 ms 到 328.0 ms，网络字节和请求数相同。原始样本已入 `fixtures/download-engine/`；这些只是受控回环结果。前序 `6150b53` 的 790 测试和 SHA-1 切片记录仍只绑定其原输入，不用于宣称 main 已获得本轮能力。

**D4 性能自检已补齐 release 证据。** 预取 P50 440.4→283.9 ms（-35.5%）；这是注入延迟重叠收益，尚不能代表完整玩家流程或 Rust 语言倍率。固定全局/准备窗口后，仅来源 16/128 的 P50 为 1072.5/1121.3 ms，P95 未改善，来源最优值不作完成声明。已定位非 SHA-1 热缓存重复哈希、多遍复制/校验、同步点与锁内阻塞落盘等性能工作；生产实现保持 `8611b64`，本轮只交诊断与文档。详见 [性能自检](DOWNLOAD-ENGINE-VALIDATION.md#d4-性能自检2026-11-10)。

**D5 链接保存**已在桌面下载任务页和 CLI 接通，保存与安装分开。已验证回环 HTTP、临时地址不落盘、可信缓存复用、已有文件不覆盖和实际窗口操作；D7 另验证了公网 Modrinth 具体版本页保存。真实授权和完整线上整合包仍未验。OMP 以原后端、前端、审查并行按需工作，同时活跃会话上限 8 个，历史会话不计。详见 [D5 验证](DOWNLOAD-ENGINE-VALIDATION.md#d5-通用链接22ec1e7)。

**D6 首段**在 `238a8a5` 接入非 SHA-1 热缓存单遍检查，`9e9ae24` 收拢最终发布同步。暂存 A/B 中流式复制与校验并行的 16 MiB P50 为 40.88 ms，现行路径 30.00 ms，保留系统复制后校验。四个受影响 crate 589 通过、5 忽略，定向 Clippy 和格式通过。详见 [D6 验证](DOWNLOAD-ENGINE-VALIDATION.md#d6-热缓存与暂存-io)。

**下载页衔接**从 `9ceae55` 完成状态刷新与日志隔离，`3b229db` 增加阶段展开，`dd0c7c5` 增加处理中的旋转图标与完成勾选过渡。当前候选复用整合包导入与游戏安装的任务卡片，交接期间显示正在准备安装。下载状态订阅隔离到任务卡和浮标，技术日志折叠时只保留有界尾部，打开后按批刷新。真实进度更快取样，速率以约一秒的墙钟间隔计算。进度条只在实测位置之间过渡。阶段增多时使用 220 ms 展开，处理中图标持续旋转，完成时淡出并画出勾选。减少动态效果设置下即时更新，离开下载页后旋转暂停。原生对照中，旧版导入交接有 8 个空白采样帧并替换卡片，当前候选空白帧为 0 且保留原卡。实际圈圈旋转、完成时淡出和勾选笔画过渡、阶段展开、日志展开、减少动态效果和取消均通过。两次采样均未观察到超过 34 ms 的帧间隔，不能据此宣称通用帧率改善。证据 `target/download-motion-baseline.log` 和 `target/download-motion-icons-final.log`。

**下载阶段清单**在 `9ad3c74` 接通实际文件分组和阶段进度。Rust 从本轮安装清单计算本体、库、索引、资源等各组总量，区分校验后复用和实际处理，按组保留完成量与在途数。导入步骤从原生事件生成，转入同一实例的安装任务后保留已完成的导入记录。下载页并列显示已完成、处理中、待处理与未完成的行，有总量时显示各行计数和百分比。当前文件名和技术日志在阶段清单下按需展开。原生验收同时观察到资源索引 1/1 已完成、运行库 3/57 和游戏资源 27/3598 正在处理、提交安装待处理。验收在安装进行中取消，未进入游戏，记录见 `target/download-stages-cdp.log`。

**玩家等待状态与下载任务**由主控在 `cfdf1b8` 上实施，候选 `7a08ec1`。游戏安装继续使用现有 AppService 任务。下载页与跨页浮标共用该任务的快照，展示实例、当前阶段、已处理和剩余文件、处理中的文件类别及示例。实时速率取响应体实际字节的墙钟差值。任务完成仍以提交结果为准，技术事件保留在折叠区。导入本地或在线整合包时，原生通道发送清单、依赖、压缩包传输、解压和包内文件计数。手动导入与在线下载的确认窗口同步显示阶段。单个社区资源及 Mod 更新显示文件和操作摘要。游戏启动按钮旁补充身份、Java、版本文件准备提示。

ds-executor 的《全球〈我的世界〉启动器玩家体验痛点调查报告》和 gpt-executor 的 `062f713` 研究都优先处理等待语义、失败恢复和账号摩擦。对照现有实现，首屏直接启动、可切换身份、按根目录分组的实例库、整合包导入与文件级校验已有基础。候选将真实下载状态移到玩家可见位置。后续优先补齐登录和启动的阶段级诊断、可执行的失败恢复提示、世界备份与回滚，以及主机级并发。公开社区求助、投票及 issue 用于识别问题类型，发生率需要独立的用户任务测试。

本轮下载可视化覆盖游戏安装和整合包导入的真实阶段。原生 WebView 验收使用延迟的 FTB 文件服务和真实游戏文件下载，核对跨页返回、计数、速率、当前文件及取消后移除浮标，使用 990×710 与桌面默认窗口检查布局。手动导入窗口也验证了实时步骤和转入安装，证据 `target/task-visibility-cdp-7a08ec1.log`。前端 111、App 201、Contract 86、Download 33 和资源安装集成 25 项通过。单个资源安装与更新目前提供操作摘要，细粒度传输、统一取消与历史列表仍待接入。等待阶段只展示后端已知的进度，跨阶段 ETA 仍待测量。

完整客户端导入候选 `16b0581`。`f12c4b4` 增加独立完整客户端 ZIP：从根目录、`.minecraft` 或外层包装目录定位版本图，保留所选实例的父版本、实际游戏/加载器信息和既有可写目录。共享根目录、`versions/<版本>`、`versions/<版本>/game` 均沿用实际布局；多个独立版本或多个游戏根目录明确拒绝。补全不重新生成原版或加载器配置。扁平版本保留下载元数据而仅附带父 JAR 时，不强求不存在的父 JSON。`16b0581` 保留原始 JAR 路径，并在固定外部客户端上拒绝直接替换加载器，避免覆盖组件意图后仍启动旧配置。

`f5836fd` 补齐 MCBBS 清单中的 SHA-1 文件校验、`fileApi/overrides/<路径>` 初次下载与 CurseForge 必需引用；沿用官方批量查询、分发限制和共享下载器。没有远程引用时不要求 CurseForge key。本轮安装固定为包内清单快照，不查询更新清单或实施后续自动更新；额外启动库/参数仍未接。公开远程 MCBBS 包实装尚未验证，当前证据为本地正负样本、解析计划和复用下载链。

`f3a7ba0` 修正 Prism / MultiMC 包启用外部启动命令却被忽略的问题。依赖 packwiz 引导器、包装器或退出后命令的包现在在建实例前说明尚未适配；关闭的命令不会阻止标准包导入。

覆盖按**实际清单格式与运行行为**统计。到 `bc981d3`，本地入口识别十个格式族。已有 Modrinth、CurseForge、Prism / MultiMC、HMCL、MCBBS、完整客户端 ZIP。新增 packwiz 原生 ZIP、FTB 版本 JSON、Technic Solder build JSON、ATLauncher 现代 Configs.json。最后三类从保存的版本清单进入，共用校验和安装管线。拖放 ZIP、MRPACK 或版本 JSON 直接导入并进入安装。成功时显示任务，格式错误或导入失败时提示原因。

`fd52842` 将 SHA-1、SHA-256、SHA-512、MD5 和 CurseForge Murmur2 校验接入共享下载器。`b11ede2` 接通 packwiz 索引和客户端文件，默认未选的可选 Mod 作为禁用项导入。`d011da6` 保留 FTB 客户端路径和建议内存。`73e0693` 下载并校验 Solder 的有序组件 ZIP。`bc981d3` 接入 ATLauncher 现代清单的直接/官方 CDN 文件及 Configs.zip。

在线实装已完成 Forge 1.12.2-14.23.5.2860 的 spec 0 流程，以及 Tekkit 2 1.2.6 的 157 个组件与同版 Forge 后续安装。证据 `target/forge1122-install.log`、`target/tekkit2-limited-import.json`、`target/tekkit2-limited-install.log`。两例未进入游戏。ATLauncher All The Fabric 5 v5.11.0 已从真实 CDN 导入 153 个客户端文件和一个配置 ZIP。首轮补装停在资源下载尾部，重试以实际固定 8 并发复用缓存，提交 3,650 个文件（3,598 个资产对象）。Java 17 的 Fabric 日志记录加载 380 个 Mod 条目（含内嵌模块），实际客户端窗口响应，正常关闭退出码 0，未进入世界。证据 `target/atl-real-import.json`、`target/atl-real-install-official.log`、`target/atl-native-window.log`、`target/atl-real-launch-official.log`。FTB、packwiz 和 Solder 有受控下载及解析验证。公开 FTB 样本只验证清单，本轮未拉取完整包。

仍缺按链接或目录安装上述专有来源、packwiz 远程引导与安装时可选项选择、FTB Legacy XML、Technic Platform 专有访问、ATLauncher 旧式自定义入口与运行库、旧 Forge install/versionInfo 安装器，以及外部脚本型整合包。LittleSkin 成功登录、续期和联机仍需真实账号。分发受限的 CurseForge 文件继续遵守官方接口返回。按识别、下载、安装和运行分别记录证据。

下载源码对照和实装性能观察见[下载引擎审查](DOWNLOAD-ENGINE-REVIEW.md)。`dbe5372` 修正跨镜像重试计数和实际网络字节。`478de28` 修正 CLI 安装显式下载选项的优先级。按墙钟测量、主机并发、磁盘批量写及大文件分片待基准验证。

候选 `a8b6727` 原生 locked 构建通过。原生 WebView 接收拖放事件后，合法 ZIP 关闭已打开的导入对话框、切到下载任务并显示任务编号，无清单 ZIP 显示错误。此验证注入 Tauri 事件，尚未操作资源管理器的物理拖放。证据 `target/native-drop-cdp.log`、`target/pack-auth-native-a8b6727.log`。

前序验证：`f3a7ba0` 的 App library 196/196，`16b0581` 的完整客户端流程 2/2 和 local_version_target 10/10、CLI/App Clippy `-D warnings` 通过；Core 全部 58/58。`16b0581` 的 TypeScript / Vite 与原生 locked release 构建成功，使用已有短 target 规避宿主长路径构建问题，证据 `target/client-zip-native-build-final.log`。完整客户端的流程测试使用受控子进程验证实际启动工作目录，不冒充 Minecraft 进世界。真实世界证据仍为下述 Forge 与 GTNH；LittleSkin 成功登录/续期/联机待用户现场输入账号。

候选 `43cba59` 接通 Prism 自包含组件包的本地 JAR、基础库替换和原版客户端 SHA-1 比对。官方 GTNH 2.9.0 Java 17–26 ZIP（747,848,389 字节）已在 Windows x64 用 Java 17 实测导入、安装、加载 323 个模组、创建世界、重开同一存档并保存退出，第二次退出码 0。首跑在进入世界后触及测试时限。替换配置当前取清单最低 Java 主版本，其他 Java 主版本未实测。锁定原生构建通过。

候选 `866486f` 接入 Prism 组件清单引用的可叠加本地补丁。按补丁顺序保留启动入口、JVM 参数、Tweaker 和有 HTTPS 下载地址及 SHA-1 的附加库，安装时应用到版本图并写入实例版本文件。GTNH 的本地 JAR、基础库替换及其他自定义字段仍待适配。CLI 与 Tauri locked 编译通过，按用户安排暂缓逐包实装。

候选 `43f6f6f` 将客户端整合包改为从磁盘按需读取清单、流式哈希和解压所选游戏目录。支持 ZIP64，移除原 512 MiB 压缩包上限，保留 16 GiB 的目标目录解压预算。CLI、Tauri locked 编译和 10 个现有导入回归通过。真实大包运行按用户安排留到实际使用。

早期盘点曾混合列出 10 个品牌/通路，用于查漏，不作为兼容率分母。独立完整客户端、Prism 自定义组件与 MCBBS 远程引用的后续接入和证据见本节顶部；ATLauncher 标准导出与其自有目录应分别判断。

候选 `15089ef` 已接入标准 HMCL 导出包与 MCBBS 1/2 完整本地包。复用本地导入入口和原版、Fabric、Forge、NeoForge 安装链。优先识别 MCBBS 专用清单，兼容使用 `manifest.json` 且声明 `addons` 的包。在线更新、自定义组件或启动库、待下载的 MCBBS CurseForge 引用仍待适配。按用户安排本次仅做 locked 编译及格式检查。

用户要求继续扩格式，暂缓 LittleSkin 真实登录联机和逐包人工验收，实际使用有问题再修。候选 `1d99d19` 接入标准 Prism / MultiMC ZIP，复用本地导入和安装。支持原版、Fabric、Forge、NeoForge 的标准组件；自定义补丁和未知组件明确提示。沿用现有 512 MiB 容器限制。GTNH 等自定义组件和较大的包留给后续。

主控复验产品候选 `ac73dd5`。最小 CurseForge ZIP 已通过真实 Minecraft 1.20.1／Forge 47.4.0 安装、创建并进入单人世界、保存退出（退出码 0）。该样本无远程 Mod 引用，公开包依赖仍待验。实测发现的 Forge 父 JAR 模块冲突已修复。账号卡片另通过 Edge IPC 的拒绝、清空密码、多角色绑定与刷新列表验证，LittleSkin 真实账号与联机仍待现场。

原生账号管理候选 `dc858f3` 将当前实例离线身份、微软和 LittleSkin 放在同一头像卡片列表。点击头像或名称切换默认启动身份，独立垃圾桶确认移除指定在线账号。头像复用本地外观缓存及内置默认皮肤。浏览器 IPC 测试覆盖切换、删除、键盘和窄窗口。

本地整合包前端接线 `bed6524`、后端样本 `bc57657` 已由主控接入候选 `0d07c52`。LittleSkin 组合候选 `cce585f` 已接收 Tauri 命令 `6041420` 和前端 `7e08181`。审查完成构建并观察到原生登录入口，账号流程未提交。主控在 `83a9fb8` 更新在线账号提示的断言，`local_version_target` 10/10 通过。全仓审查仍有 20 项宿主文件操作错误待复验，真实 LittleSkin 登录、续期与联机待现场验证。主控候选在 `workspaces/ylmcl-pack-auth` 的 `codex/leader-pack-auth` 分支。

主控完成本包终验，当前接收点为产品提交 `2635c6d` 与[终验记录](LOCAL-VERSIONS-PACK-ACCEPTANCE.md)。下表保留开工时的 owner 和接点。

| Owner | 原任务工作树和分支 | 原交付边界 |
|---|---|---|
| leader | `workspaces/ylmcl-leader-local-versions` · `codex/leader-local-versions` | 已定身份、目录、能力及启动语义。负责外部版本原地接入、共享目录补全和删除、设置生效、启动脚本与 Mod 更新替换。交可消费的目标解析与启动 SHA，最后在专用集成树终验。 |
| ds-executor | `workspaces/ylmcl-ds-local-versions` · `codex/ds-local-versions` | 先交 Rust 契约、CLI 接口和可运行的扫描/添加用例。继续设置持久化、真实 Mod、更新查询、ZIP。实际目标写入依赖 leader 的目录解析，独立模块先做。 |
| gpt-executor | `workspaces/ylmcl-gpt-local-versions` · `codex/gpt-local-versions` | 先做版本池、选择列表及四栏结构。通过已交契约 SHA 接 Tauri 和原生调用，继续 Mod 与导出交互。 |
| ds-reviewer | `workspaces/ylmcl-review-local-versions` · `codex/review-local-versions` | 先准备双根、损坏版本、共享与隔离样本，并测 SSD 首屏和前台基线。按提交组装候选、debug、定位和回归，集中交候选 SHA 与证据。 |

三棵执行树从开工提交 `adb54d4a82050811f61409a2832e49eccb2ebdd3` 建立。开工首发时，前端会话已接收并在新树认领，后端与审查的任务已进入各自共享队列，待目标会话取信。后续开工与交付以本轮工作树 CURRENT 及明确提交为准。

开工按[任务分解](LOCAL-VERSIONS-PACK.md#dispatch)和[本包 Git 委托](../agents/GIT.md#local-versions-delegation)接入。首个契约、实际玩家流程、整包证据是三方自检点。旧树沿[工作区定期清理](GIT-WORKFLOW.md#工作区定期清理)处理。

## 10. 验证与维护

统一入口[DEVELOPMENT](DEVELOPMENT.md)；根 workspace、前端、独立 Tauri 与真实业务分别检查，使用锁文件。只为实际用户路径和外部边界保留验证；删除不可达分支，不用通用兜底替代。检查结果、未验与修补来源绑定到终验提交。

## 11. 按需历史

[历史索引](archive/README.md)与[旧路线归档](archive/context-2026-11-05/README.md)供追溯。LOG 是简短索引，CURRENT 是该身份在该树的交接。真实 main、候选代码及绑定证据决定实际状态。
