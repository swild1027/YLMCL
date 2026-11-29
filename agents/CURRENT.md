# 主仓当前交接

## 2026-11-29 客户端与服务端开工前总工程计划

主仓 `main`，接手 `e234e2aadff4fc75864f9d8f53de7fa6ff84feed`，计划提交 `2d7ab023b968d224ed35a774384c09794f08e284`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。统一从[产品路线](../docs/ROADMAP.md)进入[客户端总工程计划书](../docs/CLIENT-ROADMAP.md)和[服务端套件总工程计划书](../docs/SERVER-ROADMAP.md)。目前为开工前计划，下一次实施需用户明确开工。此前暂停时移出的三份仓外草稿保留原身份。

- 客户端主打“开黑前对个单”。C0–C6 衔接首用卡点、共享环境解释、同根提交与恢复、日常操作、对单和整机验证。服务端 S0–S7 覆盖试恢复、世界书签、生效说明、交班待办、权限依据、备份完整性六项。既有“时光机备份”承载试恢复与核对材料。“下一次维护”是工程顺序建议，按人数自动停服仍待另行决定。
- 主控核对当前源码、历史工程与 F61–F67 的证据范围，检查两份里程碑图均无循环、每项均能追到阶段与验收，复核新计划引用的代码、脚本与夹具在编制基线中存在。两份指定 OMP 只读文档意见已收回并结束。仓库范围检查通过。有限发布模型重跑得到 72 个状态、116 条转移和四个负对照。验证范围为规划、文档和研究模型，产品真窗与游戏内证据沿用各自历史记录。
- 无新候选树或在途派工。接手时 32 个已跟踪改动、2 个新文件仍归原工作。未来开工从相应计划的 C0 或 S0 固定当时基线，旧候选、实机待验和来源继续见下文。

## 2026-11-29 服主套件管理体验研究

