# YLMCL 全栈技术精进路线图

2026-11-29 · 第一阶段研究。建议把**每次打开启动器、查看大型整合包、安装和退出游戏所必需的工作量**作为性能选型的第一依据。让每一层少做工作、尽早交还控制权，也让玩家知道一次 Java 选择的原因、发生中断后哪些数据已经保存。下文给出可保留的架构、14 项候选与淘汰条件，以及两条真实 CLI 入口的本轮测量。

## 研究基线

以主仓 `main` 的 `de23eb63705b7e4c1c48a30acfc2117be2f5134e` 为提交基线，最近产品提交为 `bea879b3cb632f49df8033e5f4693660f80d081a`。接手时另有 32 份已跟踪文件改动和 2 个新文件。本次阅读了这些差异，文中以“工作树候选”标明。现有工具为当时的 330 份输入算出的桌面源码指纹为 `ed6f86b63850bb88ec50699402ac755f5cab6dea0dd9fa3ee11eb3d396ed600d`。该值用于识别本次观察的输入范围。产品阶段与已交付工件见[产品路线](ROADMAP.md)和[主仓交接](../agents/CURRENT.md)。

| 从用户动作追到最终事实 | 当前执行路径与所有者 |
| --- | --- |
| 浏览版本、导入整合包、安装 | React Gateway 或 CLI 进入 AppService。来源模块解释 Mojang、Fabric、Forge、Modrinth 等元数据，整合包适配器解释 Prism、packwiz 等外部格式。core 的 VersionGraph、LoaderRegistry 和计划固定输入。download 处理来源预算、校验缓存与续传，orchestrator 有界并发准备并协调存储事务、natives 和最终收据。Job 持有执行结果，tasks 保存配方和恢复事实。显示事件可以采样。[版本计划](../crates/ylmcl-core/src/install_plan.rs) · [导入入口](../crates/ylmcl-app/src/modpack.rs) · [安装编排](../crates/ylmcl-orchestrator/src/lib.rs) · [任务记录](../crates/ylmcl-app/src/tasks.rs) |
| 选择账号、补齐 Java、启动与退出 | 账号索引有持久代次，刷新请求单飞，Windows 用户级 DPAPI 保存刷新凭据，短期游戏令牌留在内存。安装器与游戏分别选 Java。AppService 的 runtime 以游戏目录协调租约、子进程与日志。桌面壳观测 JVM 的可见窗口，按偏好回收 WebView，最后一场游戏退出后恢复路由。[认证](../crates/ylmcl-app/src/auth_service.rs) · [凭据](../crates/ylmcl-app/src/credentials.rs) · [运行会话](../crates/ylmcl-app/src/runtime.rs) · [窗口交接](../frontend/src-tauri/src/window_memory.rs) |
| 在任务页、实例库和游戏间往返 | CLI/Tauri 消费同一 AppService，Rust contract 定义传输形状。桌面使用命令、Channel 和变更通知。React 持有展示与选择草稿，按需读取活跃摘要、历史和详情。启动进度已有 Zustand 按实例订阅，实例清单仍有基于 useSyncExternalStore 的独立实现。人物场景按需请求帧，本地 Mod 列表已有 TanStack Virtual。[启动进度](../frontend/src/lib/launchProgress.ts) · [实例清单](../frontend/src/lib/nativeInstanceStore.ts) · [事件桥](../frontend/src-tauri/src/service.rs) · [人物场景](../frontend/src/lib/vanilla26/scene.ts) |
| 开服、维护配置、做快照和恢复 | 同窗按需加载签名套件的 HTML/CSS/JS。宿主和 CLI 通过命名管道找管理器，管理器持有服务器 JVM、维护草稿、日志游标和快照。局部恢复重验计划令牌、先暂存并校验、保存恢复前快照，再逐单元发布。玩家模式可以完全不启动管理器。[宿主桥接](../frontend/src/components/ServerConsoleHost.tsx) · [进程间协议](../crates/ylmcl-suite-ipc/src/lib.rs) · [套件服务](../crates/ylmcl-server-suite/src/service.rs) · [恢复](../crates/ylmcl-server-suite/src/rollback.rs) |

本轮用两个锁定工作区的离线 Cargo metadata 核对了直接依赖。根有 9 个成员，独立桌面壳直接引用 app、contract、storage、suite-ipc 四个本仓包。桌面、CLI、套件管理器三个二进制入口都已注册 mimalloc。工作树候选又涉及下载任务的 Zustand 订阅、封面协议、JAR 查找、文件哈希读取、来源字节计量和快照复用校验。这些候选需要以其最后提交和实测单独评定。[根工作区](../Cargo.toml) · [桌面构建](../frontend/src-tauri/Cargo.toml) · [桌面](../frontend/src-tauri/src/main.rs) · [CLI](../crates/ylmcl-cli/src/main.rs) · [管理器](../crates/ylmcl-server-suite/src/main.rs)

## 两条读路径的性能基线

在隔离目录编译并运行当前工作树的 release CLI。用了两批独立生成的夹具。每批每种条件启动 **12 个新进程**，轮换组内顺序，预热文件缓存。历史组每次都只查询空的实例列表并返回相同的 17 字节。Mod 组核对每个文件都生成唯一行并读出 Fabric 声明。计时包含进程创建、AppService 初始化、命令执行与输出传输。两批均在同一台 Windows 机器上完成。[原始逐轮数据、输入规模与工件 SHA](research/cli-read-baseline-2026-11-29.json) · [独立复现脚本](research/measure-cli-reads.mjs)

