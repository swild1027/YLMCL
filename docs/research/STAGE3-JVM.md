# 3C · JVM 选择与 Windows 实测

基线：3A 已独立复核，main 快进至 d972a390b8b170a7e471a6034fd165c2a530bec0，[主线 CI](https://github.com/swild1027/YLMCL/actions/runs/48958984912) 四项通过。[安装实验](STAGE3-MINECRAFT-EXECUTION.md)中两个关键请求仍可能竞争同一源；不继续扩展调度，修改后的 ReFS 路径真卷复验归 3G。

## 用户选择

- 游戏默认值或单实例 → 高级启动选项。通常跟随发行版；旧游戏、整合包、内存紧张时可选 G1。内存充裕且重视减少 GC 长停顿时可选分代 ZGC（支持它的 Java 21+）。这不是帧率排名。[Mojang 26.1](https://www.minecraft.net/en-us/article/minecraft-java-edition-26-1) 在兼容设备上改用 ZGC；不按游戏名称强套整份参数。
- 「YLMCL 智能调优参数」可选，默认关闭。没有固定额度时采用已有自动预算，依据已启用 JAR 数和系统余量，目标至少 4 GiB 但不突破预算。固定上限优先；上限不是立即占用。保留手写参数和发行版回收器；无指定时按所选 VM 的真实探测结果尝试 G1。自定义接管、已有选择、环境变量或能力不明时不盲加回收器。没有按玩家阶段切档、后台扫描或定时强制 GC。
- [服主编辑器](../GPUI-SERVER-JVM.md)按登记服务器独立保存。明确启用调优时，兼容 G1 且未手填初始堆的标准 Forge 脚本可降低继承的初始堆，让 JVM 按需增长；保留上限。手写初始堆、其他 GC 和 Aikar 的选择优先。老套件未提供策略字段时沿用原编辑器。
- 进程优先级是独立的 Windows 创建请求：低于正常、正常（默认）、高于正常。既不是启动器资源档位，也不保证运行中不会被外部软件改变。[Windows 说明](https://learn.microsoft.com/en-us/windows/win32/procthread/scheduling-priorities)。本机 Java 子进程创建时分别读回 0x4000、0x20、0x8000，随后均出现 High；隔离 GTNH 手动调回 Normal 后约 5 秒再次变为 High。未归因到特定程序，舍弃延时抢改原型。

## 生效与边界

[参数合成](../../crates/ylmcl-core/src/arguments.rs)统一考虑结构化、自定义和迟到的实例参数。官方 default-user-jvm 不因无关属性而整组消失。最大堆别名纳入上限，识别末次开关与并行收集器的组合，冲突在启动前报告。[标准服务端](../../crates/ylmcl-server-suite/src/jvm.rs)按原生 @user_jvm_args.txt、面板参数、加载器入口依次交付，不改作者文件；旧管理器自动持久化的单独 -Xmx1024M 无法与同值手输区分，未另存时优先原包。维护预览与启动使用同一规则。非标准脚本、用户自行引入的参数文件、外部注入和后续工具的效果不由此证明。

[有界能力探测](../../crates/ylmcl-orchestrator/src/java_tuning.rs)只传固定探测选项，不执行玩家自定义 agent。核对 VM 实现及回显的实际标志；明确选择分代 ZGC 时，21–22 需要额外开关，23 起不再添加，旧或不支持的 VM 明确提示，不静默换 GC。[Java 21](https://docs.oracle.com/en/java/javase/21/gctuning/available-collectors.html) · [Java 24](https://docs.oracle.com/en/java/javase/24/gctuning/z-garbage-collector.html)。探测是能力证据，不是每次实际游玩的状态监视。可用 YLMCL_TUNING_JAVA 指向本机 Java 运行两个 ignored 测试 real_selected_vm_reports_the_profile、real_stock_file_and_panel_share_effective_heap；[导入到启动矩阵](../../scripts/check-launch-jvm.mjs)在无 JVM 环境注入时另由 Prism 测试子进程通过 HotSpotDiagnosticMXBean 核对真实堆、GC 和未强制周期回收。

### 复核修订

只有专用编辑器读取作者堆上限的展示值；普通偏好保存不把该值变成服主选择。没有明确预算时沿用手写最大堆，初始/最小堆可以抬高兜底预算；明确设定的上限仍是边界。手动切换回收器仅过滤本次命令中冲突的选项，保留设置原文。显式 G1 与分代 ZGC 都检查实际 VM；OpenJ9 接受参数不等于启用 HotSpot G1。探测子进程隔离 JAVA_TOOL_OPTIONS、_JAVA_OPTIONS、JDK_JAVA_OPTIONS，正式启动保留用户环境，所以能力确认不是对正式进程最终状态的保证。

## 取舍依据（Windows，2026-12-12）

以下是参数实验，不是发行版整体提速。32 GiB 主机，独立回环服务器、固定种子、上限 6 GiB，约 250 ms 采样进程 Private Bytes / 总工作集，结合 JVM GC 日志；无真人在线。对照 A 为固定 6 GiB，B 为初始 512 MiB，C 在 B 上加 30 秒 G1 周期检查及 MaxHeapFreeRatio=50。C **未交付**。有并行构建等干扰，小差异不作性能承诺。

- Java 17 原版 1.20.1，启动就绪后约 49 秒，A 两轮私有提交 6663/6715 MiB，B 1829/1848 MiB。仅设周期检查的另两轮为 2046/1893 MiB，触发回收不等于归还堆。
- Java 21 同版，约 70 秒，B 两轮 1942/1598 MiB，C 1060/1113 MiB，但整轮记录的停顿事件由 61/65 增至 105/99。随后强制加载 64 区块并保存退出。分代 ZGC 另一次总工作集 4467 MiB，映射记账不同，不拿私有提交单列评胜负。
- CTI Forge 1.19.2，235 个 JAR，Java 17，各一次，约 70 秒。A/B/C 私有提交 7251/4789/4848 MiB，工作集 7126/4694/4550 MiB，启动至 Done 69.3/68.1/69.9 秒，整轮暂停事件 P95 66.4/13.8/13.8 ms。最大收益来自避免强制固定大堆，不能将 B→C 说成普遍改善。
- GTNH 2.9.2 两份隔离客户端，使用 3C 中间构建，Java 17，B/C 各一次。FML 均报告 324 个 Mod 加载成功，约 63 秒；启动后第 138 秒提交 5933/5757 MiB，工作集 5171/4952 MiB，整轮暂停事件 105/129 次。两个窗口正常退出，未进入存档，不是 FPS 对照。
- Java 21 原版平坦世界、强制加载 96 区块。B/C 各两次，逐步放置 0、4096、12288、24576 个漏斗，各段 /perf start 约 10 秒，以 profiling.txt 的 tick 占比乘实际周期估算活跃计算，而非把包含 nextTickWait 的整刻时间当成运算。末段 B 18.10/18.55 ms，C 18.28/19.90 ms。另各一轮四层 98304 个漏斗，连续两段 B 74.44/70.82 ms，C 72.09/71.88 ms，均超出 50 ms 预算。真实引擎的人工压力场景，不等于后期整合包存档。没有证据表明更积极的归还策略能消除游戏逻辑瓶颈，因此保留 [G1 自身调节](https://docs.oracle.com/en/java/javase/21/gctuning/garbage-first-g1-garbage-collector1.html)。
