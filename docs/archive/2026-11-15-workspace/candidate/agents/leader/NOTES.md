# leader 近期表达

历史原文已[归档](../../docs/archive/journals/2026-11-05-w6-leader-NOTES.md)。当前任务先看 [ROADMAP](../../docs/ROADMAP.md#9-当前调度与交付接点) 与本地CURRENT；归档结论绑定当时SHA。新表达从此向下追加，不回填过去状态。


## W-132 · 2026-11-05 19:31 · 接手资料分类归档与连续性收口

- 表达类型：整理、验证。
- 主题与状态：context-cleanup；done。
- 内容：旧M1快照与W6候选易混淆，已在唯一ROADMAP区分；36来源/33正文、源提交/路径/双哈希保留；三份按序去重。
- 工程影响：减少默认阅读和相互索引；权限、状态所有权及历史证据不因归档丢失。
- 依据：node scripts/check.mjs --scope repository exit0；manifest源哈希与Git核对；三份非空行有序包含。首次PSModulePath问题在本次进程补路径后通过。
- 工作范围：AGENTS.md、README.md、CONTRIBUTING.md、WORKSPACE-NOTICE.md、docs/、agents/PROJECT.json、agents/README.md、agents/START-HERE.md、agents/PROTOCOL.md、agents/GIT.md、agents/LOG.md、agents/leader/、agents/ds-executor/NOTES.md、agents/ds-reviewer/NOTES.md、agents/gpt-executor/NOTES.md、agents/gpt-executor/FRONTEND.md、agents/gpt-executor/M1-1.md、agents/ds-reviewer/M1-QA-2026-10-30-R23.md、agents/server-designer/、agents/contract-executor/、agents/coord.mjs、agents/coord.test.mjs、scripts/check.mjs、scripts/check-context.mjs、frontend/README.md、frontend/NATIVE-RUNBOOK.md、scripts/check-context.test.mjs。
- 后续计划：接收本资料提交；后续只按ROADMAP §9补候选验收，不重派已交实现。
- 未决或分歧：W6重开设置展示、非法输入和公网业务仍未验，未纳入main产品；三份其他身份CURRENT快照不提交。


## W-133 · 2026-11-05 20:07 · 按玩家任务重排下载中心与组件适配计划

- 表达类型：需求核对、规划、验证。
- 主题与状态：player-download-flow-plan；done。
- 内容：原生创建后另装、loader版本手填；资源分类多为preview，缺真实目标/依赖/内容管理。示例组件不能构成支持白名单。
- 工程影响：玩家获取与已安装管理分清，目录/适配/执行分层；复用既有app/下载/事务，避免重复入口与假支持。
- 依据：PLAYER-FLOWS含源码定位、SkillHub/GitHub技能来源和SHA256；M5依赖/边界；repository exit0。
- 工作范围：docs/ROADMAP.md、docs/M5-DOWNLOAD-COMMUNITY-PLAN.md、docs/PLAYER-FLOWS.md、agents/PROJECT.json、agents/README.md、agents/LOG.md、agents/leader/。
- 后续计划：leader以0889b6d和main规划组成共同SHA，再启动后端2A与前端导航，冻结后逐包联调。
- 未决或分歧：本轮未实现新功能/运行窗口；W6原有未验保留，未来全组件覆盖须逐项交付；其他三份CURRENT不提交。


## W-134 · 2026-11-05 20:23 · 固定M5共同输入

- 表达类型：修改、验证。
- 主题与状态：m5-center-dispatch；done。
- 内容：共同输入生产与0889b6d一致，状态/资料冲突采用最新main并保留来源。
- 工程影响：统一两端输入，避免旧main/来源树各自推演接口。
- 依据：7735a0d；git diff产品exit0；check-context、coord check。
- 工作范围：crates/、fixtures/、frontend/、docs/、AGENTS.md、.gitignore、WORKSPACE-NOTICE.md、agents/、scripts/。
- 后续计划：创建两执行树，main公布确切SHA及边界。
- 未决或分歧：W6设置重开与公网观察未验；执行者未认领；生产未进main。


## W-135 · 2026-11-05 20:25 · 发布M5两端并行启动接点

- 表达类型：修改、验证。
- 主题与状态：m5-dispatch-notice；done。
- 内容：树已plan/bootstrap，执行者未认领；前端导航可与后端2A并行，真实消费等冻结SHA。
- 工程影响：避免不同基线和重叠scope，明确可立即做与需等待的工作。
- 依据：4a44d9f；两个worktree HEAD与bootstrap记录；ROADMAP §9。
- 工作范围：docs/ROADMAP.md、agents/LOG.md、agents/leader/。
- 后续计划：两执行者本人认领开工；后端交小SHA，leader接入后通知前端消费。
- 未决或分歧：W6未验保留；未推送发布；其他身份CURRENT快照不提交。


## W-137 · 2026-11-05 20:58 · M5两端首批静态验收

- 表达类型：修改、验证。
- 主题与状态：m5-first-acceptance；done。
- 内容：P1原生创建入口移除且新流程disabled；P2冲突预览可提交。
- 工程影响：保护既有功能和冲突提交边界。
- 依据：M5-FIRST-REVIEW.md所列文件/行为。
- 工作范围：docs/M5-FIRST-REVIEW.md、docs/ROADMAP.md、agents/LOG.md、agents/leader/。
- 后续计划：两端先修上述问题，leader再组合接收。
- 未决或分歧：等待两追加SHA及定向复核，窗口与真实获取未验。


## W-139 · 2026-11-06 12:35 · 接收M5-2A修补与导航组合

- 表达类型：修改、验证。
- 主题与状态：m5-2a-joint-acceptance；done。
- 内容：冲突提交和native创建回归均关闭；原样本preview保留为负例，真实获取尚未实现。
- 工程影响：冻结接点并保持旧能力，资源/任务/序列化未另建权威。
- 依据：M5-2A-ACCEPTANCE；485c5c0与target/joint-*日志。
- 工作范围：crates/、frontend/、fixtures/、docs/、agents/、scripts/、AGENTS.md、WORKSPACE-NOTICE.md、.gitignore。
- 后续计划：从本候选建2B-1与2A消费独立树，主线公布SHA及顺序。
- 未决或分歧：真实窗口/公网/游戏未验；来源dirty不代交，生产未进main。


## W-140 · 2026-11-06 12:39 · 发布2B-1与2A消费并行调度

- 表达类型：修改、验证。
- 主题与状态：m5-2b-dispatch；done。
- 内容：两旧阻塞已关闭；2A仅形状/样本与导航，一次安装和真实来源仍需实现。
- 工程影响：固定输入与唯一owner，避免同文件重叠或空猜新命令。
- 依据：M5-2A-ACCEPTANCE；ROADMAP §9；三树plan/bootstrap与共同HEAD。
- 工作范围：docs/M5-2A-ACCEPTANCE.md、docs/ROADMAP.md、docs/M5-DOWNLOAD-COMMUNITY-PLAN.md、agents/LOG.md、agents/leader/、agents/PROJECT.json。
- 后续计划：转发两执行卡和质量辅助；leader先接后端签名再通知前端接线。
- 未决或分歧：未代认领或声称接收开工；产品未进main，真实窗口/网络/游戏未验。


## W-143 · 2026-11-06 14:09 · 目录消费组合核查与连续大包授权

- 表达类型：修改、验证。
- 主题与状态：download-pack-accept-and-dispatch；done。
- 内容：前端新catalog reason未消费导致组合98/3；目录Supported与契约定义冲突，镜像负答提前终止回退。
- 工程影响：保留质量与安全门，移除不必要主控接口小门禁，扩大一次授权任务。
- 依据：M5-2B1-ACCEPTANCE、DOWNLOAD-PACK、H048；target/pack-*与只读probe。
- 工作范围：AGENTS.md、agents/、docs/、crates/、frontend/、fixtures/、scripts/、.gitignore、WORKSPACE-NOTICE.md。
- 后续计划：准备稳定三树，M0绿灯后自动连做M1-M4；不再逐步等待leader调度。
- 未决或分歧：M0三项需两owner/质量包内闭合，native接线与真实业务未验，生产未进main。


## W-144 · 2026-11-06 14:18 · 发布连续包及leader前置接口决策

- 表达类型：修改、验证。
- 主题与状态：download-pack-notice；done。
- 内容：主控必须先统一接口语义/owner/消费矩阵；减少逐小SHA批准不转移设计责任。
- 工程影响：主控把控架构方向，包内少量关键沟通及自主衔接，避免最后才发现各做一套。
- 依据：DOWNLOAD-INTERFACES、DOWNLOAD-PACK、M5-2B1-ACCEPTANCE、ROADMAP §9；8b13d1ad。
- 工作范围：AGENTS.md、agents/GIT.md、agents/PROTOCOL.md、agents/PROJECT.json、agents/README.md、agents/LOG.md、agents/leader/、docs/DOWNLOAD-PACK.md、docs/M5-2B1-ACCEPTANCE.md、docs/ROADMAP.md、docs/M5-DOWNLOAD-COMMUNITY-PLAN.md、docs/DOWNLOAD-INTERFACES.md。
- 后续计划：两端直接接明确接口SHA，质量M0绿灯后连续推进；关键语义/兼容变化由leader及时裁定。
- 未决或分歧：组合前端98/3与目录语义/回退仍待原owner按前置决策闭合；未合产品、未推送发布。


## W-145 · 2026-11-06 14:49 · 裁定Fabric空映射语义并同步外部协作入口

- 表达类型：修改、验证。
- 主题与状态：m0-fabric-source-boundary；in_progress。
- 内容：官方0.0.0为非混淆no-op；旧等值校验不适用于全部版本。原路径故障只有环境对照，无首异常根因。
- 工程影响：保持来源adapter内聚与真实游戏身份校验，不在React散布版本特判。
- 依据：FabricMC/fabric-meta@14c83c0 Reference/VersionDatabase/ProfileHandler/EndpointsV2；前端9129689报告；本树repository分项检查。
- 工作范围：docs/DOWNLOAD-INTERFACES.md、docs/ROADMAP.md、agents/LOG.md、agents/leader/。
- 后续计划：文档入main；后端唯一修复，前端严格消费，质量按精确SHA复核。
- 未决或分歧：后端Fabric来源/安装修复及质量组合待交付；新增裁定尚无后端/质量回执。


## W-146 · 2026-11-06 17:21 · 拒绝Fabric无发行误判并登记后续候选边界

- 表达类型：修改、验证。
- 主题与状态：m0-fabric-source-boundary；in_progress。
- 内容：918e808把合法no-op判无发行且可掩盖混合错配；错误测试不能证明正确。质量交接仍旧；M1幂等窗口仅报告待验。
- 工程影响：来源事实与安装能力分离，避免用错误分类越过接口和阶段门。
- 依据：918e808 catalog.rs:296-324及新增测试；ca7b9ac官方语义；实际两端/质量HEAD与CURRENT。
- 工作范围：docs/ROADMAP.md、agents/LOG.md、agents/leader/。
- 后续计划：后端先读main裁定并新提交；质量组装已有明确M0输入后复核修补；前端不做规则补偿。
- 未决或分歧：后端新修补与接收回执、质量M0组合绿灯待到位；M1/M2不算完成。


## W-147 · 2026-11-06 18:48 · 接收M0并按greenfield删除冗余迁移和串行门

- 表达类型：修改、验证。
- 主题与状态：greenfield-simplify；in_progress。
- 内容：自有旧格式适配、目录安装级预验证、官方成功后全镜像探测及全员阶段等待没有当前需求支撑；保留实际外部/磁盘/任务边界。
- 工程影响：统一当前格式与运行账本，减少无用网络等待；验收管接收，独立实现不串行等审批。
- 依据：输入6b5553/6d397ed；本树target/greenfield检查；临时消息跨真实worktree测试及前端实际回信。
- 工作范围：AGENTS.md、agents/、docs/、scripts/check.mjs、crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/instance_service.rs、crates/ylmcl-app/src/runtime.rs、crates/ylmcl-contract/src/instances.rs、crates/、frontend/、fixtures/、Cargo.toml、Cargo.lock。
- 后续计划：前后端直接M1联调，质量并行验行为；用临时消息直交，按真实依赖推进M2–M4。
- 未决或分歧：M1/M2仍为后端候选；新组合窗口/实际安装/世界未验。外部应用不会被文件工具自动唤醒。


## W-148 · 2026-11-06 19:47 · 主控低频介入与长包团队自治

- 表达类型：修改、验证。
- 主题与状态：low-frequency-leadership；in_progress。
- 内容：旧关键分歧直达和广播抄送会产生不必要主控调用，改为三方先协调、未决冲突经人类召回。
- 工程影响：取消例行主控通信与逐节点确认，保留前置架构和最终接收。
- 依据：用户H051；comm linked-worktree广播路由测试；现有M1消息已转质量。
- 工作范围：AGENTS.md、agents/、docs/ROADMAP.md、docs/DOWNLOAD-PACK.md、docs/DOWNLOAD-INTERFACES.md。
- 后续计划：两执行者和质量自行推进M1–M4，主控仅整包终验或人类召回。
- 未决或分歧：M1交付由质量自行核对，整包最终验收待后续准备。


## W-149 · 2026-11-07 12:47 · DOWNLOAD-PACK 终验、架构修补与 UI 精修

- 表达类型：审查、修改、验证。
- 主题与状态：download-pack-final-acceptance-ui；done。
- 内容：修复资源分类、依赖及隔离目录错配；收据区分世界，统一下载设置和接口；精修 UI 与物品栏人物。
- 工程影响：延用 core/AppService/contract 现有所有权，去掉冗余分支和跨层重复规则。
- 依据：714a80f8a68ba07737ca3361e83e1923fbe43b93；验证与限制见终验记录及 leader CURRENT。
- 工作范围：crates/、frontend/、fixtures/、docs/、agents/leader/、agents/LOG.md、agents/PROJECT.json、Cargo.toml、Cargo.lock。
- 后续计划：本轮结束，无后续调度。
- 未决或分歧：未实现能力、组合世界和逐像素对照见 docs/DOWNLOAD-PACK-ACCEPTANCE.md。


## W-150 · 2026-11-07 14:01 · 下载中心发现与下载确认

- 表达类型：修改、验证。
- 主题与状态：download-center-discovery；done。
- 内容：旧文件列表请求超过分页上限；资源浏览从实例选择中解耦。
- 工程影响：复用同一资源 AppService、收据和安装任务；新增信息只随现有契约传输。
- 依据：56cb0b9a64b671f7b22a70dc433071811260bfb3；target/acceptance/download-center-*。
- 工作范围：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、docs/、agents/leader/、agents/LOG.md。
- 后续计划：本轮收尾，无新调度。
- 未决或分歧：完整译名与其他来源未接；原生窗口和进入游戏未验。


## W-151 · 2026-11-07 15:21 · CurseForge 来源与资源下载确认

- 表达类型：修改、验证。
- 主题与状态：curseforge-download-center；done。
- 内容：分类查询的 CDN 缓存会误判凭据；已改用只读批量验证。作者限制保持可见。
- 工程影响：两个来源共用 AppService、下载校验与实例管理；仅整合包把名称作为新实例名。
- 依据：93a4708；共享主树 target/curseforge-validation/ 的凭据、原生截图、光影收据和整合包安装结果。
- 工作范围：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、docs/、agents/leader/、agents/LOG.md。
- 后续计划：无新调度。
- 未决或分歧：未进入游戏世界；本地通用 ZIP 导入不在本轮。


## W-152 · 2026-11-07 16:29 · 工作区磁盘清理与定期退休规则

- 表达类型：修改、验证。
- 主题与状态：workspace-disk-hygiene；done。
- 内容：初始根 target 约 67 GiB、旧工作树约 42 GiB，最大项 target/debug 约 42 GiB；自定义 target/tauri-check 与 tauri-next 额外占约 4.5 GiB，已加入通用 Cargo 标记识别；旧独立仓库没有远端，保留历史和报告，仅清构建物与一次性探针。
- 工程影响：只改 Git/协作规则与检查入口，不改产品代码、fixtures、锁文件或 golden。
- 依据：6d52bc6 repository：28 项 Node + 3 项 Windows 检查通过；b6941e1 自定义 Cargo 回归和真实仓库审计通过，最终 apply 0 错误；target/workspace-hygiene-final.json；df 164→243 GiB。
- 工作范围：scripts/、docs/GIT-WORKFLOW.md、docs/ROADMAP.md、agents/GIT.md、AGENTS.md、agents/leader/、agents/LOG.md。
- 后续计划：后续切片按新规则收尾；每周和新包开工前审计。
- 未决或分歧：29 棵含未提交历史记录的旧 linked 树和未合并分支保留；根树约 24 GiB 测试实例/世界及有效证据保留。未推送、未发布、未 GC。


## W-153 · 2026-11-07 18:26 · 本机版本库与版本设置开工调度

- 表达类型：计划、调度、验证。
- 主题与状态：LOCAL-VERSIONS-PACK-DISPATCH；done。
- 内容：主线实例与受管 Mod 列表需要接入真实磁盘内容。前端已接收并认领，后端和审查的开工任务已投递共享队列。
- 工程影响：按唯一 owner 区分产品文件、前端接线和质量候选，三方接明确 SHA，leader 最终接收。
- 依据：计划及执行树基线 adb54d4a82050811f61409a2832e49eccb2ebdd3。文档检查通过，28 项 Node 测试和 3 项 PowerShell 7 暂存测试通过。
- 工作范围：docs/LOCAL-VERSIONS-PACK.md、docs/ROADMAP.md、agents/GIT.md、agents/PROJECT.json、agents/README.md、agents/leader/、agents/LOG.md。
- 后续计划：leader 开始 LV-L1，后端交首批 Rust 契约，前端并行做页面，审查准备样本与 SSD 基线。
- 未决或分歧：后端、审查待取信。实现、原生业务和 SSD 数据待候选交付。


## W-154 · 2026-11-08 19:41 · 本机版本包重构及实际终验

- 表达类型：修改、验证。
- 主题与状态：LOCAL-VERSIONS-PACK-FINAL-REFIT；done。
- 内容：PCL 展平整合包可引用缺版本 JSON 的独立 JAR。Windows 实际运行验证了窗口标题、原版和 Fabric 启动、脚本、自动进服、ZIP 与取消扫描。
- 工程影响：继续复用 AppService、版本图、现有启动及下载机制，实例设置按单版本生效。
- 依据：docs/LOCAL-VERSIONS-PACK-ACCEPTANCE.md；产品 2635c6d；主树 target/leader-local-versions-refit。
- 工作范围：crates/、frontend/、docs/LOCAL-VERSIONS-PACK.md、docs/LOCAL-VERSIONS-PACK-ACCEPTANCE.md、docs/ROADMAP.md、docs/INTERFACES.md、agents/leader/、agents/LOG.md、target/leader-local-versions-refit/。
- 后续计划：本地 main 快进后保留验收证据，退休主控临时树。
- 未决或分歧：ZGC 与内存调优、进阶导出在后置范围。Forge/NeoForge 真世界、正版公网和 SSD 冷缓存与读延迟仍无本轮证据。


## W-155 · 2026-11-08 20:49 · 启动器主外壳与单版本池精修

- 表达类型：修改、验证。
- 主题与状态：LAUNCHER-UI-POLISH；done。
- 内容：在真实 WebView2 验证了单池切换和菜单两个方向的中间高度。
- 工程影响：统一共享外观和操作，Rust 外壳只负责本地文件选择。
- 依据：产品 963f976；主树 target/launcher-ui-polish/；ROADMAP §7。
- 工作范围：frontend/、docs/ROADMAP.md、agents/leader/、agents/LOG.md、target/launcher-ui-polish/。
- 后续计划：快进本地 main，保留原生构建与视觉证据。
- 未决或分歧：Windows 系统 .mrpack 对话框已实际打开并核对过滤，文件回填的证据来自 IPC 回归。


## W-156 · 2026-11-08 21:33 · 本地整合包统一导入 Rust 首切片

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：无必需远程依赖的 CurseForge 包可直接导入
- 工程影响：CLI 与 Tauri 共用入口，wire 不变
- 依据：app 185/185，ZIP 3/3
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：接收前端与样本回归，推进设备码授权
- 未决或分歧：桌面接线、真实下载安装与进世界，LittleSkin 与其他格式


## W-157 · 2026-11-08 21:54 · 主控复验本地整合包组合候选

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：最小包识别并落盘；普通 ZIP 被拒绝且不建实例
- 工程影响：主树有执行者未提交记录，独立树保存成果
- 依据：前端 111/111，preview/Tauri locked 构建通过，CLI 正负样本
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/。
- 后续计划：主控实现设备授权与启动；另补格式
- 未决或分歧：原生交互、在线依赖、进世界和 LittleSkin


## W-158 · 2026-11-08 22:52 · LittleSkin 核心候选接通认证与启动

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：沿旧版外置认证；authlib-injector 1.2.8 官方制品校验一致
- 工程影响：沿用共用账号列表与启动入口
- 依据：AppService 186/186，auth_flow 20/20，官方制品校验
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock。
- 后续计划：接前端和后端明确 SHA 后复验
- 未决或分歧：真实账号、续期、联机；本地包实际安装进世界


## W-159 · 2026-11-08 23:10 · LittleSkin 原生接线组合复验

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：Tauri release check 与原生前端构建通过
- 工程影响：已交审查组合验证
- 依据：111/111 前端，Tauri locked check，原生前端构建
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock。
- 后续计划：按候选 SHA 做现场复验
- 未决或分歧：真实账号、续期、联机皮肤；整合包安装进世界


## W-160 · 2026-11-08 23:41 · 同步在线账号提示的启动断言

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：受影响测试目标 10/10
- 工程影响：产品行为无变更
- 依据：local_version_target 10/10，fmt 通过
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs。
- 后续计划：继续按路线图做业务验证
- 未决或分歧：真实 LittleSkin 联机、安装进世界与宿主文件错误待验


## W-161 · 2026-11-08 23:54 · 头像卡快捷管理账号

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：保留默认身份与单版本覆写关系
- 工程影响：原生前端局部调整
- 依据：前端 111/111、原生前端构建、Edge IPC 烟测及截图
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs。
- 后续计划：继续产品验证
- 未决或分歧：真实 LittleSkin 会话及整合包安装进世界待验


## W-162 · 2026-11-09 13:37 · 最小 CurseForge ZIP 实装及进世界

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：修复前模块冲突退出1，修复后 Forge 47.4.0 进入并保存单人世界退出0
- 工程影响：共享版本规划原始证据保留，启动执行前解析 Forge 参数
- 依据：Core 58，App 186，local_version_target 10，真实安装/进世界，locked 原生构建
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs。
- 后续计划：使用真实 LittleSkin 角色完成现场验证
- 未决或分歧：公开包远程 Mod 依赖与 LittleSkin 真实账号联机


## W-163 · 2026-11-09 13:44 · 接入标准 Prism 与 MultiMC 压缩包

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：自定义补丁和未知组件明确不适配，容器仍受 512 MiB 限制
- 工程影响：CLI 和原生窗口共用本地导入，无新 IPC
- 依据：CLI locked check，fmt，git diff check
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs。
- 后续计划：接 HMCL / MCBBS，规划较大 ZIP 读取
- 未决或分歧：真实样本逐包验收暂缓；其他格式和自定义组件后续


## W-164 · 2026-11-09 13:53 · 接入标准 HMCL 与 MCBBS 本地包

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：MCBBS 专用清单优先；远程引用、额外启动组件留待适配
- 工程影响：CLI 与桌面共用现有导入
- 依据：locked CLI 编译、fmt 和 diff 检查
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs。
- 后续计划：推进大包读取和启动器来源
- 未决或分歧：大 ZIP、Prism 补丁与其他平台


## W-165 · 2026-11-09 14:08 · 整合包按需读取和流式解压

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：只解压选中游戏目录，保留路径和容量约束
- 工程影响：五类本地包共用读取与解压
- 依据：CLI/Tauri locked 编译，现有导入回归10/10
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/zip/。
- 后续计划：先推进 Prism 自定义组件
- 未决或分歧：五类来源未接入，另有自定义组件和远程引用待补


## W-166 · 2026-11-09 14:17 · 接入 Prism 可叠加启动补丁

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：基础库替换和本地 JAR 映射仍需独立接入
- 工程影响：标准 Prism 包沿用原入口，新增可叠加补丁
- 依据：CLI、Tauri locked 编译和 fmt 检查
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/zip/。
- 后续计划：接本地库和基础组件替换
- 未决或分歧：GTNH 完整组件、其他来源


## W-167 · 2026-11-09 14:38 · 官方 GTNH Prism 自包含包通过进世界

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：Java17 进入世界并重开，第二次退出0
- 工程影响：标准 Prism 与其他本地包沿用同一入口
- 依据：target/gtnh-prism-acceptance，App188/Core58/ZIP3
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/zip/。
- 后续计划：推进 packwiz 等剩余通路
- 未决或分歧：其他 Java 和未接通的五类来源


## W-168 · 2026-11-09 18:49 · 完整客户端 ZIP 与 MCBBS 远程文件切片

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；in_progress。
- 内容：启动器品牌不是独立格式：ATLauncher 标准导出复用三类既有入口；packwiz 引导命令不能静默忽略
- 工程影响：AppService/CLI/Tauri 共享导入，无 wire 变更。内部实例 layout 新增 imported_version，区分实际游戏版本与原始配置文件夹
- 依据：f3a7ba0 App196/196；f12c4b4后 Core58/58；16b0581 完整客户端流程2/2、本地版本10/10、CLI/App Clippy -D warnings；16b0581 locked 原生构建成功，日志 target/client-zip-native-build-final.log。流程启动使用受控子进程，不冒充进世界。默认长路径构建失败改用既有短 target 后成功
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/zip/、crates/ylmcl-core/src/install_plan.rs。
- 后续计划：沿共享下载与版本图实现 packwiz 原生清单，不按品牌数量计算兼容率
- 未决或分歧：packwiz 原生清单与可选文件；Technic/Solder、FTB/Legacy 等专有通路；额外组件。LittleSkin 成功登录/续期/联机、新完整客户端真实世界和公开远程 MCBBS 包实装未验


## W-169 · 2026-11-09 20:39 · 整合包候选验收与下载引擎审查

- 表达类型：修改、验证。
- 主题与状态：PACK-AUTH；implemented。
- 内容：Tekkit 2 157组件实装成功。ATF5 官方 CDN 导入154件，续装提交3650个文件，Java17客户端窗口正常退出。首次尾部停滞和自适应窗口速率公式列入下载审查。
- 工程影响：CLI/Tauri 共用同一安装管线，保留整合包校验及事务语义。新增清单支持按具体格式和证据统计。
- 依据：docs/DOWNLOAD-ENGINE-REVIEW.md；target/atl-real-install-official.log；target/atl-native-window.log；target/tekkit2-limited-install.log；target/native-drop-cdp.log；target/atl-cli-options-validation.log
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-orchestrator/src/zip.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md、frontend/、fixtures/pack-auth/、crates/ylmcl-contract/src/、crates/ylmcl-app/Cargo.toml、Cargo.lock、frontend/src-tauri/Cargo.lock、crates/ylmcl-app/tests/local_version_target.rs、crates/ylmcl-core/src/arguments.rs、crates/ylmcl-core/src/launch.rs、crates/ylmcl-orchestrator/src/zip.rs、crates/ylmcl-cli/src/instance.rs、crates/ylmcl-orchestrator/Cargo.toml、crates/ylmcl-orchestrator/src/zip/、crates/ylmcl-core/src/install_plan.rs、docs/DOWNLOAD-ENGINE-REVIEW.md、crates/ylmcl-download/、crates/ylmcl-storage/、crates/ylmcl-core/src/modrinth.rs、crates/ylmcl-orchestrator/src/lib.rs、crates/ylmcl-orchestrator/src/installer.rs、crates/ylmcl-orchestrator/src/installer_package.rs、crates/ylmcl-cli/src/main.rs。
- 后续计划：干净主树接收明确提交。使用固定测试样本验证墙钟吞吐、主机预算和 SSD 写入。
- 未决或分歧：LittleSkin真实认证、ATF5和Tekkit进世界、物理拖放、旧清单与在线目录，以及 PCL 同源基准。


## W-170 · 2026-11-09 21:49 · 下载任务全局入口与等待状态验收

- 表达类型：修改、验证。
- 主题与状态：PLAYER-TASK-VISIBILITY；implemented。
- 内容：两份痛点调查一致要求解释等待和失败恢复。实际原生显示 27 / 3665、0.7%、299.1 KiB/s，离页返回继续观察，任务取消后浮标移除。
- 工程影响：进度来自真实状态与网络字节。窗口跨页仍能看见任务，不需要连续刷新原生 IPC 事件日志。
- 依据：docs/ROADMAP.md；target/task-visibility-cdp-7a08ec1.log；target/task-visibility-native-7a08ec1.log；target/task-visibility-install.png
- 工作范围：frontend/、crates/ylmcl-contract/src/、crates/ylmcl-app/src/、crates/ylmcl-download/src/manager.rs、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：主树干净后接收明确候选。以同一状态规范补齐登录、Java和启动及每主机调度。
- 未决或分歧：在线公开包原生全程、物理拖放、包内逐文件、统一任务历史与取消、登录及启动分阶段、多源调度。


## W-171 · 2026-11-09 22:06 · 下载阶段清单验收

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-STAGES；implemented。
- 内容：原生 3/57 运行库与 27/3598 资源并行，索引 1/1，提交待处理。导入记录保留，取消后未完成步骤保持未完成。
- 工程影响：Rust 按实际安装计划维护每组总量和进度，前端以同一快照跨页显示。
- 依据：target/download-stages-cdp.log；target/download-stages-install.png；target/download-stages-native.log
- 工作范围：crates/ylmcl-app/src/、crates/ylmcl-contract/src/、crates/ylmcl-orchestrator/src/lib.rs、frontend/、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：主树干净时接收明确候选。
- 未决或分歧：本轮原生下载中取消，未做完整游戏安装及进世界。


## W-172 · 2026-11-09 23:24 · 下载动效与交接连续性验收

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-MOTION；implemented。
- 内容：原生旧版8帧空白并重建卡片，新版0帧空白且节点保留。真实接收opacity、transform与stroke-dashoffset过渡。
- 工程影响：数据刷新限定在下载相关消费者，折叠日志不再逐条渲染列表，任务交接连续。
- 依据：target/download-motion-baseline.log；target/download-motion-icons-final.log；target/download-motion-icons-native.log；target/download-motion-icons-stage.log
- 工作范围：frontend/、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：主树干净后接收明确候选，根据玩家实际长时间下载复核。
- 未决或分歧：短流程帧采样不代表长期高负载；本次真实资源安装在主动取消时结束。


## W-173 · 2026-11-10 01:14 · 统一后台下载、控制与退出闭环验收

- 表达类型：修改、验证。
- 主题与状态：TRANSFER-CONTROL；implemented。
- 内容：根因是下载确认窗等待整个导入且忙碌时锁关闭，导入又没有取消通道。原生49文件包进一步暴露长暂停连接失效，补Range及元信息重建；本轮以真实文件写入和进程退出闭环验收。
- 工程影响：Rust contract增加DownloadAction/传输id、阶段与暂停能力；现有前端消费者同步。取消先等待writer，再删除半成品，保留已有实例和选择。
- 依据：3ac8e9570d7dd998ce94c4406f233066ec553cc5；target/transfer-control-final-ui-accepted.log；target/transfer-control-final-cdp.mjs；target/transfer-control-final-stage.json（bafdcdfe2834441d2015f6f76b796570642b301b434adc1e9322e3857869ed43）。前期并行限速墙钟测试一次868/900ms未通过，未改断言，单例及最终串行组合复跑通过。
- 工作范围：frontend/、crates/ylmcl-app/、crates/ylmcl-contract/src/、crates/ylmcl-download/、crates/ylmcl-orchestrator/src/zip/、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：共享主树干净后接收产品候选3ac8e95；保持各历史未验项的实际边界。
- 未决或分歧：候选未入main；本轮未验证完整整包安装/进世界或全品类兼容。安装器执行及原子提交按实际阶段开放暂停，退出先取消或收尾。


## W-174 · 2026-11-10 12:54 · 下载引擎系统重构计划

- 表达类型：计划、源码核对。
- 主题与状态：DOWNLOAD-ENGINE-PLAN；done。
- 内容：多网站并发值得作为核心；需要共享来源预算、真实采样和早期预取。产品3ac8e95已有后台控制与事务，仍缺整合包缓存覆盖、统一恢复和通用URL流程。计划把复杂交集交主控，辅助执行者只做确定接线，质量负责debug及基准。
- 工程影响：沿既有AppService/download/storage/orchestrator，禁止旧wire回退、重复owner和无路径的corner-case兜底；主控终验。
- 依据：输入6cd5e9b（产品3ac8e95）；文档4个本地链接、2个围栏块、D0-D7八阶段检查通过；workspace-hygiene只读plan与git diff --check exit0，未跑产品基准。
- 工作范围：docs/DOWNLOAD-ENGINE-PLAN.md、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：后续按用户任务启动D0，先固定明确输入SHA、scope和接口；不根据旧快照重派已交功能。
- 未决或分歧：共享main未含候选；本包产品未实现，预算参数、分片净收益、真实恢复与兼容均待后续实施验证。


## W-175 · 2026-11-10 13:26 · 下载引擎恢复基线并重新派发

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：前任中断仅有leader CURRENT未提交，已另存快照/补丁并恢复；main和旧树其他身份成果保留。前端已领取交a5ea5ff，后端质量待领取。
- 工程影响：维持唯一owner，明确任务/来源/缓存所有权；不增加旧wire兼容。
- 依据：输入1d52bc0；调度505dc79；产品ea7832d；cargo test download 34+29+1，Clippy -D warnings和fmt通过；check-context 0错误。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/GIT.md、agents/PROJECT.json、agents/leader/、agents/LOG.md。
- 后续计划：继续共享runtime、接收明确消费者与质量基准SHA；不重复重做已终验本地版本包。
- 未决或分歧：独立Tauri锁闭合在前端执行；D1共享准入和D2-D7、真实窗口/性能/安装终验未完成。


## W-176 · 2026-11-10 14:24 · 下载引擎 D1 重新分工与验收准备

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：a885ce6 为共享 main；6cbecf8 为 leader 工程基线，8ee8015 为前端交付树。Retry-After 修复已交；共享准入、缓存和任务快照仍待实现。
- 工程影响：本轮仅调度文档与交接记录，产品行为无变更。
- 依据：Git HEAD/diff，ea7832d 与 0e942a4 的既有检查，OMP 审查回执 84623383-0a57-4bcc-93ed-7c1d000b2ff5，coord check。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/GIT.md、agents/PROJECT.json、agents/leader/、agents/LOG.md、frontend/src-tauri/Cargo.lock。
- 后续计划：交可构建共享准入 SHA，跑受控双来源测试；根据真实依赖派机械接线。
- 未决或分歧：OMP 工程执行未接入；D1 用例尚未运行。


## W-177 · 2026-11-10 15:31 · 下载引擎共享运行时与 SHA-1 缓存验证

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：受控双来源与双任务验证限流、取消及独立熔断。显式共享根下资源、整合包成员及容器复用缓存，实例文件独立可写，在线容器并发只传一次。
- 工程影响：共享main仍位于a885ce6，证据绑定工作树候选。
- 依据：5578cf1、b662825、7dca6b5、de24893、efafc04、0fa8bb5、6150b53；OMP审查902be3a4-8f1b-4524-a945-cb6e3b351466仅为测试设计。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/GIT.md、agents/PROJECT.json、agents/leader/、agents/LOG.md、frontend/src-tauri/Cargo.lock。
- 后续计划：先迁移共享运行时的按来源调节，继续D2外部校验和恢复记录。
- 未决或分歧：按来源自适应迁移与真实基准、外部哈希映射、任务恢复与D3–D7仍待交付。


## W-178 · 2026-11-10 21:19 · 下载引擎推进至 D4：持久任务与有界预取

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：单任务跨导入/安装，单次执行终态不改写；退出中断与显式取消区分，记录租约排除外部 writer。预取只写缓存，处理器与实例事务顺序保持。受控五档选来源起点16，预取开关P50减少34.4%。
- 工程影响：Rust Job/contract 为事实 owner；CLI/Tauri共享AppService；前端去业务Map和阶段推断，原生重载/退出重开继续可用。
- 依据：产品8611b64；workspace809通过/3忽略，前端116，Tauri11；Clippy/格式/原生编译；两个基准140次冷缓存；target/d4-native-final；详见DOWNLOAD-ENGINE-VALIDATION。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、scripts/download-engine/、fixtures/download-engine/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：从D5继续；三位OMP辅助按实际接口/机械工作和审查需要再派。
- 未决或分歧：D5通用URL、D6 I/O/有限分片、D7公网/长期稳定性及完整真实格式/加载器安装启动世界；回环结果不是公网提速。


## W-179 · 2026-11-10 21:50 · D4 下载与安装性能自检

- 表达类型：验证、测量口径修正。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：release 预取 P50 440.4→283.9 ms、P95 460.8→298.9 ms；网络字节和请求相同。固定全局/准备窗口后，来源 16 相比 128 的 P50 只低约 4.4%，P95 略高。16 MiB SHA-512 热缓存诊断：现有两遍 P50 49.14 ms，合并校验 34.44 ms，未接产品。
- 工程影响：明确可复现的局部收益、暂不改来源默认；以实际读写成本而非提高并发数为性能优先项。
- 依据：docs/DOWNLOAD-ENGINE-VALIDATION.md；fixtures/download-engine 四组 self-check 样本；三个 release 受控基准、定向 Clippy、格式、独立诊断均通过。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、scripts/download-engine/、fixtures/download-engine/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：从 D5 继续；D6 优先合并热缓存校验，再分别做复制、同步与准备窗口 A/B；D7 补公网及完整流程终验。
- 未决或分歧：仍需查重复 I/O、同步和本地排队耗时；完整冷/热缓存、重试、带宽与玩家链路未验。


## W-180 · 2026-11-10 22:41 · D5 通用链接交付与 D6 第一轮 I/O 优化

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；in_progress。
- 内容：16 MiB SHA-512 校验的局部诊断 P50 49.14→34.44 ms。暂存同卷 A/B 32 KiB 流式更快，16 MiB 系统/流式 P50 30.00/40.88 ms。恢复正确完整 part 零网络；坏 part 不直接发布。
- 工程影响：下载中心支持普通链接保存；热缓存少一遍读取，保留外部与内部完整性。最终发布要求已同步，所有者、任务协议与实例事务顺序不变。
- 依据：docs/DOWNLOAD-ENGINE-VALIDATION.md；D5 原生/CLI 回环，D6 四个 crate 589 通过、5 忽略、0 失败；Clippy、格式；fixtures/download-engine/d6-stage-copy-release.json。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、scripts/download-engine/、fixtures/download-engine/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：用受控 A/B 拆分 body 缓冲与校验读回成本，验证暂停/续传/重试；再测有限分片，D7 做端到端终验。
- 未决或分歧：真实平台授权、公网冷下载和完整整合包速度未知；D6 写入缓冲、增量哈希、其他检查点及有限分片未完成。未接收 main、未推送、未发布。


## W-181 · 2026-11-10 23:39 · 下载引擎 D6 收口与 D7 终验裁定

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；blocked。
- 内容：每连接限速时四片 P50 117.03 ms（单流 340.13 ms），共享限速则回退。原生 P95 18.3 ms，原版热装 40.517 s 并进入世界，Prism 补丁实际启动。公网冷装未提交。
- 工程影响：无共享 main 变更、推送或发布；D6 不增加第二套生产传输。
- 依据：docs/DOWNLOAD-ENGINE-VALIDATION.md；fixtures/download-engine/d6-body-ranges-release.json；fixtures/download-engine/d7-native-control-latency.json；2673859
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、frontend/、scripts/download-engine/、fixtures/download-engine/、Cargo.toml、Cargo.lock、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：保留 D7 候选和原始证据；接收前补公网和代表性组合，复现 Windows 发布异常。结束本轮，不开下一阶段。
- 未决或分歧：公开包全链路和 3 组交错 A/B 未达；一次 Windows natives 拒绝访问，后续同目录成功，根因未复现。真实授权、Solder 整包和长时待验。


## W-182 · 2026-11-11 12:45 · 下载引擎接入小文件一次写入

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE；blocked。
- 内容：工作区 815 通过、6 忽略、0 失败，Clippy 和格式通过。暂停前无 part，显式暂停从 8 KiB 继续，128 KiB 强制中断回归保持原偏移。
- 工程影响：进程强制退出时可重下尚未落盘的在途小文件，已验证缓存继续复用。
- 依据：dbbffba062b7865df3d2ec66760497fa4a7a4d90；docs/DOWNLOAD-ENGINE-VALIDATION.md；target/small-download-workspace-final.log
- 工作范围：crates/ylmcl-download/src/manager.rs、crates/ylmcl-download/tests/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md、crates/ylmcl-orchestrator/tests/install_orchestrator.rs。
- 后续计划：以真实小文件批次和相同来源复跑冷装及重试。
- 未决或分歧：公网整包速度对照和原 D7 接收缺口待补。


## W-183 · 2026-11-11 14:28 · 下载引擎性能架构修整与受测主流程终验

- 表达类型：修改、验证、终验。
- 主题与状态：DOWNLOAD-ENGINE；done。
- 内容：最终813根测试、116前端、7Tauri通过；20对512件样本P50/P95减少2.88%/5.75%。原版冷装346.575s，公开FO六次实装与51成员校验全部成功，原版和FO均进世界保存exit0。公网中位124.315/125.933s，没有整体提速结论。
- 工程影响：保持校验/同步/原子发布/恢复与唯一owner，删除可证实的冗余工作，保留原始数据和用户测试存档。
- 依据：98bf8d2；docs/DOWNLOAD-ENGINE-VALIDATION.md；fixtures/download-engine/opt-{acceptance,public-pack-pairs,small-files-install-final}.json
- 工作范围：crates/ylmcl-download/、crates/ylmcl-storage/、crates/ylmcl-orchestrator/、crates/ylmcl-app/、crates/ylmcl-cli/、frontend/src-tauri/、scripts/download-engine/、fixtures/download-engine/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/leader/、agents/LOG.md、crates/ylmcl-contract/、docs/DOWNLOAD-ENGINE-REVIEW.md。
- 后续计划：主树干净后在独立集成树按明确产品及证据SHA接收；其余未验另按用户需求排期。
- 未决或分歧：共享main有其他身份未提交记录，未更新main；真实授权、公开Solder世界与长时/干净机仍未验。


## W-184 · 2026-11-11 14:31 · 终验收尾索引与格式检查

- 表达类型：验证、收尾。
- 主题与状态：DOWNLOAD-ENGINE；done。
- 内容：最终staged diff与git-doctor通过，文档299链接检查无错误。产品、性能、原生及世界结论见W-183与终验记录。
- 工程影响：保留原始样本和测试存档，未改测试断言或生产实现。
- 依据：98bf8d2；W-183；scripts/git-doctor.mjs --check --staged；scripts/check-context.mjs
- 工作范围：crates/ylmcl-download/、crates/ylmcl-storage/、crates/ylmcl-orchestrator/、crates/ylmcl-app/、crates/ylmcl-cli/、frontend/src-tauri/、scripts/download-engine/、fixtures/download-engine/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/leader/、agents/LOG.md、crates/ylmcl-contract/、docs/DOWNLOAD-ENGINE-REVIEW.md。
- 后续计划：按W-183接点，在干净主树和独立集成树接收明确SHA。
- 未决或分歧：main仍有其他身份未提交记录；未验范围见ROADMAP与VALIDATION。


## W-185 · 2026-11-11 19:59 · DOWNLOAD-ENGINE 交叉审查定向实测与反证

- 表达类型：诊断、验证、文本交叉审查。
- 主题与状态：DOWNLOAD-ENGINE-VERIFY；done。
- 内容：稳定吞吐控制器保持16、+6%正控升32；受控HTTP Guarded/fixed64中位10.850/2.748s，聚合限速反例消除增益。16件sidecar串行/8路P50 2.716/0.539s且origin1负控通过。已有目标hash内核194/85ms，完整清单955ms不等于纯hash；队列112等待者广播约0.6ms。
- 工程影响：三位OMP max仅文本复核，leader执行；实际DownloadManager/resolver/sha实现与共享预算、校验和事务成功语义保留。
- 依据：输入d885b4c/产品98bf8d2；fixtures/download-engine/cross-review-validation.json；五套退出0；release locked/offline构建与Clippy、格式、PS语法通过；脚本fresh scratch复跑构建及adaptive正控通过。
- 工作范围：scripts/download-engine/、fixtures/download-engine/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：优先收敛有界sidecar及自动并发启动/探测；已有目标先分解外围成本，队列保持低优先级。
- 未决或分歧：默认预取重叠、失败/取消集成、完整清单替换A/B、冷物理盘/真实公网/长时稳定性未验。main保留其他身份脏记录。linked-tree卫生工具异常未处理、未删除现场。


## W-186 · 2026-11-11 22:14 · DOWNLOAD-ENGINE OPT2生产优化、最终验收及构建缓存清理

- 表达类型：优化、最终验收、缓存清理。
- 主题与状态：DOWNLOAD-ENGINE-OPT2；done。
- 内容：默认预取8/固定16的16件sidecar P50 2898.303→719.918ms；1028已有目标完整复核1599.083→1391.884ms；最终Guarded等待组9569.133→4132.711ms。限速反例抓到稀疏试探不结束，修复后应用限速0 Ramp、远端试探回16。
- 工程影响：保留共享预算、校验/原子发布/恢复和唯一事务；未加4/8线程或第二controller。应用户追加指令释放50.75GiB旧缓存，收尾另清16.04GiB本轮缓存，最终可用65.09GiB；有效证据、产物、实例/世界保留。
- 依据：fixtures/download-engine/opt2-acceptance.json；92次交错运行/168条测量；7fcf43a最终821+7及Clippy/release日志在target；三位OMP max仅文本复核，leader执行。
- 工作范围：crates/ylmcl-download/、crates/ylmcl-orchestrator/、crates/ylmcl-storage/、scripts/download-engine/、fixtures/download-engine/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、docs/DOWNLOAD-ENGINE-INTERFACES.md、agents/leader/、agents/LOG.md、crates/ylmcl-cli/tests/cli_args.rs。
- 后续计划：候选按明确SHA等待干净主树集成；后续只按实际未验边界补证，不重派已交功能。
- 未决或分歧：main仍有其他身份脏记录；公网/冷盘/慢TTFB/H2/TLS/长期未验。1个旧指纹目录残留保留。


## W-187 · 2026-11-12 14:04 · 系统重构前后18次简测与OMP high复核

- 表达类型：修改、验证。
- 主题与状态：DOWNLOAD-ENGINE-FULL-AB；done。
- 内容：3ac8e95→566e6fc固定128回环：cold配对耗时中位-10.86%，16件sidecar安装-81.19%；1028已有目标-2.13%小于本组波动。18次内容/请求字节/事务均通过。
- 工程影响：量化系统重构前3ac8e95而非最后98增量；清本轮专属Cargo缓存约0.45GiB，当前C盘58.26GiB。
- 依据：fixtures/download-engine/full-refactor-ab.json; scripts/download-engine/full-refactor-ab.rs; target/full-ab-*.log
- 工作范围：scripts/download-engine/、fixtures/download-engine/、docs/ROADMAP.md、docs/DOWNLOAD-ENGINE-VALIDATION.md、agents/leader/、agents/LOG.md。
- 后续计划：保留候选与证据，main集成遵循原流程。
- 未决或分歧：公网、Guarded本轮直比、大文件、冷盘与长时稳定性未测。


## W-188 · 2026-11-12 19:04 · 原版版本浏览与基础组件选择92fa851

- 表达类型：修改、验证。
- 主题与状态：GAME-CATALOG-UX；done。
- 内容：用户初始模组为基础生态而非普通Mod购物清单；更多生态与缺失源日期仍未实现。审查发现失效选择/镜像损坏回退已修。
- 工程影响：沿用YLMCL视觉与既有下载/安装状态机；清本轮2.23GiB缓存，原始证据保留；不更新main/远端/Release。
- 依据：92fa851; docs/GAME-CATALOG-UX.md; target/catalog-*.log; target/catalog-ui/
- 工作范围：frontend/、crates/ylmcl-app/src/catalog.rs、crates/ylmcl-app/tests/catalog_source.rs、crates/ylmcl-contract/、fixtures/m5/、docs/ROADMAP.md、docs/PLAYER-FLOWS.md、docs/GAME-CATALOG-UX.md、agents/leader/、agents/LOG.md。
- 后续计划：沿真实安装能力扩生态与元数据；不以占位条目或普通Mod批选顶替。
- 未决或分歧：OptiFine/Quilt等安装、多组件依赖冲突、缺失元数据待交；旧资源浏览器完整模式仍是旧IPC夹具，本轮versions-only通过；真实窗口/世界未重做。


## W-189 · 2026-11-13 12:57 · Java管理J0准备与方案复核

- 表达类型：计划、源码现状核对、文本复核。
- 主题与状态：JAVA-MANAGEMENT-J0；done。
- 内容：真实启动扫描与手动路径已存在，原生Java页尚无管理；安装器仅文件存在检查需共享探测；缺受管下载与自动补齐。
- 工程影响：单一生命周期owner、独立安装器需求、复用现有下载和任务；Windows x64首轮。
- 依据：基线e2818fbb源码定位；Temurin官方API资料；OMP DS high task 5d132c1a文本复核；git差异检查。
- 工作范围：docs/JAVA-MANAGEMENT.md、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：先J1共享探测和清单/选择，随后J2受管安装、J3自动补齐、J4入口、J5组合终验。
- 未决或分歧：真实下载安装/界面/游戏组合未验；卫生审计报work tree错误未清理。


## W-190 · 2026-11-15 20:07 · Java清单与受管安装实装；纠正Low原生验收入口

- 表达类型：修改、验证。
- 主题与状态：JAVA-MANAGEMENT；in_progress。
- 内容：用户提醒后按既有Medium暂存入口消除错误验收条件。官方43,860,024字节Temurin17归档摘要一致，真实内嵌原生安装/卸载/缓存重装/重开通过；修复过长暂存目录、Windows路径身份、旧清单覆盖，保留JVM构建号。
- 工程影响：复用既有下载/强摘要缓存、任务、租约、原子发布；外部Java只登记，不改系统权限或终止覆盖层。
- 依据：docs/JAVA-MANAGEMENT.md §7；target/java-delivery-*.log与staging/runtime JSON、java-public-archive-evidence.json、java-final-java-tests.log、java-final-browser.log；最终产物SHA256=1c14c6f26778d2c064b497b8b3e09ee716ccde8ab3a5c65fbd389384d9c56ee4
- 工作范围：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-cli/、crates/ylmcl-orchestrator/、frontend/、fixtures/m5/、docs/JAVA-MANAGEMENT.md、docs/ROADMAP.md、agents/leader/、agents/LOG.md。
- 后续计划：沿当前候选继续独立安装器需求及代表组合；游戏窗口由用户手动操作。
- 未决或分歧：J3安装器自动需求、多Java主版本与游戏组合；公网任务中断恢复和设置切换仍需代表实测。