| 命令与负载 | 首批中位数 | 复测中位数 | 全部 24 次范围 |
| --- | ---: | ---: | ---: |
| 查询实例，0 条任务历史 | 36.9 ms | 35.7 ms | 32.0–41.2 ms |
| 查询实例，192 条成功历史，结果正文为空串 | 58.0 ms | 57.4 ms | 52.3–66.7 ms |
| 查询实例，同样 192 条，每条增加 256 KiB 正文，共 48 MiB | 66.1 ms | 66.4 ms | 60.1–71.7 ms |
| 查询本地 Mod，0 个 JAR | 37.9 ms | 35.7 ms | 34.2–42.1 ms |
| 查询本地 Mod，64 个合成 JAR | 48.7 ms | 47.5 ms | 44.6–56.8 ms |
| 查询本地 Mod，512 个合成 JAR | 122.3 ms | 121.6 ms | 113.9–162.2 ms |

**历史记录的文件数和正文大小值得分开优化。** 在这个热缓存样本中，从空历史增加到 192 个小记录时，两批中位数分别增加 21.1 和 21.7 ms。保持文件数和其他字段相同，再增加 48 MiB 正文，分别另增 8.1 和 9.0 ms。因此先分别量文件枚举、打开和解码。正文解析成本只占这条路径的一部分。

**Mod 首屏要跨过后端枚举和输出两道成本。** 512 行的 CLI 比空列表多用 84.5 和 85.9 ms，并输出 264,102 字节 JSON。样本是 512 份内容相同、各有一份 Fabric 元数据和 128 个小资源条目的合成 JAR，已包含未提交的 ZIP 查找与 Mod 并发候选。这个差额包含目录读取、元数据处理、列表构造、序列化与输出等因素。下一项实验应使用实际大型包，在真窗分别测 Rust 列表就绪、IPC 到达和第一屏能操作的时刻。[列表所有者](../crates/ylmcl-app/src/mods.rs) · [桌面消费者](../frontend/src/components/NativeVersionMods.tsx)

## 各模块的性能取舍

| 模块 | 优先除去的工作或待验证假设 | 同时观察的指标与约束 |
| --- | --- | --- |
| core、Java 与账号 | 启动已有一次性 LaunchPlan 并传给后续准备。先计继承文档实际读取、Java 实探与认证刷新次数，优先复用同一次操作的解析结果和已有凭据刷新单飞。只有逐操作剖析显示 Value 克隆占主要开销，才比较已知字段的借用或薄类型投影。 | 点击到 JVM 创建、元数据读次数、JVM 探针子进程数、临时分配。命令参数、兼容选择与凭据有效期应等价。[启动实现](../crates/ylmcl-app/src/runtime.rs) · [需求解析](../crates/ylmcl-core/src/launch.rs) |
| app、历史与本地 Mod | 比较摘要优先读取、会话内有界缓存和首批行先返回。用负载分别判定少打开文件、少解析正文、少传字段哪一项更值钱。 | 首个按钮可操作时间、完整搜索时间、历史详情读取、输出字节、峰值内存。文件由外部替换后，受管操作仍核对真实文件。 |
| download 与 orchestrator | 在来源总限速、暖缓存、实际冷装分别计网络许可等待、缓存命中、校验、发布。优先减少重复读取和等待，验证是否值得调整已就绪文件的准备窗口。 | 完整安装吞吐、每个有效字节消耗的 CPU、取消到停止 I/O 的尾延迟，以及最终校验与收据。 |
| storage 与服主快照 | 为未变文件明确哪些校验与同步维持恢复保证，再比较文件复用、CoW、物理复制对停服时间和可恢复空间的影响。 | 读写字节、物理新增空间、停服时长、恢复时长。恢复副本能独立修改。 |
| Tauri、React 与图形 | 对大列表量序列化字节和首批行，对活跃任务量每批事件、无关订阅回调与 React 提交，对人物量空闲与输入后的实际绘制。 | 输入到可操作、每帧耗时、空闲 CPU/唤醒次数、窗口重建与焦点。安装真相继续来自 Rust。 |
| 服主控制台与运行时 | 管理器已有有界显示尾部、原始日志文件与按代游标。用高输出 JVM 比较跟随、暂停跟随、选区和隐藏控制台时实际读取与渲染的行数。 | 日志写盘完整性、每秒 CPU、积压、切回后可见最新行的延迟。玩家模式管理器数应为零。[管理器日志](../crates/ylmcl-server-suite/src/runtime.rs) · [套件虚拟列表](../server-suite-ui/virtual-list.js) |
| 分配器与编译链 | 将宿主堆和 WebView、JVM 分开归因。CPU 已成瓶颈后才做单因素的分配器、release profile 或 PGO 对照。 | 宿主私有提交、整组私有工作集、重激活缺页、包体、启动与安装墙钟时间，兼顾构建维护成本。 |

## 优先级与投入

P0 对应下一轮最值得取得的证据，P1 可作为独立小改造，P2 在相应工作负载上做对照，P3 留给有明确瓶颈时再选。成本是单人完成首个可判定实验的粗估人日，完整推广另计。成熟度描述可借用的技术或方法，收益均需在 YLMCL 上验证。