主仓 `main` 在 `11668a295b585655604631e69890387a345a2c6f` 后补入[正常运行服开发参考拷贝的分析](../docs/SERVER-EXPERIENCE.md#一份正常运行服的开发参考拷贝)，研究提交 `b6a19715d6f2bd1dc35081f6349dfc0ff2b754c0`。本地核对了配置解析、上游公开认证组件指纹与内置适配，以及唯一代理文件名的预选结果。[F67](FAILURES.md#f67--启动参数的唯一-jar-预选包含-java-代理组件) 仅确认候选选择逻辑，生产启动行为未在此样本上测试。仓内只保存归纳后的结论，原始参考文件和私有值留在 Git 外。本轮无新派工或候选，既有产品及未提交工作的归属沿用下文。

主仓 `main`，接手 `b86ddf12fcdbf8bb499feaa190ad5d6abcf390c6`，研究提交 `c6cb91c6304dd02335e6777a0527ae402e3b34b9`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。服主套件聚焦管理，客户端已选 C“开黑前对个单”，其余客户端产品默认行为按本轮已确认的建议。交付[服主管理研究](../docs/SERVER-EXPERIENCE.md)、[界面对照与离线样稿](../docs/design/server-workbench/index.html)。当时建议先贯通“下一次维护”。用户随后把六项服主管理功能全部纳入开工前计划，正式范围见本页顶部。

- 两轮隔离 Edge 在 1280×820 和 900×620 各走查当前套件页面的四种场景，合成宿主回执，结果文件一致。[F65](FAILURES.md#f65--上次管理的服务器失效时自动切换到另一台) 与 [F66](FAILURES.md#f66--隐藏最近备份后其读取仍阻塞控制面板操作区) 属于待修产品问题。[数据与源指纹](../docs/research/server-experience-2026-11-29.json)已保留。两个局部提案在 1280×820、900×620、390×740 验证目标隔离、预览失效、备份失败、重试、外部依赖确认和恢复范围。客户端便签清空及重写通过。仓库范围检查通过。
- 两个指定 OMP 会话的只读文字评议已收回并结束，采纳按目标记录生效状态、可接续的交接和副本外部副作用，不把人数未知当作零或要求每份备份必填备注。研究与离线样稿未驱动真实 JVM 或世界，未重跑根 Rust、全前端或独立 Tauri，游戏内验证、真人可理解性及实服负载待实施后验证。无新候选树或在途派工，原有 32 个已跟踪改动和 2 个新文件继续归原工作。

## 2026-11-29 客户端体验走查与创意样稿

主仓 `main`，体验走查起点 `4282a4c150dffdc74a1aa43a6f974b97af92ce8a`，设计初稿 `bd7a1400cf94f5ba94b43d56081d95f262e4cee2`，日常启动修订 `d80a7c44060b8b84c01bc57769d6436b2a3c121c`。本轮接手 `9df75ab381ffd525e258a5d2891b5b53721a7f50`，设计提交 `2d4d6b4caf7238871087a9263b7c02947f2fd89a`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。交付[客户端体验与新玩法提案](../docs/CLIENT-EXPERIENCE.md)和[现有界面对照与局部样稿](../docs/design/client-playground/index.html)。方案沿用六个现有主页面，游戏实例、下载中心和 Java 环境继续独立。首页启动、收藏与试玩、启动记录分别落在开始游戏、下载中心、运行与诊断。比较记录仅在技术细节里按需提供。

- 本轮把当前工作区桌面前端构建到独立目录，以合成 IPC 在隔离 Edge 逐页点击六个实际入口，记录截图并核对所选页。离线对照页在 1280×820、900×620、390×740 验证六页查看、三项提案往返、原有启动记录直达链接和当前游戏的延续。仓库范围检查通过。本轮交付设计材料，采图含接手时已有的界面改动。无新增候选树或在途派工，既有 32 个已跟踪改动和 2 个新文件保留原归属。

- 修订样稿在离线 Edge 的 1280×820、900×620、390×740 视口走通普通启动与退出、受阻后的补 Java 与重试、主动选择两条记录、单条或其他游戏记录的边界、键盘操作及试玩副本。无页面异常或外部请求。提案及预览图已同步，仓库范围检查通过。产品和实机验证范围沿用下文。

- native 模式生产前端在隔离 Edge、合成 IPC 下分别跑两批 1280×820、900×620 场景。[F62](FAILURES.md#f62--从启动前失败进入诊断后丢失本次原因)、[F63](FAILURES.md#f63--失效的诊断目标会选中另一份游戏)、[F64](FAILURES.md#f64--双来源续页被尚未返回的一方阻住)均为待修产品问题。[原始观察](../docs/research/client-journeys-2026-11-29.json)与复现入口已保存。现有 10 组浏览器回归及仓库范围检查通过。样稿在 1280×820、900×620、390×740 走通恢复、对照、求助、便签、收藏与试玩，未使用真实账号、下载或 JVM。
- 两份指定 OMP 只读文字意见已收回并关闭。主控独立完成界面走查、设计和验收。无新候选树或在途派工，主树已有 32 个已跟踪文件改动及 2 个新文件仍归原工作。本轮未改产品代码，未重跑根 Rust、独立 Tauri 或游戏内全套。真人可理解性、真窗联动及真实网络体验待对应实施后验收。此前架构研究、候选与实机边界保留如下。

## 2026-11-29 全栈架构研究最终汇报

主仓 `main` 在 `9f9f542c28dc782f91555835be0fe85bb6e97d4f` 后补充了[私人整合包的修复与升级依据](../docs/ARCHITECTURE-REPORT.md#私人整合包如何修复和升级)，设计提交 `3d94188dcd183d50ebc8a82b410d06b0f96a7572`。已核对平台请求、本地导入指纹、已有目录登记、维修入口及真实 mrpack 清单。未关联更新源的包只接受玩家明确选择的目标，缺旧清单的目录保留原实例。仓库检查通过，产品代码、候选归属和实机待验项沿用下文，无新增在途派工。

主仓 `main`，接手 `158c3600cc48bc5b4b5cf76c5b39b4cd46c6e5a4`，最终汇报提交 `3e1b0530c35e6413ef293f236873fc06cdf28fb0`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。研究的统一入口为[架构研究最终报告](../docs/ARCHITECTURE-REPORT.md)，前轮详解、底层研究和原始数据作为附件保留。推荐可嵌入部署引擎，优先打通共享环境解释和受管修订发布，目录索引、渲染器及进程替换按相应负载独立决定。产品实施尚未启动。

- 本轮重新核对两个工作区的直接依赖、真实 mrpack 的 51 个目标与 27 个覆盖文件、Forge 的 6 个客户端处理器及前轮计时数据。对照 69 个一手来源链接，五个重点上游实现固定到已核查的提交。[发布协议模型](../docs/research/check-publication-model.mjs)枚举 72 个状态、116 条转移，四个负对照各有反例。它验证有限设计，不替代真实文件系统的进程中断或断电实验。
- 两个指定 OMP 只读文本评议已收回并关闭。采纳内容回到原值时的过期计划风险、外部可写归属、小实例固定成本等异议。结合当前源码保留 Committed 决定，未采纳以修订引用 rename 取代提交点或按未经实测的固定数值切换原生壳的意见。
- 仓库范围检查、报告链接和证据字段对照、模型与故意撤掉规则的对照均通过。本轮没有改产品代码或重跑根 Rust、前端、独立 Tauri 与游戏内全套。F61、真实账号、Java/加载器组合、低端 GPU、Linux 驱动与真实进世界及保存退出等边界见下文。无新增候选树或在途派工，原有 32 个已跟踪文件改动和 2 个新文件保留原归属。

## 2026-11-29 极客精神与底层路径研究

主仓 `main`，接手 `037c36336cd7a391eec2cfa5dec4658491aa67d9`，本轮研究提交 `3e99b1a0f0f4db741fcb15ce37039f4d81fcd4f7`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。沿用可嵌入部署引擎，在[技术路线](../docs/ENGINEERING-REFINEMENT.md#让玩家能看懂机器做了什么)补入计划与收据的只读来源查询，在[研究附录](../docs/research/SYSTEMS-ENGINEERING-2026-11-29.md)对两张参考图的隔离、分配器、I/O、同步、IPC、编辑、备份和呈现方案逐项定界。

- 两批独立 Rust 计数探针共 128 个计时样本，包含单线程对照，每次核对总数。四线程时，共享原子与相邻原子均明显慢于分开布局或本地合并。两份隔离 headless Edge profile、生产终端与虚拟列表 JS、受控 logTail 重复观察到 [F61](FAILURES.md#f61--持续输出淘汰已选日志行时原生选区折叠)。优先原型为受管材料的可解释查询和有界的日志阅读快照。F61 仍待产品修复。源指纹、环境与[原始数据](../docs/research/systems-probes-2026-11-29.json)已保留。
- 仓库范围检查、附录本地链接、两个探针与原始数据复核通过。实服 JVM 背压、签名 WebView2 的滚动淘汰选区、Linux 驱动命中、低端核显帧时和整装性能待实机核验。本轮没有更改产品代码或重跑根 Rust、前端、Tauri 和真实游戏全套。无新候选树或在途派工。主树原有 32 个已跟踪改动与 2 个新文件仍属原工作，既有候选和证据见下文。

## 2026-11-29 底层架构路线定稿

主仓 `main`，接手 `0e7952febccf7b0b44babf82de3f18cff2cbde51`，设计提交 `71ad28d0e23b715f176b4fffbeb557ecc3c7d0ea`，最近产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`。当前研究以[底层架构与技术选型路线图](../docs/ENGINEERING-REFINEMENT.md)为准。建议采用可嵌入的游戏环境部署引擎，先确定共同解析语义、受管修订的唯一发布点和进程寿命，再推进有界执行与可重建视图。报告比较维持现架构、本机单写服务、原生渲染、数据库与按需物化等路线的成立条件。下一阶段待用户决定实施范围。

- 本轮沿 core/app、download/orchestrator/storage、CLI/Tauri/React、独立套件与构建边界复核源码，核对 38 个一手来源链接。两个指定 OMP 只读文本评议分别质疑存储权威和进程/渲染边界，均已完成并关闭。采纳外部改动需对账、视图必须可重建的意见。SQLite 提交与游戏目录文件发布各有事务范围。
- 本轮变更仅为架构报告、产品路线入口与本交接。上轮 CLI 原始计时与复现脚本仍在原位。本轮运行仓库范围检查，未重跑根 Rust、前端、独立 Tauri、浏览器或真实游戏业务。无新增候选树或在途派工。接手时主树已有的 32 个已跟踪文件改动和 2 个新文件仍属原工作，既有候选和产品待验项见下文。

## 2026-11-29 全栈技术精进研究

主仓 `main` 研究提交 `62709bcec0f6d06b8f11a2ba137f13364862597b`，接手 HEAD 为 `de23eb63705b7e4c1c48a30acfc2117be2f5134e`，最近产品提交仍为 `bea879b3cb632f49df8033e5f4693660f80d081a`。本轮交付[技术路线图](../docs/ENGINEERING-REFINEMENT.md)、[两批原始计时](../docs/research/cli-read-baseline-2026-11-29.json)和[隔离复现脚本](../docs/research/measure-cli-reads.mjs)。下一阶段从真实大型包的启动、Mod 列表和 Java 选择依据入手，事务顺序变动前做跨提交点恢复实验。

- 根与独立 Tauri 的离线 Cargo metadata 已核对。Windows 上锁定离线构建研究用 release CLI，SHA-256 为 `b6f5e889b6ec08b677a069847ab674c31f3029012a8577f5223945a05fc62359`。同机两批、6 种条件共 144 次计时查询，逐次检查结果。样本为热文件缓存的合成历史与 Mod。历史组分别控制记录数与正文大小。桌面首屏、真实安装、真人账号与进入世界的证据沿用各自原交接。
- 本次未建候选工作树。接手时主树已有 32 个已跟踪文件改动和 2 个新文件，涉及 Mod/JAR、下载调度、文件哈希、快照、版本封面和界面订阅等，均属原有工作，未随研究提交。历史候选及产品待验项目保留在下方。研究已由主控完成。OMP 曾受理一条只读文本评议，工具未返回可核实的评议或关闭状态，无产品写入任务。

- 仓库范围检查通过，含 247 个本地文档链接、14 项工具测试和 3 项 Windows 暂存检查。逐轮 JSON 与报告中位数复核通过。根 Rust、React、独立 Tauri 及浏览器全套测试本轮未重跑。

## 2026-11-28 底层自检续做

主仓 `main` 产品提交 `bea879b3cb632f49df8033e5f4693660f80d081a`，基线 `00cacf763b4863fe518d13f323c6cf7d3d495f75`。无新增候选树或在途派工。交付目录 `<workspace>-suite-validation/architecture-followup-20261128/delivery/`。启动器 SHA-256 `e05f38c6843b5d4c93d1e0245b519502a563fea40b50ce615e271df4e874756b`。签名套件 SHA-256 `6927e142917fe6509e1e2734ab5daa36fea804bde5e15c9c9c5bf620306c7f07`。推送和 Release 暂停。

- 修复 [F59](FAILURES.md#f59--回收-webview-后丢失原页面路由) 和 [F60](FAILURES.md#f60--properties-表单显示已被续行属性覆盖的旧值)。实际窗口确认回收后回到原诊断页和实例。选择保留时 WebView 不重建。真实签名套件核对裸键、转义键、续行覆盖、混合换行的原文保存，以及局部备份恢复。长续行编辑仍用源码表单。证据见 `route-final.log`、`client-loading.log`、`suite-config-final.log` 和 `properties-oracle.log`。
- 桌面进度 IPC 根据积压切换 33、66、132 毫秒间隔，在提交批次时才转换事件，优先采样中间进度，并立即提交结束事件。原生小文件写入器初始化失败时，使用普通文件写入维持暂存与校验合同。Windows 注入回退测试通过。现有 SHA-1 依赖默认支持硬件分派，本机符合 x86 分派的四项 CPU 特征。此项未单独测速。本机 WSL 无发行版，Linux io_uring 仍待实机确认。
- 最终工件通过 Windows 签名套件、配置和原生窗口测试。原生客户端页服主 UI 资源请求和管理器进程均为 0。根 Rust 843 项及 Clippy、独立 Tauri 13 项、浏览器 10 组、仓库检查与 Windows 优化构建通过。Mojang 客户端公网样本一次下载 41,483,720 字节，独立 SHA-1 校验通过，见 `mojang.log` 和 `mojang-verification.log`。无公网速度对照或游戏世界内数据。

## 2026-11-28 游戏启动可见进度与窗口交接

主仓 `main` 产品提交 `184eaf21372a94377bcd98c07af56b0ec61aa72c`，基线 `53c6ded68620f70ea264101076e2df9198c9081f`。无新增候选树或在途派工。交付目录 `<workspace>-suite-validation/launch-window-20261127/delivery/`。启动器 SHA-256 `6b014ce241659069689b5be062495f03c73e6930775feaa9ea74a661d2b03d4c`。配对签名套件 SHA-256 `816c8651e6f5daf3354f8cc09c60a9128eb58f8da628cb06fb5a3bf6b6c0e004`。推送和 Release 暂停。

- 修复 [F58](FAILURES.md#f58--点击启动游戏后启动器先于游戏窗口消失)。Windows 桌面壳观察游戏 PID 的可见窗口，确认后才按用户设置关闭或保留启动器。默认关闭后在游戏退出时恢复。启动器显示当前阶段、阶段耗时和最近启动日志。窗口出现前 JVM 退出时刷新失败日志、退出码和启动按钮。
- 最终构建使用隔离 Windows WebView2 和实际 JVM 窗口验证 6 秒及 23.5 秒延迟、窗口出现后关闭、保留窗口、提前退出后可重试。保留与提前退出沿用原 WebView。默认关闭的场景观察到 WebView 子进程从 6 到 0，JVM 退出后重建。证据为 `delivery-close.log`、`delivery-slow.log`、`delivery-keep.log`、`delivery-early-exit.log` 和各日志所列目录。测试夹具验证到操作系统窗口与退出，游戏世界内验收不在本阶段。
- Rust 842 项及 Clippy、独立 Tauri 11 项、前端 120 项与构建、浏览器 10 组、仓库检查和 Windows 优化构建通过。配对套件最终真窗回归 `window-VSR8sL` 通过签名安装和模式切换。此前同机复跑在 CDP 回执处出现过超时，记录见同级 `delivery-suite*.log`。

## 2026-11-27 客户端操作路径排查

主仓 `main` 产品提交 `377f6a5a19d1c728522781b4ae06c6a3328e1e21`，基线 `ce903063908d27dfa2d0ec4a3b5b1481e955b149`。无新增候选树或在途派工。交付目录 `<workspace>-suite-validation/client-ux-audit-20261127/final/`。`YLMCL.exe` SHA-256 `8130dc1b4ca19d9cd52fb19c488e2c81ddfeef2f0f8653edbe63e3ce5ab6b9ae`，配对签名套件 SHA-256 `816c8651e6f5daf3354f8cc09c60a9128eb58f8da628cb06fb5a3bf6b6c0e004`。推送和 Release 暂停。

- 按点击路径记录 [F54–F57](FAILURES.md#f54--安装回执打开了另一条下载任务)。提交回执按任务 ID 定位，即使另有活跃任务或目标不在当前历史页。任务切换支持返回。版本设置读失败跨标签保留重试，版本库首次读取失败可原地重读。Java 下载可转到后台，当前启动动作仍有进行中反馈。
- 最终 Windows WebView2 在 900×620 视口和隔离数据中用实际 IPC 完成本地整合包导入、打开本次任务、切换历史任务和浏览器返回。复测实际缺 Java 8 的下载活动，关闭弹窗后从任务页取消并收到取消终态。版本设置和版本池读失败使用浏览器受控 IPC。签名服主套件安装、切换及重开在 `window-jbmd2j` 通过。
- 前端 120 项、浏览器 10 组、仓库检查和 Windows 优化构建通过。没有 Rust 源码改动，本轮验证了原生编译及真窗入口。证据见交付目录上一级的 `desktop-window.log`、`browser-final.log`、`suite-window.log` 和截图。

## 2026-11-27 客户端 Java 与下载任务回归

主仓 `main` 产品提交 `acbb0cde9ef74b29c9e8b695b139c7ad257bfb5c`，基线 `c5488b67a881ca353dbe61fc8c9a7f7a31ffbd24`。无新增候选树或在途派工。交付目录 `<workspace>-suite-validation/client-java-ui-20261127/final/`。`YLMCL.exe` SHA-256 `bbbbfe46cdf55c2fefec99b1745a966f1057742f231b1ad346fbdd8779972059`，沿用签名套件 SHA-256 `816c8651e6f5daf3354f8cc09c60a9128eb58f8da628cb06fb5a3bf6b6c0e004`。推送和 Release 暂停。

- Windows 真窗中，真实 Modrinth BattleArmory TACZ 26.0.5 在隔离数据目录完成 90 个整合包文件、Forge 47.4.22 的 6 个客户端处理器和安装提交。复验使用经哈希校验的既有缓存及实际缺失文件下载。中断后的原测试任务续装成功，第二个新任务完整保留 `1/1` 覆盖文件解压进度。玩家原失败任务所指的实例目录已不存在，需重新选择同版本。证据见 `battlearmory-window.log` 和 `battlearmory-result.json`。
- 同一最终工件识别实际旧式 GTNH 2.8.4 版本 JSON 的 Java 兼容列表，并选出它已固定的本机 Java 25.0.1。Temurin 17.0.21+9 由真窗用已验证发行包缓存安装，一次点击自动选中它、启动测试 JVM，退出码 0，并重建启动器窗口。受控测试覆盖在启动时缺少 Java、下载后继续启动及重新打开离线选用。Windows 在线 Java 8 冷下载进入实际传输，官方归档在本机测试时限内仅收到部分字节。游戏内进入世界和保存退出待手动验证。
- 900×620 与 1280×820 CSS 视口分别确认 Java 弹窗操作条、宽窄下载任务布局和无横向溢出。原生套件签名安装、重开与模式切换通过。根 Rust 842 项和 Clippy、前端 120 项及构建、独立 Tauri 11 项、浏览器 10 组、仓库检查和 Windows 优化构建通过。截图与日志位于交付目录的上一级。

## 2026-11-27 性能重构交付与回归

主仓 `main` 产品提交 `4dc96f43f55b54431a1c7d20ac3b90f6dbf32dac`，性能对照基线 `471388c620f9bdd77bd4d48dcf0496c231e7e87d`。交付目录 `<workspace>-suite-validation/performance-verified/`。`YLMCL.exe` SHA-256 `91788d23369b55381e258bb6cd74500b21450f3be8f62daad6e0782739bf5127`，签名套件 SHA-256 `816c8651e6f5daf3354f8cc09c60a9128eb58f8da628cb06fb5a3bf6b6c0e004`。无在途派工。推送与 Release 暂停。

- Windows JVM 探针 `game-window-hlPvEi` 确认旧窗口销毁、WebView2 子进程从 6 到 0、管理器始终为 0。宿主工作集从 42.12 到 8.22 MiB，私有提交约 104 MiB。JVM 结束后同一宿主重建窗口。此处是进程生命周期验证，游戏世界内操作另有验收边界。
- 1,024 个 4 KiB 本地 HTTP 资源加 index 与 client 的完整冷安装，同机交替各三轮，旧版中位数 9.550 秒，新版 8.841 秒。各文件验证下载一次且安装事务收齐。原始数据见 `asset-comparison.log`。路径由 SHA-1 确定的资源同批最多八个并行发布，失败注入测试验证已发布文件撤销及实例标记保护。Windows 小资源验证走 IOCP；Linux io_uring 及降级策略仍待实机验收。TLS、多块响应及续传保留其缓冲路径。
- `vault-cHihQh` 验证 C 盘到 A 盘的首份快照走物理复制。第二份 258 个文件全部复用上一快照的硬链接，源文件原地改写后两份旧快照字节仍一致。此盘组 CoW 命中为 0。
- 最终签名对在 `window-lKKT7f` 验证二进制皮肤、原生选区、配置文本与两种局部恢复、JVM 参数与 ANSI/TPS、旧包换版和登记保留。万级数据样本挂载 17 个 Mod 行、22 个终端行和 15 个历史条目。套件独立 JVM 回归见 `suite-test-2q0KmC`。Rust 840 项、Tauri 11 项、前端 120 项、浏览器 10 组、Clippy、仓库检查与优化构建通过。

## 2026-11-25 配置分屏与时光机收尾

主仓 `main` 产品提交 `6b9105a616843850d921c16200cf304c76019038`。配置页面以原文为唯一编辑数据，`server.properties` 与插件 YAML/JSON 的受支持标量有双向表单和语法反馈。保存走已有维护草稿及原始文件基线校验。时光机支持停服完整快照、旧快照读取、独立副本，以及带计划预览与安全备份的地图和配置/Mod 局部恢复。地图范围为已有清单内区块、实体与 POI，原有玩家数据文件保留。恢复日志支持中断后在后续套件停服写操作前撤销未提交发布。当前使用完整快照，保留文件哈希与清单格式入口。无在途派工或未提交产品改动。

- 本机最终配对目录 `<workspace>-suite-validation/config-time-machine/`。沿用 `YLMCL.exe` SHA-256 `eaaada969fc21af05f5fafb4d252304fa070e4509b4fa62c1735ba7a076f9ea0`，新增签名包 `YLMCL-Server-Suite-final.zip` SHA-256 `bed54952cd0e1d7d6dd4bed9bee50e9d6fa113ba244336efba9c99533c49b0dc`。GitHub 推送与 Release 按既有边界保持暂停。
- 最终 Windows 真窗 `window-oJvOdI` 通过 Properties/YAML 双向编辑、注释保留、非法 YAML 提示、地图与配置/Mod 分别恢复、原玩家文件字节保留、恢复前快照、签名旧包升级、模块显隐、启动参数和 ANSI/TPS 回归。Rust 8 项与 Clippy、套件独立 JVM 回归 `suite-test-7ge8H2`、前端 120 项、浏览器 10 组、锁定安装、前端 native 构建和仓库检查通过。套件优化 EXE 重建，Tauri 宿主复用上轮工件。真实世界内进服、玩家数据观察与断电场景未在本轮验收。

## 2026-11-25 JVM 双轨编辑器与智能控制台

主仓 `main` 产品提交 `e98ecb7f5b23459db6ed8908f65a562dea3413cc`。启动参数以 `jvmArgs` 原文为唯一来源，滑块、Aikar 与语法高亮源码联动。Rust 旧记录读取 `memoryMib`，保存写出 `jvmArgs`，常规与维护启动共用解析器。自动准备 Java 复用 Mojang 元数据及隔离运行时，不改服务端原有脚本。控制台支持 ANSI SGR、聊天和警告频道、搜索、跟随与上下方向键历史。原始 stdout/stderr 按运行分文件写入管理数据目录。三条连续有效 Paper TPS 回执低于 15 时驾驶舱和控制台显示告警，恢复到阈值或样本过期时清除。未采样的玩家数和堆占用率保持空值。模块五及六的扩展仍待开展。无在途派工或未提交产品改动。

- 本机交付目录 `<workspace>-suite-validation/jvm-terminal/`。启动器 `YLMCL.exe` SHA-256 `eaaada969fc21af05f5fafb4d252304fa070e4509b4fa62c1735ba7a076f9ea0`，签名包 `YLMCL-Server-Suite-m3-m4.zip` SHA-256 `3d111e13717551a76f90831ce808a23a613868ea06bf7d9e248900da6642c6fb`。
- 最终真窗 `window-dCSsd6` 验证滑块和原文互转、预设切换、带空格的 JVM 参数实际送达 Java、彩色 stderr、聊天与警告过滤、命令历史、三次低 TPS 告警及恢复、EOF 原文和正常停服。同一签名对完成旧包升级与服务器登记保留。独立 IPC 探测 `window-pw2v84` 验证 Minecraft 1.20.5 自动选出可启动的 Java 21。TPS 来自测试 JVM 模拟的 Paper 回执，实服轮询与 RCON 不在此次验证范围。套件原生回归 `suite-test-EIXVmR`、Rust 6 项和 Clippy、独立 Tauri 11 项、前端 120 项、浏览器 10 组、仓库检查和优化构建通过。

## 2026-11-25 扩展中心与服主驾驶舱

主仓 `main` 产品提交 `f3893bbe912ec13ad4e66686789e105d330a2acb`。顶层 `installedExtensions` 以 Tauri 签名套件安装结果为准。客户端从「扩展与模块」按需载入，校验时显示至少 1.2 秒加载状态，成功后显示服主端标签并切换。停用移除标签并保留原有数据。套件驾驶舱复用进程状态与启停 IPC，侧栏提供控制面板、启动参数、配置文件、模组插件、时光机备份。现有控制台、玩家查询、工作台设置和服务日志从驾驶舱进入。玩家数、TPS 与堆内存图块保留状态读取接点，指标采集、双轨编辑器、ANSI 控制台和备份回滚仍属后续阶段。无在途派工或未提交产品改动。

- 本地试用目录 `<workspace>-suite-validation/extensions-cockpit/`。启动器 `YLMCL.exe` SHA-256 `5473f25806ab86ed998f6c02fb3ef0e18bc0cbec79c7c9be5772b8d95c3fd5c5`，签名包 `YLMCL-Server-Suite-step1.zip` SHA-256 `34d32fa39298daea14616c68e049aa40b6b987e11cd85210039028d0cd388143`。
- 最终配对真窗 `window-xxPqlI` 覆盖安装后标签、签名拒绝、老包换版、目录识别、原始配置读取、备份入口、十次模式往返，以及 Java 21 隔离测试 JAR 启动、运行中样式与正常停服。文件选择与自动进入服主端使用浏览器 IPC 桩，签名安装使用真窗原生命令。前端 120 项、浏览器 10 组、仓库检查、Tauri 优化构建通过。根 Rust 功能、实服在线玩家与游戏内状态沿用前轮证据范围。GitHub 推送和 Release 暂停。

## 2026-11-25 客户端与服主端导航、服务器空状态

主仓 `main` 产品提交 `40f7c3610ef346637e26a30698ae40675990881c`。两种模式共用 React 顶栏导航和套件管理入口。服主端服务器库提供双卡片与 36 CSS 像素目录栏，复用现有系统选择、识别及登记流程。当前服的侧栏为仪表盘、控制台、模组插件、玩家管理、备份恢复。工作台设置和服务日志从仪表盘进入。玩家管理使用现有控制台命令查询在线玩家，实时列表及管理操作属于后续功能阶段。无在途派工或未提交产品改动。

- 本地试用目录 `<workspace>-suite-validation/server-workspace-ui-final/`。启动器 `YLMCL.exe` SHA-256 `37c9f5b181e88fbe07f21a4b2de000b23f0016b3941c1dab42ec04ac00323eb7`，签名套件 `YLMCL-Server-Suite.zip` SHA-256 `06c32935b3265056f6add61d78d9ed6984cb90d6b2da88f8cedc106293ae0df6`。GitHub 推送与 Release 继续暂停。
- 优化构建、前端 120 项、独立 Tauri 11 项、浏览器脚本 9 组和仓库检查通过。最终配对的真窗 `window-98IYhg` 验证三档宽度、导入、旧包升级、服务器登记保留和十次模式往返。真实目录验收使用同一签名 ZIP，配对上一个构建的真窗 `<workspace>-suite-validation/server-workspace-ui/window-RiXlkn/` 通过原版、Paper、Modrinth 和 CurseForge 查询。Paper 在线请求偶发失败及切换租约边界见 [F46](FAILURES.md#f46--paper-在线目录响应慢时套件无法立即停用)。根 Rust 与游戏内业务沿用前轮证据范围。

## 2026-11-25 服主目录响应修复

主仓 `main` 产品提交 `52e7c5607593a1b53c8120e4e86ce959cf530762`。新建服务端的目录读取在页面内处理等待、错误、并发与续页。搜索和发行版仅合并正在执行的相同查询，版本清单在套件页面会话内复用。修复 [F45](FAILURES.md#f45--服主控制台等待热门整合包时吞掉点击切换来源后仍显示旧来源)。无在途派工或未提交产品改动，其他候选和待办见下。

- 本地签名包 `<workspace>-suite-validation/catalog-navigation-final/YLMCL-Server-Suite.zip`，SHA-256 `79cd252e6a4c362480faadbf0f7ee14881877933bb63c413be2fc3e479330284`。沿用下方 `suite-switch-final/YLMCL.exe` 和配对管理器二进制。用户在「套件管理 → 安装其他版本」选择新包升级。
- Windows 真窗 `window-XGcxgw` 通过签名安装、受控乱序目录回执、Modrinth 搜索与文件选择、CurseForge 的 ATM10 发行版、玩家与控制台往返。独立数据 `window-O7UjMZ` 通过上一签名包向新包切换及服务器登记保留。真实查询中五次返回的第二帧回调中位数 10.5 毫秒，样本在 `window-ZyDigG/navigation-timing.json`。三个目录均在本次签名包旁。仓库级检查通过。本次改动范围为套件页面及回归脚本，未重跑根 Rust、React、独立 Tauri 全套测试或游戏内验收。

## 2026-11-25 服主目录交互核查

主仓 `main`，审查基线 `dded11c728fee4a04394b28c0f38cfa988f23f87`，产品提交 `f9949609da9f88eb30a664ff6691e206c5a90dab`。用下方「套件停用与换版」交付的 EXE 与签名 ZIP、独立 WebView2 窗口和真实 Modrinth 查询复现 [F45](FAILURES.md#f45--服主控制台等待热门整合包时吞掉点击切换来源后仍显示旧来源)。问题落在套件 JavaScript 的通用按钮处理器。玩家侧为 React/Tauri/Rust，套件页面为独立 HTML/CSS/JavaScript，整合包搜索复用宿主 AppService。待修复目录等待期间的导航、改搜、切源与过期响应处理，并补覆盖请求在途点击的回归。本轮为核查，只记录证据，未改产品代码，无在途派工。其余工作树与未完验收见下。

## 2026-11-24 套件停用与换版

主仓 `main` 产品代码 `f9949609da9f88eb30a664ff6691e206c5a90dab`。玩家侧「服主控制台」旁的齿轮直接进入套件管理。已运行的新版管理器在空闲时响应退出，宿主确认进程退出后切换或移除安装指针。运行中的 JVM、待执行维护和正在执行的套件操作保留并提示原因。上一版管理器已经运行时，由新版宿主在当前页面等待其空闲退出。停用保留登记、世界、备份和已安装程序。当前无在途派工或未提交产品改动。

- 本机交付目录 `<workspace>-suite-validation/suite-switch-final/`。启动器 `YLMCL.exe` SHA-256 `95e5cff2d3552631db5948c29e9be6d30c1fe2ce0c57b26c2f72a52e35ac3bfc`。配套签名包 `YLMCL-Server-Suite.zip` SHA-256 `ff79f87e0305e3deeaacaa927c337de39361b442a1cf442151627505876eaa3e`。GitHub 推送与 Release 仍暂停。
- Windows 真窗完整回归 `window-BzSDXB` 覆盖签名、直接进入管理页、空闲停用、换版、服务器登记保留与往返切换。聚焦回归 `window-1Mhf34/suite-lifecycle.json` 复测使用中的上一版，点击停用新版至回执实测 134 毫秒，上一版自动退出并续装实测 60.139 秒，目录均位于上述验证根。套件原生 JVM 回归 `suite-test-K0aLjE` 核对运行中 JVM、待执行维护以及备份恢复。受影响 Rust 测试 3 项和 Clippy、前端 120 项、独立 Tauri 11 项、Windows 优化构建及仓库检查通过。

## 2026-11-24 服务端创建目录与社区整合包

主仓 `main` 新建流程 `ee1363b07ff6a4545a1d3bfea56bacaed97d2035`，兼容预装服务端与配对清单 `c32562c70784e12817e32ad1924c4d1d23c0d3a8`。交付目录 `<workspace>-suite-validation/server-catalog-final/`。启动器 `YLMCL.exe` SHA-256 `60edc4ed85ddace59e0a5baf99700cd1f20be064cc5d36fde7b5b90ee2a5fb3b`，配对套件 `YLMCL-Server-Suite.zip` SHA-256 `a179f885971a102bc12a2c13a1c8194bf38895c7d926cbf63e3496a765e60233`。原版、Paper 与社区整合包由新建页选择，托管目录自动生成，Java 沿用本机检测与自动获取。已有服务端通过系统目录选择器接入。

- Modrinth 浏览筛选声明支持服务端的项目。按 `.mrpack` 选取服务端所需依赖，应用通用和服务端覆盖。CurseForge 解析作者发行版关联的服务端 ZIP，内容受 API 凭据、授权下载状态和文件校验约束。支持可识别的预装 JAR、ServerPackCreator 变量配置和配套发行版中的加载器清单。需准备加载器时使用 Fabric、Forge、NeoForge 官方安装器，Windows JVM 采用其生成的启动文件。
- 受影响 Rust 包 444 项、Clippy、Tauri 11 项、前端 120 项、Windows 优化构建、仓库检查、套件原生业务回归及签名包真窗回归通过。实际真窗选择原版、Paper 与 Smooth Server 的 Minecraft 1.21.1 版本。CurseForge 实际返回 All the Mods 10 的 17 条带服务端文件的发行版。最终截图和元数据在 `<workspace>-suite-validation/window-Av9ZO8/`，进程与备份回归在 `suite-test-XJrmHO/`。无并行派工或远端发布动作。
- Modrinth 的 Smooth Server 1.21.1 实际下载 16 个服务端模组、安装 Fabric 0.19.5，启动到 EULA 提示。安装回执和运行日志在 `<workspace>-suite-validation/catalog-fabric-live/`。
- CurseForge 的 Create+ 发行版通过最终桌面构建完整安装并登记，回执在 `<workspace>-suite-validation/window-nFrgg0/creation-result.json`。独立回归核对作者的 Forge 36.2.0、62 个库 JAR 与 14 个模组。Java 8u512 使用套件启动及作者原有参数均复现 `ManifestEntryVerifier` 兼容错误，见 [F43](FAILURES.md#f43--curseforge-的预装服务端-zip-不一定单独声明加载器版本)。实机游戏内进服仍待验证。

## 2026-11-23 命令方块服主控制台，本地试用

主仓 `main` 已集成独立套件与桌面宿主 `99f6a6b12eacdbcb21ae428a1fd4d9c525e302f2`、每服维护模板与管理工具 `b52e77185699f202993f210c0886202db8aa8210`、命令方块与共用主题 `3d327ad54b7d45a43667d3e9cdc02fa560977d9b`。主控实施与集成。OMP 文本任务已终止，无待合并分支、在途派工或未提交产品改动。下方发布树、候选和玩家侧待办继续保留。按用户指示，GitHub 推送与 Release 保持暂停。

- **本机交付**　`<workspace>-suite-validation/command-block-preview/YLMCL.exe`（SHA-256 `0c196711896382b2e6258e104c4c8742774333e2cf3e6149bb92358ca9e6d12c`）与同目录可选 `YLMCL-Server-Suite.zip`（`85df982fba4aabfb4a7576a47a2416b9e5644eeab1bc7a9732421b6b7501526c`）。启动器侧栏进入服主控制台，选择该签名 ZIP 安装。两者使用本机测试发布密钥配对。线上分发与生产签名信任根待落实。
- **复验入口**　套件程序用 `cargo build -p ylmcl-server-suite --release --locked`。在已配置对应 Ed25519 公钥 `YLMCL_SUITE_PUBLIC_KEY` 的环境中，从 `frontend/` 运行 `pnpm native:build`，在仓库根用 `node scripts/pack-server-suite.mjs <套件exe> <私钥PEM路径> <新包路径>` 打包。密钥和试服数据留在仓库外。独立 JVM 与桌面回归分别见[真进程测试](../scripts/server-suite-smoke.mjs)和[真窗测试](../scripts/server-suite-window-smoke.mjs)。
- **工作流**　可接入目录或新建原版和 Paper，管理 JVM、日志与命令，停服备份到独立位置并校验后恢复到新目录。插件和配置草稿支持预检、维护模板、定时执行和记录。测试副本单独绑定本机端口，按文件与正式服基线比对后推广。每服保存关联客户端、快捷命令、概览模块顺序和备注，支持导出交接说明、查询插件声明的命令、手动诊断和保留数据的解除管理。
- **真窗和视觉**　玩家侧与服主侧从同一 CSS 定义取得字号、表面颜色、强调色、侧栏与标题栏尺寸。服主入口、安装页、侧栏和概览采用有来源的原版命令方块。Windows 真窗安装验证覆盖错误签名、截断包与有效包。测过六种生物群系的明暗共十二组、1280×820 及 900×620、十次往返切换后恢复控制台和输入草稿。使用真实 Paper 目录所得截图在 `<workspace>-suite-validation/window-kxFOHr/`。
- **业务证据**　隔离 JVM 回归在 `<workspace>-suite-validation/suite-test-f5HzIJ/`，覆盖并发归属、重启、缺依赖和配置冲突前置拒绝、损坏备份拒绝恢复、排期、两台 JVM 并行时推广所选变更后保留正式服新增数据。原版 1.21.1 与 Paper 1.21.1 build 133 的官方 JAR 都启动到 EULA 提示，备份和恢复分别核对 35、111 个文件。Paper 加载日志识别 Chunky 1.4.36 和更新后的 1.4.40，控制台均记录未就绪。原始记录在 `official-9wFBSf/`、`chunky-PpvuKe/`。客户端联动真窗把本机地址、端口交给已关联的客户端探针 JVM，见 `window-Ft8ZOi/paired-report.json`。这些证据均在上述 A 盘验收目录下。
- **检查与剩余验收**　根 Rust 828 项、工作区 Clippy、前端 120 项、独立 Tauri 11 项、九组浏览器脚本、仓库检查、优化构建及套件原生用例通过。根 Rust 复测曾有一次慢速下载回归的写入等待超时，单项及全工作区再次运行均通过；长目标目录在编译 ring 时遇到 MSVC D8050，完整验证使用短目标目录。真实玩家进入世界、物品与插件效果、保存退出以及还原后游戏内复核仍待有授权的测试服验收。接入脚本目前可盘点，启动目标为 JAR。当前保留所有已完成的备份，固定备份与自动保留策略、真实断电恢复及外部数据库一致性均未验收。

- **玩家模式开销**　命令方块最终 EXE 对照 v0.2.0-beta.1，在同一台 Windows 机器分组启动，每种状态五次完整七进程采样。首次绘制后约四秒，旧版、未装套件的新版、装套件后只开玩家模式的整组私有工作集中位数依次为 114.66、116.62、116.83 MiB，范围为 114.14–117.32、114.16–118.42、113.13–117.38 MiB；十五次管理器计数均为零。对应首绘中位数约 1007、949、940 ms。原始报告 `<workspace>-suite-validation/memory-8300f573b0014419aac8e3a8fe7ad096/comparison.json`。另在上一工程工件以运行中的探针 JVM 和 240 条日志测得查看日志、切回玩家、最小化约 46 秒后整组中位数 232.57、236.11、46.07 MiB，见 `window-fF3fb2/active-measurement.json`。这组短时采样不能证明长期内存平台，尚待长时服主负载测试。

## 2026-11-23 服务端套件计划交付

主仓 `main`，玩家桌面产品基线 `144c45753cfaf511a7aada430bad0f04e33eed13`（v0.2.0-beta.1）。[服主控制台实施计划](../docs/SERVER-SUITE-PLAN.md)交由用户安排 GPT‑6.2 Sol 从 E0 开工，主控负责工程复核、正式前端与集成验收。此阶段仅交付方案，尚无套件工件、工程派工或实服验证。下列 Java 与玩家侧待办继续保留。

已有发布准备树 `workspaces/publish-v0.2.0-beta.1` 的分支为 `codex/publish-v0.2.0-beta.1`，本地提交 `d18e2f0`。按用户指示已停止 GitHub 发布检查，远端 Release 状态未确认。该树与套件计划分开维护。

2026-11-22 收尾，主仓 `main`。常驻内存改动 `1089437f251851f762f0f8c01efc7d1395d3b051`，左下人物跟随修复 `0f305935060b3fbd5c543e50001b9f4b34239c9a`。前序代码 `6fe6a3f`。本次无在途派工或未提交产品改动。

- 同机同配置 WebView2 私有工作集，空首页 144.1 → 139.6 MiB，192 条含 48 MiB 正文的合成成功历史使宿主从 57.5 → 8.4 MiB。浏览模组返回首页后最小化约 45 秒，整组从 149.0 → 23.0 MiB。样本与提交量口径见[常驻内存补测](../docs/archive/verification/CODE-REVIEW-2026-11-19.md#桌面常驻内存补测)。普通下载检查点落盘失败时仍保留可等待的结果。
- 默认设置、系统或应用减少动态、最小化恢复以及 WebGL 上下文恢复五类状态中，Windows 真窗鼠标移到两侧时人物分别转头，两种姿态的裁图与修改前默认设置逐字节相同。背景人物在弹窗期间暂停，关闭后继续跟随。浏览器回归确认鼠标静止后连续 12 帧没有人物绘制调用。原始窗口记录 `target/player-player-final.json` 与 `target/screens/player-player-*.png`。
- 根 Rust 828 项及 Clippy、前端 120 项、独立 Tauri 11 项、浏览器 9 组与仓库检查通过。本次未重测完整游戏启动、进入世界与保存退出。Windows 优化构建 19,380,736 字节，路径 `%LOCALAPPDATA%/YLMCL/dev-builds/253e5e983310d7cb85b207fe566f2cf9de94871c436496a3dc940e328c2d0af1/ylmcl-desktop.exe`。

## 上轮深度审查

2026-11-19，主仓 `main` 审查与优化提交 `6fe6a3f72f9195f745e21821226c727bd8aafaef`，基线 `986f660`。已修复跨窗口任务代次、首次扫描及版本池登记竞争，优化封面查询、分类、归档索引与资源续页。服务端套件建议同仓独立产物先交付，待独立开服与备份恢复通过后再接入。详见[审查结果与测量口径](../docs/archive/verification/CODE-REVIEW-2026-11-19.md)。无未提交产品改动。服务端文本复核由主控完成，未采用外部审查会话的结论。

- Windows WebView2 同机热缓存五轮中位数，16 个实例封面查询从 591.7 ms 降至 93.1 ms，返回值全部相同。GTNH 实例行及真实 Modrinth 资源行截图逐字节一致。GTNH 压缩包文件名索引的存活分配减少 1,651,225 字节。原始记录位于当前树 `target/audit-*` 及 `target/screens/audit-*.png`。
- 根 Rust 工作区 826 项和 Clippy、前端 120 项、独立 Tauri 11 项、浏览器 8 组与仓库检查通过。本轮没有重做真实账号授权、全流程游戏安装与进世界验收。最终工件为 `%LOCALAPPDATA%/YLMCL/dev-builds/679bcb135353addf97c1cca05e52c949e7e15f974b5dc5f59e98fd579fe1baad/ylmcl-desktop.exe`。

## 上轮实例与版本原图

2026-11-19，主仓 `main` 代码 `0cafcbc1b7f8e9408ce01572691de0e096812d08`，基线 `8f0d2b7`。实例库与首页使用整合包原图或对应加载器的原图，原版目录使用库存方块图。原图出处见[素材清单](../frontend/src/assets/covers/SOURCES.md)。无在途派工或未提交产品改动。

- 导入时读取包内封面、Prism/MultiMC 的 `iconKey` 以及已知覆盖目录。Modrinth 与 CurseForge 支持按原包文件身份查找项目封面。已有实例支持 PCL、KubeJS 等目录，玩家自选封面优先。无法确认资源来源时使用加载器封面。
- 本机另外为六份旧实例补入了已核对的原图，只写入各自的启动器封面缓存。使用实际版本池和独立配置启动新版 Windows WebView2 后，16 个条目中 11 个整合包实例显示了可解码的整合包封面。四类原版方块均与来源 PNG 逐像素一致。报告在 `target/covers-window.json`，截图在 `target/screens/originals-*.png`。未在此次实机验证中重新安装或启动整合包进入世界。
- 受影响 Rust app 375 项与 Clippy、前端 120 项、独立 Tauri 11 项和浏览器 8 组通过。桌面工件位于 `%LOCALAPPDATA%/YLMCL/dev-builds/d501e75cd5e0beefe9a68c6538dbb0e0cab7672027c1d99896a50b13ae26c1de/ylmcl-desktop.exe`，目录名为 SHA-256。

## 上轮下载中心双来源与标签

2026-11-18，主仓 `main` 代码 `94094bc31c69281e374cada27e96bc98cb3b8472`，基线 `7381b55`。五类社区资源支持「全部」来源、独立分页和分来源重试。条目与详情显示平台分类，原版目录按最新、正式、快照与历史版本使用四种方块。无在途派工或未提交产品改动。

- Windows WebView2 实际显示 Modrinth、CurseForge 交错的模组与中文标签，核对四类版本图标。受影响的 Rust app 与 contract 共 432 项测试和 Clippy、前端 120 项、独立 Tauri 11 项、浏览器 8 组通过。实机覆盖浏览，安装路径本轮使用浏览器 IPC 桩回归。
- 桌面工件位于 `%LOCALAPPDATA%/YLMCL/dev-builds/35549095293fd8aee873217c6089ef926260a7d50c132ace7c12a53d3beda2a1/ylmcl-desktop.exe`，目录名为 SHA-256。当前树 `target/mixed-window.json` 与 `target/screens/mixed-*.png` 保存本次窗口结果。

## 上轮下载中心滚动修复

2026-11-18，主仓 `main`，代码 `64b12523224245161157b89b4f4d04d9f3a44dcc`，基线 `aac251b`。本轮在主树修复下载中心滚动与社区资源续页，无在途派工或未提交产品改动。

- Windows 普通用户 WebView2 窗口滚动真实 Modrinth 模组，列表从 20 项自动增至 80 项。窗口高 820 CSS 像素，标题栏、侧栏、分类位置稳定，进入详情及切换下载任务再返回均恢复滚动位置。旧版复现见 [F35](FAILURES.md#f35--下载中心滚到列表末尾时整个桌面窗口继续滚动)。
- 前端 120 项、preview 与 native 构建、独立 Tauri 11 项、8 组浏览器脚本和仓库检查通过。浏览器回归覆盖 1280×820、900×620、390×740 的提前续页、网络失败重试、切换来源和末页边界。真实线上验证使用 Modrinth，CurseForge 使用 IPC 桩。根 Rust 本轮未改动或重跑。
- 当前桌面工件 SHA-256 为 `009942621f1e2d44748f049b29d1774c7e7d9278d482a619e7a7e637d0a50d81`，位于 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。前后窗口的测量、截图与检查日志在 `<workspace>-resource-scroll-20261118/`。

## 上轮界面重构

代码 `02f96b22b242566576681f73958184350b4ceaaf`，基线 `328fd2f`。

- 当前实例、安装或启动按钮和启动身份位于河谷主视觉中。首页切换实例时同时更新资源入口的适配目标。实例库将版本池、搜索、收藏与本机目录工具分组。下载分类共用物品图标，外观支持六种生物群系的可视选择。
- 前端 120 项、preview 和 native 构建、8 组浏览器脚本及独立 Tauri 11 项通过。本轮没有修改或重跑根 Rust 工作区。Windows 普通用户 WebView2 窗口核对 1280×820 和 900×620，使用隔离数据验证本地文件传输校验、中文 UTF-8 ZIP 导入安装、收藏、Mod 启停、导出、Java 17 样本启动退出及日志。首页进入当前实例材质包分类，Modrinth 实际返回 20 项。游戏内验收仍见下方。
- 当轮桌面工件 SHA-256 为 `cd53056286104e9b27f4327cef8b32fd5e3afa7669234e1da330fcc48c425f01`。检查日志、截图、原生工件信息和两次窗口业务报告在 `<workspace>-design-20261118/02f96b2/`。

## 已集成基线与候选

- 已集成 `055ddbea33f6b77595ce7214be1c7ebd39f4b686`。桌面实例库默认显示全部实例，普通扫描限已知目录。真实 Windows 窗口核对 18 条本机记录、ATM10 的 479 个 Mod 和 Java 17/21/25。隔离实例完成 ZIP 导入安装、Mod 启停、导出、样本 JVM 启动和真实 Modrinth 资源包安装。
- 上述代码当轮通过受影响 Rust 包 526 项、独立 Tauri 11 项、前端 120 项及浏览器回归 8 条。工件 SHA-256 为 `6d5228e82a370055c7f68bdcfb204832c62b7ec58b96b9db28aebb17dc438ba9`，位置为 `%LOCALAPPDATA%/YLMCL/dev-builds/<SHA256>/ylmcl-desktop.exe`。实机证据在 `<workspace>-ui-polish-2026-11-17/function-audit/`。
- 旧候选 `codex/leader-pack-auth` 位于 `workspaces/ylmcl-pack-auth`，停在 `0b5b028`。此前全仓 44 项修复已集成，见[修复与验收](../docs/archive/verification/CODE-REVIEW-2026-11-16.md#修复与验收)。需要旧工件、数据备份位置或逐次验证时，运行 `git show 64f710c:agents/CURRENT.md`。

## 剩余产品工作

1. Java J3 余项是 NeoForge 代表发布线和安装器 Java 缺失时的在线补齐实机验证。J5 继续覆盖 Java 8/16/21/25 实装、下载中断恢复、设置切换和代表性加载器组合。Java 16 有 JDK 16.0.2+7 目录证据。具体边界见 [Java 管理](../docs/JAVA-MANAGEMENT.md)。
2. 实机补验桌面「下载并启动」的冷在线下载、Windows 注册安装的隔离卸载、原版与真实整合包启动（含 GTNH Java 25）。进入世界与保存退出由用户操作游戏窗口。
3. 真人微软账号授权、CurseForge 凭据及其余在线资源类型的实装仍待分别验收。
4. 未标记编码的 GBK ZIP 中文路径兼容问题见 [F34](FAILURES.md#f34--未标记编码的-gbk-整合包路径与版本-json-的中文-id-不一致)。
