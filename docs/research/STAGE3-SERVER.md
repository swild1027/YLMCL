# 3E · 单服维护、建服与恢复

从 3C 775777a 开始，吸收 521ff86 的参数整改。下列 2026-12-12 记录来自 Windows 本地隔离副本；不是线上服性能保证。没有改变建服并发、存档格式或备份密钥策略。

## 维护按最后要加载的文件判断

[草稿校验](../../crates/ylmcl-server-suite/src/maintenance.rs)先收集即将停用的路径，再按逻辑名或 Mod ID 投影最终启用集合。先写入停用，再写入新文件。需要保留的插件依赖按最终集合检查；多个同时生效的同名提供者仍被拒绝。未完成的草稿可以先加入替换的一半。Mod 只核对已知标识、加载器和游戏版本等条件，不承诺解析隐式依赖。

每次预览、实际发布各自建立当次观察，不把预览时的结果当作写权限。[Mod 目录索引](../../crates/ylmcl-server-suite/src/mod_draft.rs)在一次校验中共享，按 JAR 内所有 ID 定位，ZIP 中央目录读取使用 64 KiB 缓冲。每次改名仍检查两边的文件与摘要，调用已有的不覆盖改名；重试只承认已落下正确字节的终态。没有跨批常驻缓存或全事务回滚承诺。

- Windows Release，CTI Forge 1.19.2 发行文件 235 件，在临时目录停用其中 24 件并准备启用草稿。单次 validate 三轮中位从 105.057 s 变为 4.381 s（仅共享观察），再到 0.157 s（缓冲读取）。最终改名路径回归为 0.189 s。原来校验 24 次枚举，每次尝试解析另 211 个活跃 JAR；现在一次枚举。这里计数依据样本和实际循环，不代表物理读盘次数。
- apply 包含再次校验、目标复核、实际改名和清空草稿，单轮 218.77 → 0.28 s。**不含**准备样本、停服、完整备份与重启。相同 ID 的 Mod 或同名插件两种操作顺序、停用后中断再试、依赖仍缺失、文件被改都有回归。

## 建服只借用可信字节

[宿主](../../crates/ylmcl-desktop-host/src/suite_creation.rs)仅为 Modrinth 建服传入最多八个近更新的、已发布受管整合包 ID，不接受客户端任意路径。[管理器](../../crates/ylmcl-server-suite/src/modpacks.rs)约束在同资料目录，仅对服务端清单允许下载的 Mod 读取[共享收据投影](../../crates/ylmcl-orchestrator/src/pack_materials.rs)。现有建服缓存优先，之后使用 InstalledArtifacts 按目标摘要和大小核验并独立物化，失效可回原有下载路径。不创建跨端硬链接，不要求保留原包，不共享玩家配置。可选索引异常只影响命中；收据只是提示。

本地 Cobblemon 1.8.4+1.21.1 真实 JAR（139,966,403 B）搭配构造的客户端收据和单文件 mrpack，经实际服务端解析和六路文件批处理入口约 161 ms 完成。空建服缓存、无新增对应 blob，服务端原地写不影响客户端；同长度篡改后供体复核失败。另用不可达回环 URL 走实际获取入口。此为单件命中证据，不是完整 Cobblemon 整合包的网络节省测量，也不代表 CurseForge 内嵌包。已有导入测试另验证已发布客户端被发现。

## 保护范围和处理成本

[回退点](../../crates/ylmcl-server-suite/src/worldpoints.rs)将局部留底作为明确的非世界成员发布，保留同一套锁、快照标签、整理引用、独立导出及恢复事务。已复用的留底请求号不能再证明新操作前的状态。整服维护仍先完整备份。恢复清单一次分配到各发布单元，逐单元核对精确成员；完整快照复用时对当前文件和旧副本逐块比较并做一次 SHA-256，长度或内容不符则独立保存，未用时间戳猜测。

- 构造 3 B 的队伍文件，另在世界放入 139,966,403 B 非目标文件。仅回退队伍：原留底 139,966,411 B 逻辑内容、新增打包约 123 MB；现在 3 B、约 410 B，原地恢复 546 → 49–62 ms。打包统计不含整个仓库开销。余额单独、组合、反向还原、整理、目录导出、带密码独立仓库重新打开并全数据校验另有测试。
- 600 个配置、4000 个小文件、一个大文件及世界标记，暖备份均复用 4602 件。先后独立运行的暖备份中位 2.57 → 2.30 s，配置还原 3.06 → 2.86 s；并行构建时复测 3.51 / 3.98 s。**不承诺稳定提速**，可靠收益是相同文件免第二次哈希和还原不再逐项遍历整份清单；仍须读两个文件。
- [在线组件](../../server-adapters/jvm/FrozenView.java)维持同步存盘、等待受支持的写队列、逐字节和成员复查、补写缓存资产、原子发布后才交由 rustic 入库。仅在本次请求复用两块缓冲并用 Java 8 兼容的批量比较。已启用的服在下次正常启动时可安装新摘要的组件，已有异物不覆盖。日志区分 save、prepare、copy、verify、publish；save + copy 为取点主体时间，不是整次任务或纯保存时间。
- Java 17 Fabric 1.20.1，三次约 5 MiB 在线小世界，原/新取点主体中位 259/277 ms。另加入约 133.5 MiB 负载后 309/288 ms。保存本身变化显著，不作稳定加速判断。固定大样本 ABBA、各进程十次去前两次，单测复制和校验中位 153.58 → 131.48 ms，进程 CPU 时间中位 156.25 → 140.63 ms。没有减少校验读量。[实机闭环](../../scripts/hot-backup-lab/portable.mjs)验证运行中导出、重启副本、读回主世界和下界标记。另用临时测试签名在 GPUI 验证在线取点及资产范围变化、局部恢复和从局部点撤回。非全加载器矩阵，没有替外部数据库提供一致性保证。