| 优先级 | 方向 | 实际价值 | 技术成熟度 | 首试成本 | 决策依据 |
| --- | --- | --- | --- | --- | --- |
| P0 | 从点击到可操作的时间线 | 高，为各模块降耗定位关键路径 | 成熟的本地追踪工具 | 1–3 | 定位启动与大型包列表中最长的可干预等待 |
| P0 | Java 与加载器的选择依据 | 高，直接服务当前兼容主线 | 现有解析器可扩展 | 2–4 | 同一组合能解释安装器和游戏各用了哪条规则 |
| P0 | 跨提交点的中断恢复 | 高，保护实例和世界 | 成熟的故障注入方法 | 3–5 | 每个中断点重开两次后，数据与收据均自洽 |
| P1 | 历史任务的启动读取 | 高历史量用户受益 | 成熟的选择性反序列化 | 1–3 | 首屏和首次打开历史的总体验改善 |
| P1 | Mod 首批可用与元数据按需读取 | 大型包价值高，已有规模成本样本 | 虚拟化成熟，投影策略待验 | 2–4 | 首批可操作更早，搜索与文件操作仍准确 |
| P1 | 重开后识别正确的 JVM | 高，集中在宿主意外退出 | 稳定的 Windows API | 1–3 | 能识别复用 PID，权限未知时仍保守 |
| P1 | 主程序与套件分别绑定构建输入 | 高，防止验错工件 | 成熟的构建溯源方法 | 1–2 | 单改套件 UI 能识别受影响的交付物 |
| P1 | WebView 重建后的操作连续性 | 中高，高频桌面交互 | 原生 Web/React 能力成熟 | 2–4 | 玩家回到同一筛选、列表锚点和键盘位置 |
| P1 | 中文旧整合包的文件名解释 | 对已有失败样本价值高 | ZIP 标准成熟，历史样本有歧义 | 2–4 | 消除 F34 的已知歧义，合法包集逐项等价 |
| P2 | Rust 到 TypeScript 的类型校验 | 中高，随接口变更积累 | 工具成熟，映射需逐项验证 | 1–3 | 一条真实契约变更能在构建期被消费者发现 |
| P2 | 公开版本目录的 HTTP 重验证 | 中，慢网和重开受益 | HTTP 标准成熟，取决于来源 | 2–4 | 原站请求、响应体字节或等待下降，来源语义正确 |
| P2 | 下载、哈希和交互争用磁盘 | 混合负载可能较高 | 调度原语成熟，策略待测 | 2–4 | 取消和交互尾延迟改善，完整安装代价可接受 |
| P2 | 备份可读性与恢复演练 | 高，集中在长期存档服主 | 校验成熟，分块存储成本较高 | 2–4 | 能定位损坏代次、验证可用副本与玩家数据 |
| P3 | 分配器与编译配置对照 | 条件性，取决于 CPU 或内存归因 | 分配器、Cargo profile 与 PGO 成熟 | 2–5 | 未参与调优的真实负载也能获益 |

## 三项优先研究

### 1. 让启动器解释它为什么选这套 Java

安装计划的 `JavaRequirement` 记录一个主版本，历史启动路径还会沿继承链收集兼容主版本。扁平化的 GTNH 2.8.4 有一条以 bootstrap 主类、基础 JAR 和精确补丁坐标共同识别的规则。安装器另有发布线要求，可显式指定、实探、缺失时补齐。现有 `LaunchReport` 已有选择结果和候选说明，值得补齐的是**要求从哪里来、哪一步将它用于本次选择**。这也给“为什么另一份也是 1.7.10 的包选择不同”一个可核查的答案。[安装计划](../crates/ylmcl-core/src/install_plan.rs) · [历史启动解析](../crates/ylmcl-core/src/launch.rs) · [候选选择](../crates/ylmcl-app/src/java.rs) · [安装器 Java](../crates/ylmcl-app/src/installer.rs) · [启动回执](../crates/ylmcl-contract/src/commands.rs)

建议先在 Java 诊断这一位消费者上试验。core 在实际选中规则时给出来源字段或匹配坐标、推荐及允许版本。AppService 补上用途、实例固定项、实际探测和选用原因。CLI 与桌面读同一结果，界面默认一句话，展开再看候选。Gradle 的 dependencyInsight 会沿已发生的解析说明选择理由，Prism 的组件顺序和 GTNH 的实际启动要求说明这类诊断在 Minecraft 中确有对象。长期成本是每条特殊规则要维护来源和一个反例，初次可只加在三个已有分支。保留安装材料清单与有效 classpath 各自的语义。[Gradle 的选择原因](https://docs.gradle.org/current/userguide/viewing_debugging_dependencies.html) · [Prism 的组件顺序](https://prismlauncher.org/wiki/help-pages/instance-version/) · [GTNH 上游 lwjgl3ify](https://github.com/GTNewHorizons/lwjgl3ify)

用普通原版、带客户端处理器的 Forge/NeoForge、GTNH 扁平档和同为 1.7.10 的普通档核对。固定输入来自上游元数据或既有独立 golden，分别比较安装器探测、传给 JVM 的实际要求、classpath 与诊断。若现有回执能完整回答某一组合，就只改善展示。只有 GTNH 证据的规则留在对应适配路径。比较安装的 merge_standard 与启动的 resolve_internal，只有两种视图应当一致的字段才提成共用的纯函数。补验仍沿 Java 主线，窗口出现、进入世界和保存退出逐项记证。[既有 5 个启动 golden 的来源](../fixtures/README.md) · [安装视图的对照测试](../crates/ylmcl-core/tests/install_plan_parity.rs) · [Java 组合验收](JAVA-MANAGEMENT.md)

### 2. 在每个会改变恢复结论的时刻中断一次

存储层已有临时文件同步、原子替换、备份、应用记录及 Committed 收据。orchestrator 配合 natives 日志，实例标记最后发布。路径由自身摘要确定的 asset object 可成批并行提交。服主端的局部恢复另有暂存目录、安全快照和回滚日志。现有测试已手造多种磁盘现场、验证幂等、打断异步任务，并验证进程退出释放租约。下一步价值在于让**真实写入顺序产生现场**，尤其是文件事务、natives 和任务结果相接的地方。[存储事务](../crates/ylmcl-storage/src/install.rs) · [编排中断测试](../crates/ylmcl-orchestrator/tests/install_orchestrator.rs) · [进程租约测试](../crates/ylmcl-storage/tests/lease_process.rs) · [F24、F37、F50](../agents/FAILURES.md)

借 SQLite 的逐点故障注入思路。先用一个旧实例、一个已有同名文件、两个新 asset 和一份 natives，在测试子进程内走正式安装入口。依次停在备份可见、应用记录写出、同批部分完成、实例标记替换、Committed 写出及 natives 收尾之间。父进程结束该隔离子进程，随后用正常入口重开两次。下一组对服主局部恢复的旧文件移走、新文件发布、日志置已提交做同样实验。预期来自预先冻结的旧/新树和字节清单，单列允许留存的已校验缓存。断言旧用户文件、未选玩家数据、恢复幂等、终态及再次运行的可用性。[SQLite 的 I/O、崩溃及复合失败测试](https://www.sqlite.org/testing.html) · [套件局部恢复](../crates/ylmcl-server-suite/src/rollback.rs)

第一步只在测试边界放命名停点，维护成本随持久协议变化。可增加一次“恢复时再次中断”。进程终止能检验发布顺序。断电还牵涉文件系统与设备缓存。当前 atomic 实现会同步临时文件，父目录同步按平台分支，Windows 分支为空，断电结论需要独立的 VM/卷实验。取消与提交若继续演化，可对现有原子阶段门单独用 Loom 枚举交错。它只能观察接入模型的同步操作。FoundationDB 为完整的确定性模拟适配了整个异步运行时，YLMCL 现阶段只需把能复演的调度选择限定在这个小模型，文件和 OS 行为留给进程级验证。[原子发布](../crates/ylmcl-storage/src/atomic.rs) · [取消阶段门](../crates/ylmcl-app/src/job.rs) · [Loom 的可见范围](https://docs.rs/loom/latest/loom/) · [FoundationDB 的模拟与真机验证](https://github.com/apple/foundationdb/blob/main/documentation/sphinx/source/testing.rst)

### 3. 把慢的那段等待归到它的所有者

现有工具已经有实例视图双动画帧探针、宿主与 WebView 子进程计数、安装阶段累计耗时，以及 JVM 窗口与退出的真窗脚本。fetch 与 stage 会重叠，累计耗时需要与整段墙钟时间分别记录。首绘回执也早于某些操作真正可用的时刻。一次等待可能来自 Java 探测、网络排队、磁盘校验、UI 主线程，或游戏自身创建窗口。把同一次请求的发出、排队、执行和显示放在一条时间线上，才能知道优化哪一端。[首绘探针](../frontend/src/lib/startupProbe.ts) · [安装计时](../crates/ylmcl-orchestrator/src/lib.rs) · [资源计量口径](../frontend/NATIVE-PERFORMANCE.md) · [窗口脚本](../scripts/game-window-reclaim.mjs)

先用可选本地记录串起“点击启动 → AppService 接收 → Java 就绪 → JVM 创建 → 可见窗口 → 退出后界面可操作”，另一条串起“选定安装 → 拿到网络许可 → 校验 → 发布 → 看见终态”。沿用已有 task_id、execution_id 和 session_id，在真正产生它们的一端关联。每个进程用单调时钟计段，UI 重建另记一次时钟起点。跨进程先靠请求/回执配对，用往返界限或共同系统时钟校准再比较绝对位置。开发时可导出 Perfetto 可读的 Chrome Trace JSON，需要区分 CPU、磁盘与缺页时再采 Windows WPR/ETW。只记阶段、相对时间、字节数与匿名操作关联，排除账号、原始命令、路径和带参数的 URL。[Perfetto 可读的追踪格式](https://perfetto.dev/docs/getting-started/other-formats) · [Windows Performance Recorder](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/windows-performance-recorder)

首个实验复用现有窗口脚本，用空历史与大历史各一次定位，再以同机交替多轮复核。让测试操作者在就绪点实际打开实例详情，记录回执与内容出现的时间。下载完成以磁盘收据和 UI 终态分别对表。若 WPR 和既有记录已能回答该问题，交付解读方法即可。任何新增埋点都要量开启和关闭的代价，并设置本地输出上限，避免追踪本身制造尾延迟。

## 可独立推进的改造

### 4. 降低成功历史给每次启动带来的成本

F39 修复后，成功任务常驻内存中只留摘要和路径，打开详情才重新取正文。但 `run → create_shell_service → AppService::new → Tasks::load` 位于桌面创建窗口之前，仍逐份 `read` 并完整反序列化历史 JSON，成功项随后丢弃正文。`download_history` 每一页还会在持有任务表锁时收集、排序全部可显示摘要，最后取最多 50 项。这是两个独立成本。前者随历史总字节增长，后者随条目数增长。历史实测曾用 192 条、每条 256 KiB 正文发现常驻问题。本次补的是共用 AppService 的 CLI 请求时间，桌面可交互首屏仍需真窗测量。[窗口建立顺序](../frontend/src-tauri/src/lib.rs) · [服务初始化](../crates/ylmcl-app/src/lib.rs) · [Tasks::load 与 download_history](../crates/ylmcl-app/src/tasks.rs) · [F39](../agents/FAILURES.md)

先比较原实现与同一份 JSON 的轻量读取。对成功记录只构造需要的字段，试用 Serde 的跳过值或借用 RawValue，避免把结果正文构造成 Value 树。仍需扫描文件字节，活跃、失败、待恢复和跨窗口持有的记录仍走原有检查。详情应重新核对任务与执行 ID，坏记录继续产生可见问题。若主要耗时在枚举与读盘，选择性解码收益会很小。若仅历史翻页慢，再比较会话内按创建时间与 ID 排序的可重建索引，允许查询期间任务变化并避免把排序锁扩展到账本写入。SQLite 索引只在实测证明目录 I/O 已经主导、并且能说明重建与跨进程失效规则时进入候选。[Serde 跳过值](https://serde.rs/ignored-any.html) · [serde_json 的借用 RawValue](https://docs.rs/serde_json/latest/serde_json/value/struct.RawValue.html)

分开控制记录数和正文大小，测 0 条、192 条大正文、数千条小正文，再混入一条待恢复记录、一条坏记录和另一进程正在写的任务。比较从宿主创建到首个可操作按钮、第一次历史翻页、点击详情、峰值私有提交量和累计读字节。复验所有原有错误与重试行为。若只是把同样的等待转嫁给用户的第一次点击，就收回该方案。

### 5. 让重开的启动器认出原来的游戏进程

运行时有存活的 Child、目录租约和会话账本。重开后，历史记录只提供游戏 PID、宿主 PID 和应用记录的启动时间。Windows 分支用 OpenProcess、GetExitCodeProcess 观察当前占用该 PID 的进程。此处的代价是 PID 被复用时可能持续阻止玩家重开实例。仓内的性能采样工具已经使用“PID 加创建时间”匹配两次观测。[运行时与会话账本](../crates/ylmcl-app/src/runtime.rs) · [计量工具的身份口径](../frontend/NATIVE-PERFORMANCE.md)

在持有真实游戏句柄时读取内核创建时间，也记录宿主的创建时间。重开后在同一个已打开的进程句柄上核对创建时间与存活状态。匹配、已退出或 PID 已复用、无法判断三类结果，分别投影到现有报告。替换记录或释放冲突前还要取得现有目录租约。旧记录缺身份或查询被拒时沿用保守结论，保持仅观察历史进程的权限。成本集中在少量平台代码、旧记录的缺省语义及 Windows 回归。用受控子进程验证真实句柄和创建时间，提供一个 PID 正确但出生时间不同的账本作为复用反例，再验双窗口和访问失败。这样无需等内核恰好自然复用同一 PID。[Microsoft GetProcessTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)

### 6. 分别回答“这份 EXE 和这份套件由什么构建”

锁文件、桌面源码指纹、暂存后的工件散列、套件逐文件 SHA-256 及 Ed25519 验签已经存在。本轮逐项把打包器实际读取的 `server-suite-ui/` 文件名交给 `isProductionPath`，9 项均在桌面指纹范围外，打包脚本本身亦在范围外，共用的 launcher-theme.css 在范围内。套件自己的签名清单仍能校验输出字节。由此可以确定同一个桌面指纹不足以绑定一轮套件 UI 验收。[桌面指纹](../frontend/scripts/candidate-fingerprint.mjs) · [套件打包输入](../scripts/pack-server-suite.mjs) · [宿主验签](../frontend/src-tauri/src/suite_install.rs)

建议保留两个制品的独立身份，在交付证据旁记录各自的输入摘要、锁文件、实际工具链、构建参数、输出 SHA，以及这次在哪一对 EXE/ZIP 上验过。套件输入从真实打包清单取得，连同公共主题、构建期图标与打包器计入。信任根只记录公钥指纹。CI 当前使用 windows-latest 和滚动 stable，可先记录实装版本，在需要重现某次交付时固定发布工具链。SLSA provenance 的输入、构建者、产物三个概念足以指导这一步。维护成本在输入描述和打包器同步，首选复用同一份清单。[现有 CI](../.github/workflows/check.yml) · [SLSA 构建溯源](https://slsa.dev/spec/v1.1/provenance) · [rustup 工具链选择](https://rust-lang.github.io/rustup/overrides.html)

以只改一个套件 JS、只改宿主代码、只改共用主题三组输入，核对实际消费者和相应的制品身份。若追求逐位可复现，再在两个干净目录构建并比较未签名有效载荷、PE、ZIP 条目时间与最终容器，分清签名或封装差异，记录尚不能复现的层。公网自动更新进入产品范围时，再评估 TUF 的元数据版本、过期与密钥轮换，连同离线策略和发布维护成本一起定。当前本地选择签名包的路径继续沿用。[可复现构建的定义](https://reproducible-builds.org/docs/definition/) · [TUF 的更新生命周期](https://theupdateframework.io/docs/overview/)

### 7. 游戏退出后回到玩家手上原来的位置

宿主已经等待可见游戏窗口，在销毁 WebView 前记住 URL fragment。实例库的查询、版本池和收藏筛选则在组件状态里。现有 Dialog 在原节点仍连接时恢复焦点。页面内部切换、对话框关闭、整个 WebView 重建是三种不同的生命周期。可以选一条真实操作检验差异，例如“筛选大型整合包 → 从键盘选中一行 → 启动 → 退回”。[窗口生命周期](../frontend/src-tauri/src/window_memory.rs) · [实例库状态](../frontend/src/pages/NativeVersionLibrary.tsx) · [焦点处理](../frontend/src/components/Dialog.tsx)

先在实例库试验保留一次窗口会话里的筛选、稳定行 ID、行内偏移及逻辑焦点，重建后按最新实例快照定位。条目消失则回到可见列表或搜索框。可先比较将少量可分享筛选写入现有路由，或将短期锚点留在宿主内存。保持业务结果、账号、表单敏感字段与恢复草稿各自的所有者。检验 900×620、宽窗、键盘、减少动态效果、窗口保留和回收两种设置，覆盖游戏早退、返回前删除条目、多个游戏相继退出。若现有路由已包含某项，就直接复用。只为实测丢失的上下文新增生命周期规则。[WAI 对焦点返回的约定](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) · [WebView2 进程模型](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model)

动画与状态管理也按此口径验收。保留按需绘制与原生对话框动画，分别观察空闲帧、指针跟随、后台暂停、上下文丢失后的重绘。进度已用 Tauri Channel 按积压在 33/66/132 ms 间合批。工作树候选正在保持摘要引用稳定并细分 Zustand 订阅。先在调试用 profiling 构建统计无关组件提交次数，在正式 WebView 测点击到内容更新，并测试积压、乱序完成、退订和重建后的权威快照。只有具体页面仍在整页重绘时，才将该消费者改成字段选择器。长期开销主要是浅比较字段遗漏，终态、失败和 Java 修订都应有独立断言。[订阅与批处理](../frontend/src-tauri/src/service.rs) · [任务观察者](../frontend/src/lib/nativeDownloadTasks.ts) · [React Profiler](https://react.dev/reference/react/Profiler) · [Tauri Channel](https://v2.tauri.app/develop/calling-frontend/) · [F40、F58、F59](../agents/FAILURES.md)

一个可借鉴的工程思想来自增量构建研究。上游输入改变，而下游真正使用的结果相等时，传播可以到此结束。工作树候选的 `instanceRevision` 已把任务阶段/标题变化与影响实例列表的变化分开。可用同一份长任务回放，在不同阶段数下数一数实例列表实际重读次数，再对比终态发生时的刷新。这能同时检查 selector 的成本和投影是否正确，现有 Zustand store 就足以承载。[Build Systems à la Carte 的 early cutoff](https://www.microsoft.com/en-us/research/wp-content/uploads/2018/03/build-systems.pdf) · [工作树中的摘要投影](../frontend/src/lib/nativeDownloadTasks.ts)

### 8. 把旧中文 ZIP 的不确定性留在导入入口

F34 已记录一个 Windows 生成的包，其中央目录含未标记的 GBK 名称，版本 JSON 使用正确的中文 ID。同内容的 UTF-8 标记包能够导入。已提交的 PackArchive 使用 zip 库解码后的名称，再统一分隔符并检查重名。工作树候选优化了可直接按名称定位的 JAR。兼容问题发生在为归档条目确定名字的那一刻。[F34 的输入与对照](../agents/FAILURES.md) · [PackArchive](../crates/ylmcl-orchestrator/src/zip/pack.rs)

先检查锁定版 zip 库如何暴露中央目录原名、UTF-8 标志和 Unicode Path 扩展，优先沿用它已实现的标准语义。PKWARE 的 0x7075 带原文件名字节的 CRC32，可验证扩展与条目对应。仅对缺乏可靠声明的旧导入包比较既有解码与 GBK 候选，结合包内版本 ID、路径引用和整包重名检查。只在唯一、可复核的对应成立时自动选用，其余给出可预览的选择或明确原因。计划、提取和收据必须使用同一条目映射。维护负担主要是历史样本与 ZIP 库升级，新增解码依赖前先证明现有能力的缺口。[PKWARE APPNOTE 第 4.6.9 节与附录 D](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT)

用 F34 同字节来源、声明 UTF-8、合法 CP437、带有效/失配 Unicode 扩展、含同名候选的包对照。确认中文实例可重开、原包摘要和解出内容一致、歧义不会静默覆盖文件。只要一种自动判定会误改已有合法包，就把该规则收窄为显式导入选择。首轮限整合包，保持普通 Mod 元数据查找的既有成本。

## 用工作负载决定的实验

### 9. 把 Mod 列表第一屏的成本一路算到磁盘

当前页面通过 `list_local_mods` 取得列表后才交给虚拟化组件。Rust 先枚举目录、关联受管收据，再为每行打开 JAR、读有上限的元数据，并按需提取图标。DOM 节点数很少，仍可能要等待几百个 JAR。工作树候选让大列表共用最多四线程读取池，普通精确名称查询可复用 ZIP 的索引。本轮已测该候选的合成列表规模成本。把时间进一步分解到真实 JAR、序列化及真窗显示后，再决定是否改变接口。[本地 Mod 页](../frontend/src/components/NativeVersionMods.tsx) · [collect_rows 与元数据读取](../crates/ylmcl-app/src/mods.rs) · [TanStack Virtual 的职责](https://tanstack.com/virtual/latest/docs/introduction)

若重返同一实例占时最多，首选一个有容量上限、随服务结束释放的展示元数据缓存。文件身份、大小和修改时间可作复用提示，用户主动刷新能强制重读。展示缓存不得成为更新或删除的授权依据，文件操作仍核对当前路径与收据。若第一次打开占时最多，替代方案是先返回可排序的文件行，再按可见范围和少量预读补元数据。按作者或 Mod 名称搜索需要覆盖完整数据，并让用户看得出搜索是否完成。两种方案各解决一个问题，长期成本分别是失效规则、异步合并与键盘焦点的一致性。

用小实例和历史已见的 479 个 Mod 量级，分冷读、热读、外部替换同名 JAR、停用再启用、两个窗口并读。看首次可操作、完整搜索时间、JAR 打开数、读取字节、内存峰值和操作选中的文件。若工作树候选已消除可感知等待，就保留一次列表响应。文件系统通知可作提醒，丢事件、网络目录和编辑器用重命名保存仍靠重新枚举校正。无需为一次列表查询运行常驻索引服务。[受管资源收据](../crates/ylmcl-app/src/resource_install.rs) · [notify 的已知边界](https://docs.rs/notify/latest/notify/)

### 10. 让 Rust 契约的变动在前端构建时显形

Rust 的 DownloadTaskSummary 和 TypeScript 镜像各自声明了一遍。本轮逐字段核对了 8 个摘要字段名与 7 个任务状态值，两端相符。真正容易出错的是细节。DownloadTaskSnapshot 中 `instance_id` 可为 null，`source_page` 为空时省略，`result` 是开放 JSON。Rust u64 的可表示范围也大于 JavaScript 的安全整数范围。请求表单有意比持久配方更严格，例如新建 URL 任务要求地址，恢复记录允许缺失。[Rust 任务契约](../crates/ylmcl-contract/src/tasks.rs) · [TypeScript 消费端](../frontend/src/lib/nativeDownloadTasks.ts)

先选 DownloadTaskSummary 与一个含可选字段的详情响应。一种办法是从正式 Serde 序列化生成代表样本，在 TS 消费者侧做编译与读取检查，成本低，覆盖面由样本决定。另一种是用 ts-rs 在开发期导出类型，在 CI 比较差异并检查消费者对变体的穷举处理。它也能覆盖样本未命中的变体，代价是派生、工具升级和 Serde 属性映射。保留手写 Gateway 行为与前端表单类型。若工具默认把 u64 导出为 bigint，必须与实际 JSON 数字及其业务上限对齐。若将来确需精确超范围整数，应由 Rust 定义新的线格式并同步消费者。[ts-rs 的 Serde 支持范围](https://docs.rs/ts-rs/latest/ts_rs/)

验收用实际 Rust 序列化、缺字段/显式 null、全部状态、最大允许计数及故意改名的编译反例。构建出的桌面包不加载生成器。若为两组类型就需要大量特例，保留手写定义和少量跨语言契约测试。独立发版的套件协议仍按已有 protocol/握手与真实旧包、新包配对验证。

### 11. 让公共目录查询复用来源所承诺的新鲜度

版本目录的 ManifestCache 按三个来源偏好分开，进程内单飞，成功保留 120 秒、错误 2 秒。缓存命中后仍从原始 JSON 生成、排序和筛选投影。目录读取目前依次试来源，取得可解析的 JSON 即返回。下载器对可续传工件已有 Range/If-Range、ETag 和 Retry-After。两者的缓存对象和用途不同。[目录缓存](../crates/ylmcl-app/src/catalog.rs) · [候选来源读取](../crates/ylmcl-app/src/source.rs) · [元数据读取](../crates/ylmcl-app/src/metadata.rs) · [下载管理器](../crates/ylmcl-download/src/manager.rs)

先测两个更便宜的选择。一是对同一份已验证 manifest 复用排好序的只读投影，二是对一个公开匿名的 Mojang manifest 按实际响应头做条件请求。后者以实际来源 URL 和 Vary 所涉及的请求表示为键，保存允许缓存的正文与验证器，304 只复用同一表示的已验证正文。无验证器则用正常获取，no-store 不留存，no-cache/must-revalidate 按服务器约定处理。离线时只在策略允许时显示带时间与来源的浏览快照，安装仍校验它自己的固定工件。私有认证和临时下载 URL 留在各自用例。代价在来源分离、鲜度解释、缓存损坏和淘汰维护。[RFC 9111](https://www.rfc-editor.org/rfc/rfc9111.html)

分官方与镜像测响应头、200/304、同 URL 内容改变、镜像与原站 ETag 恰好相同、缓存丢失、离线与 429。记录正文流量、请求次数、重开目录可用时间和失败提示。304 仍消耗一个网络往返。如果来源不支持验证器，或成本主要在投影，只保留有效的那一项。

### 12. 测安装时另一项操作要等多久

桌面 Tokio worker 数最多为 4。下载共享 HTTP 客户端，按全局和来源约束获得许可，支持 H2、流式传输、续传与来源冷却。已知大小且可校验的小文件至多 64 KiB，专用 Compio 写入器有界排队、同步暂存，初始化失败可走普通写入。工作树候选另有限制文件哈希阻塞读取的信号量，并把高频接收字节统计移向原子计数。各自的上限都有局部理由，安装、浏览 Mod 和服主备份同时争用一块盘时，玩家等的是它们的合成结果。[桌面运行时](../frontend/src-tauri/src/lib.rs) · [来源许可](../crates/ylmcl-download/src/admission.rs) · [小文件写入](../crates/ylmcl-download/src/asset_writer.rs) · [文件哈希](../crates/ylmcl-storage/src/file_hash.rs)

先记录许可排队、字节在途量、阻塞池等待、取消到真正停止读盘的时间，同时操作首页和 Mod 列表。若冲突集中在某个生产者，首选在该生产者缩小预读或分批让出，和现有固定上限同机对照。只有两个独立消费者稳定互相饿死时才试共享磁盘预算，并明确预算是进程内还是跨进程。下载许可继续表达网络压力，磁盘限额单独表示物理资源。Tokio 已启动的阻塞任务需要任务自身协作退出，取消按钮的回执和最后一次读盘应分别测。维护成本包括排队公平、取消与平台差异。[Tokio 阻塞任务的取消边界](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) · [Compio 的平台后端](https://github.com/compio-rs/compio)

保留回环 1,024 × 4 KiB 的冷安装、暖缓存修复、大文件续传三个基准，另加“安装中搜索 Mod/取消 Java 下载”和慢盘混合负载。比较完整用时、P50、样本充足时的 P95、CPU、最大积压与交互。以往同机三对冷安装中位数由 9.550 秒到 8.841 秒。另一个暖缓存哈希内核用 8 路比 4 路更慢。两者的工件、负载和结论各自独立。保留协议规定的 SHA-1/SHA-256/其他来源校验和，Linux io_uring 待目标实机验证。当前没有把 HTTP/3、全面更换异步运行时或加大 Range 分片列入实施序列的端到端证据。[F09–F15](../agents/FAILURES.md) · [历史整装对照与边界](../agents/CURRENT.md)

### 13. 先知道哪些备份仍能恢复，再考虑分块去重

套件存完整目录和逐文件 SHA-256 清单，相邻快照同内容可用硬链接，变更文件尝试 CoW 或复制。完整恢复会从暂存副本生成清单对比，局部恢复仅发布已校验的选定单元。工作树候选进一步核对被复用的上一代内容。硬链接节省空间，也意味着同一文件对象损坏时，多份历史可能同时受影响。以往跨盘实测的第二份快照复用了 258 个硬链接，该盘组的 CoW 命中为零。[捕获](../crates/ylmcl-server-suite/src/snapshot_files.rs) · [完整恢复](../crates/ylmcl-server-suite/src/backup.rs) · [局部恢复](../crates/ylmcl-server-suite/src/rollback.rs) · [历史快照证据](../agents/CURRENT.md)

先借 restic 区分结构检查、读取实际数据和分批覆盖的做法。最小演练可直接调用现有完整恢复到隔离新目录，每代给出已验字节、遗漏和失败文件。若全量恢复的空间或耗时确实过高，再将相同清单校验投影成只读、可中断的分批检查，按每份快照给结果，记录覆盖率和最后实读时间。只读检查与实际恢复成功各有单独回执。Minecraft 世界另需在副本中进服、观察区块与玩家数据并保存退出。[restic 对仓库数据的分批校验](https://restic.readthedocs.io/en/stable/045_working_with_repos.html)

对照样本含原地改写的世界区域文件、保持相同大小的内容更新和一处独立测试快照的损坏，分别观察哪些代次受影响。分块内容寻址可提高大型区域文件局部变化时的去重率，却会引入索引、垃圾回收、损坏范围及恢复吞吐的长期维护。先在连续多代真实规模的隔离副本统计**物理新增字节、停服时长、完整恢复时长与额外空间**。只有现有整文件复用在这些指标上反复受限，才评估分块原型。恢复到独立可写文件的现有合同继续生效。

### 14. 把分配器和编译器留到可以归因的时刻

三个 Rust 二进制都使用 mimalloc。宿主销毁 WebView 后还会 `mi_collect(true)` 并请求 Windows 修剪工作集。WebView2 与游戏 JVM 各有独立进程和内存管理。既有 JVM 探针中宿主工作集由 42.12 降至 8.22 MiB，宿主私有提交仍约 104 MiB，WebView 子进程由 6 到 0。这组数字支持窗口生命周期的价值，分配器的单项贡献仍待独立测量。[宿主回收](../frontend/src-tauri/src/window_memory.rs) · [既有测量](../agents/CURRENT.md) · [mimalloc 的页回收机制](https://github.com/microsoft/mimalloc)

桌面独立 release profile 使用 opt-level=s、LTO、单 codegen unit、strip 和 unwind，根 Cargo.toml 未设置同一份 release profile。先以同一锁、编译器和源码只改一个变量，比较 s 与 2，或只在宿主确认存在长期堆压力后比较默认分配器与 mimalloc。测可执行体积、链接时间、启动到可操作、整包安装、空闲私有提交、回收后的再激活缺页与延迟。检查宿主、WebView、套件管理器和 JVM 各自的份额。PGO 等 CPU 热点确定后再投入，训练用多个典型行为，保留未参与训练的整合包和机器作验证。长期成本是固定训练语料、构建时间及工具链变动后的再训练。若默认配置已落在测量噪声内，保留现状。[桌面 release 配置](../frontend/src-tauri/Cargo.toml) · [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) · [rustc PGO](https://doc.rust-lang.org/rustc/profile-guided-optimization.html)

## 值得保留的技术选择

| 现有选择 | 它已经解决的问题 | 何时值得重新评估 |
| --- | --- | --- |
| Tauri、系统 WebView2 与按需加载的签名套件 | 玩家退出启动器界面后可释放整组 WebView 进程，游戏和服主管理器有各自的寿命。历史真窗验过玩家模式管理器数为零。 | 同一产品行为下，真实首屏、重建或长时间工作集持续达不到目标，且时间线已把成本归到宿主或渲染器。[进程与窗口交接](../frontend/src-tauri/src/window_memory.rs) · [历史真窗证据](../agents/CURRENT.md) |
| JSON 命令、进度 Channel 与单独的二进制资源路径 | 低频命令可读可诊断，高频进度可合批，皮肤上传和按摘要取得图标可以传原始字节。 | 只有测到具体 DTO 的序列化/复制占主要时间才比较二进制编码。先对那一类载荷 A/B，保持终态和纠错快照独立。[桌面接口](INTERFACES.md) · [外观传输](../frontend/src-tauri/src/appearance.rs) |
| core 纯规则、单个 AppService 的游戏安装准入、文件租约与本地事务 | CLI、GUI 采用相同兼容选择。缓存可以复用，实例和世界保持可写所有权。提交中取消、重开恢复、外部文件变化各有明确处理位置。 | 多个真实用例出现可量化的排队瓶颈，再讨论放宽准入或拆出调度层。新增来源优先扩展现有适配器。[服务入口](../crates/ylmcl-app/src/lib.rs) · [缓存租约](../crates/ylmcl-download/src/cache.rs) · [存储事务](../crates/ylmcl-storage/src/install.rs) |

## 怎样作下一次决策

1. **下一轮用一个真实大型整合包走完整条路径。** 从打开实例库、浏览 Mod、选择 Java 到游戏窗口出现，为 Rust 读取、IPC 字节、前端可操作和 JVM 准备分别计时。将本轮 CLI 规模曲线与桌面分段放在一起，优先试能减少总工作量且玩家能感知的一项。随 Java 主线并行产出 GTNH 与普通旧版的选择理由对照，复用现有诊断与 golden。
2. **在下次更动事务顺序前完成恢复演练。** 优先跑已备份但尚未发布、部分并行发布、Committed 后 natives 尚未收尾三处。随后将同一验证方法用在服主局部恢复。保留原始旧/新文件散列和二次重开结果。出现反例先修具体所有者，再增加一种持久机制。
3. **让首次观测决定下一张开发卡。** 若首屏主要等历史解码，先做第 4 项。若主要等 WebView 或 JVM，则沿第 3、7 项继续定位。重复打开大型包明显慢时再走第 9 项。每次只改变一个主要变量，性能候选可撤回到当前实现。正确性改造以身份和数据不变量验收。

后续性能对照记录源码/工件 SHA、WebView2/JVM 版本、硬件与磁盘、活跃进程、网络来源及缓存状态。先做不改代码的 A/A 轮换估计波动，再用相同输入交替 A/B，报告原始轮次、分布、资源代价和最差交互。重复数由噪声与所要分辨的差异决定。少量样本报告范围和中位数，公网单次下载单列。窗口可见、标题、进入世界、保存退出分别保留证据。[本仓性能口径](../frontend/NATIVE-PERFORMANCE.md) · [验证范围](DEVELOPMENT.md)

本阶段完成了各模块职责与代表路径调查、双 Cargo 工作区依赖核对、构建输入探查、任务摘要与状态集比对、一手资料研究和实验设计。本轮以现有工作树编译研究用 release CLI，在 Windows 上实测上述两条只读业务路径，两批共 144 次计时查询。标为历史的桌面、HTTP、JVM 和备份数字来自各自交接。正式桌面首屏、真实包安装、真人账号、游戏内世界与保存退出仍按主仓交接逐项取证。