复测入口：[本地受控负载](../../crates/ylmcl-server-suite/src/efficiency_tests.rs)设置 YLMCL_QA_MODS 和 YLMCL_QA_PAYLOAD 后运行 cargo test --release --locked -p ylmcl-server-suite efficiency_tests -- --ignored --test-threads=1 --nocapture。供体样本使用同一测试文件和 local_release_jar_enters_modrinth_server_install。只使用可丢弃测试根；不提交第三方样本和玩家数据。

## save-v2

### 为什么必须看游戏里面

2026-12-12 独立复现：Fabric 1.21.1 与 Paper 1.21.1 的测试服先把记分板存为 41，再改为 42，令原有 scoreboard.dat 在 Windows 上只读。旧组件在游戏明确报告写入失败后仍交付 ready，第二次请求也交付 ready。磁盘与仓库相同不能说明磁盘反映了 42。

对测试分发实际加载的类作 javap -c -p 检查：MinecraftServer.saveEverything 的布尔值没有逐文件提交语义。Fabric intermediary class_18.method_17919 捕获 IOException 后仍调用 method_78(false)；Paper 的 SavedData 在排队前清标记，写入任务自己捕获错误；NeoForge 21.1.218 通过 IOUtilities.withIOWorker 串接 Future。level.dat 则先写临时文件再替换。见 [NeoForge 数据模型](https://docs.neoforged.net/docs/1.21.1/datastorage/saveddata/)、[Paper 保存逻辑演进](https://github.com/PaperMC/Paper/blob/main/paper-server/patches/features/0014-Incremental-chunk-and-player-saving.patch)和[区域 flush 差异](https://github.com/PaperMC/Paper/issues/11933)。上游当前分支不是旧构建的证明。

### 准入、冻结与发布

- 只有启用后随 JVM 启动。通过 [Java Instrumentation](https://docs.oracle.com/en/java/javase/21/docs/api/java.instrument/java/lang/instrument/Instrumentation.html) 和[私有 ASM](../../server-adapters/jvm/build.py)在加载时观察选定的具体保存方法，保留原返回值、异常处理和控制流。Knot、Paperclip 与 ModLauncher 不是同一个应用类加载器；回调在引导加载器中解析，不依赖服已有的 ASM 版本。类布局、签名、线程或存储契约不符则不发布。该观察有运行期成本；不启用不安装转换器。
- [保存证据](../../server-adapters/jvm/SaveProof.java)先取得实际服务器线程、顶层任务位置、活动维度对象、各维度数据路径、当前玩家与待保存的 SavedData。Bukkit 列表须与引擎实例集合相同。全局数据和按维度的文件分别核实。要求每个活动维度都经过完整 flush，保存后和固定期间再核身份和范围。任何写入口缺正常返回、存储错误事件、未完成队列、漏掉预期目标、冻结时新增写入都可否决。错误调用仅作额外否决，不读日志。失败造成的未完成计数不能被下一次保存清空。
- Paper 1.21.1 等待每维度单写队列和 RegionFileIOThread；较新 Paper 核对 pendingWriteFuture 和每类 Moonrise 控制器。NeoForge 分别等待专用链尾或新 SavedDataStorage 的任务。Forge 等在世界事件里可能再次标脏；只在未发生写入失败的条件下补一次对应数据存储的保存，不递归触发世界保存。不把恒为真的 isDirty 当成错误或成功：要求实际清标记动作、没有再次标脏、提交文件与回读一起成立。
- 对照写入时的 NBT 与冻结目标解压后的序列化摘要，含最终的 level.dat，不把临时文件当作完成。[RegionProof](../../server-adapters/jvm/RegionProof.java)还按实际 ChunkPos 读回本次写过的 Anvil 槽，对照写入前的编码内容，清除须读到空槽。无法核实的外置大区块等安全失败。Cobblemon 文件后端等单写队列，再用真实序列化器补入缓存内容，不清游戏脏标记；BEconomy 本地 setBalance 的进入/正常返回也参加观察。未知的已识别资产后端不能静默降为已同步。
- [冻结层](../../server-adapters/jvm/FrozenView.java)使用独立目录、普通文件和第二遍逐字节及目录复查。按文件和目录生成包含类型、相对路径及内容的 SHA-256 叶子，排序后连同请求编号、时间、来源、维度计数及资产范围绑定。验证后才原子发布 ready。[入库层](../../crates/ylmcl-server-suite/src/worldpoints/seal.rs)包装原有 rustic_core 0.14 的 LocalSource / ReadSource，在归档消费字节时重算，匹配后才发布点记录，并把回执随点和独立导出保留。失败孤立的内部快照按既有整理规则处理。没有掉电持久性、对恶意同权限 JVM 的认证或替外部数据库建立事务的承诺。
- 重启后对待处理的同一任务重验，不回到活动文件补缺。同长度改写、旧协议 ready、缺回执和错范围都不能发布。旧历史不补造游戏侧证据。已明确落盘失败时先核查游戏中的状态和存储故障；正常停服并不自动补回已被游戏丢弃的内容。5 秒是协作预算而非可抢占硬时限，不能强杀卡住的原生保存调用。

### 隔离复核

在 [portable.mjs](../../scripts/hot-backup-lab/portable.mjs) 前设 YLMCL_QA_FAIL_SAVE=1。先从套件创建点，换方块和记分板后阻断写入；失败和重试都不能产生新点。恢复第一个点，重新启动同种服，验证主世界、下界与 41。Windows 实测组合：Fabric 1.20.1、1.21.1、26.3；Paper 1.21.1、1.21.11（三个根）；Forge 1.19.2、1.20.1；NeoForge 21.1.218、26.3.0.118。额外用 packFolders 指定隔离发行目录，CTI 0.41a（235 件 JAR，32 个活动维度）及 StoneBlock 4 1.7.2（367 件，13 维）通过同一闭环。测试不是对各个 Mod 自有数据库或载入所有可能维度的承诺。Cobblemon + BEconomy 使用另一个 [真实资产验收](../../scripts/hot-backup-lab/mod-assets.mjs)，检验相同 UUID 在队伍与电脑间移动及余额 10/55。

GTNH 2.9.0 的测试副本经 java9args.txt、RetroFuturaBootstrap、lwjgl3ify 启动到 Done。1.7.10 的 MinecraftServer 是 Runnable 而非所需的全局 Executor，不能假定 FML 回调、旧式异步区块队列和 ServerUtilities 已一起收敛；实测拒绝能力，走正常停服路线。见 [GTNH 的备份配置与异步风险](https://github.com/GTNewHorizons/GT-New-Horizons-Modpack/blob/master/serverutilities/serverutilities.cfg)。Folia、混合核心、未知持久化实现也不靠名称放行。只提供面板或未接入的纯原版入口不改变。

### 局部安全点

rustic 对空输入生成空根树而非 as_path 节点。每个独立资产快照用加密标签区分 absent、empty 和 present；未选资产没有成员。只有组标签、源路径、可读空根、零文件零字节、目录数和错误计数共同符合，才接受空树。旧版没有存在性信息，保守按空目录还原，导出标明 legacy-empty，不重写源仓库。asset_presence_roundtrip 覆盖单项及组合共六组、反向撤回、整理和历史导出。[独立迁出演练](../../scripts/hot-backup-lab/history.mjs) 参数依次为 scratch、套件、restic、可选旧套件，均为绝对路径。旧版和新版混合实测 7 点 14 快照，独立 restic 0.20.0 check --read-data 与 restore --verify，读回队伍和账本。

### 暂停和读量

取点不借时间戳猜测内容，不改成从仍在变化的世界直接归档。Java 核对时顺带生成交接摘要，Rust 归档读取时核实，避免为交接在入库前再读一遍整个副本；常规有效载荷仍是两次读源、一次写暂存、一次读暂存校验和一次归档读，另有本次写入的 NBT 和区块局部读回。大量已关闭区域也要读。既有 VSS 实验不解决游戏未落盘问题。

JDK 17、Windows 暖缓存、独立测试 JVM，标准库进程 CPU 时间和 System.nanoTime 同窗，10 轮去前 2 轮，ABBA 共每组 16 个样本。计时为 FrozenView.capture，不含游戏保存、Rust 入库与清理。约 133 MiB 单个额外文件，原组件 149.5 ms / CPU 156.2 ms，加交接哈希后 208.7 / 210.9 ms；这是可靠性的成本。另测按块向后台交接哈希，提升有限且 CPU 上升，不采用；整文件原生复制无法维持同样的分段暂停检查。多文件场景 64 × 4 MiB，串行中位 422.7 ms / CPU 421.9 ms，单个辅助只读校验线程 337.2 / 468.8 ms。只在至少两件 256 KiB 以上文件、总量至少 16 MiB 且有多处理器时启用；最多一个在途文件，额外约 512 KiB 缓冲。其他构建和测试可能并行，不作物理读盘、玩家延迟或全场景提速保证。
