# YLMCL 架构研究最终报告

**建议选择可嵌入的游戏环境部署引擎。** 玩家选择游戏、加载器或整合包，Rust 内核把选择解释为确定的环境，算出与现场的差异，验证并发布本次有权改变的文件。安装、维修、升级、启动和“这个文件为什么在这里”共享同一份解释。桌面与 CLI 分别在自己的进程内使用这个内核，服主管理器因拥有服务器 JVM 和世界而独立运行。

**优先投入两件事。** 第一，让安装、维修、启动对相同输入只解释一次，并允许它们产生不同输出。第二，给成功部署留下受管修订，把写入权、提交点和恢复顺序说清楚。前者能省掉重复解析，后者让暖维修跳过可证明无需执行的工作。两项都能沿现有 crate 完成首个切片。Tokio、mimalloc、Tauri、React、Zustand 和签名套件继续作为主线。它们各自有明确的替换条件。

2026-11-29，调查与方案设计阶段。代码观察基线为主仓 `main@158c3600cc48bc5b4b5cf76c5b39b4cd46c6e5a4`，最近产品提交为 `bea879b3cb632f49df8033e5f4693660f80d081a`。主树既有 32 个已跟踪文件改动及 2 个新文件，涉及哈希、调度、Mod、快照、封面和界面订阅等。本文明确标注使用这批候选的历史测量。下述目标类型、协议和估算均为设计。现行产品主线仍见[产品路线](ROADMAP.md)。

[整体取舍](#为什么选择这个整体架构) · [数据流与身份](#数据流与身份) · [私人整合包的修复与升级](#私人整合包如何修复和升级) · [写入权](#二-文件归属用三份事实决定变更) · [发布模型与反例](#三-发布与恢复只承认一次提交决定) · [前沿候选](#值得保留但有采用门槛的技术) · [实测与证据](#既有证据究竟支持什么) · [实施顺序](#价值成本与实施顺序)

## 为什么选择这个整体架构

YLMCL 有三个不能省略的条件。它既创建实例，也接手第三方工具仍能改动的普通目录。游戏能在启动器窗口消失以后继续运行。玩家资料、世界与手写配置的价值可以远高于可重新下载的软件。架构要把这些条件变为有明确所有者的行为，同时让打开一次首页的固定成本足够低。

| 整体路线 | 最有力的理由 | 决定取舍的代价 |
| --- | --- | --- |
| 维持按用例编排，直接读盘 | 接手来源不明的外部目录时，实现直接、可信，对小数据几乎没有额外模型成本。 | 同一继承链和规则可能在不同入口分别解释。保留它作为无法冻结输入的兼容适配路径，以及新内核的行为对照。 |
| **进程内模块化内核、受管修订、按需桌面，推荐** | 本地单用户既需要快速首用，也会重复安装、维修和切换大型包。可以跨操作复用确定的材料和事实，又能按操作释放临时内存。 | 团队须长期维护外部格式、归属和恢复语义。只将已有真实消费者的共同语义上收到 core，泛型执行框架和新守护进程均可推迟。 |
| 单用户常驻或按需代理，CLI/GUI 通过 IPC 发命令 | 整个桌面退出后继续安装、别的进程接管同一作业、多 JVM 长时共用热状态时，代理有清楚的所有权。 | 多一段冷启动、协议、升级与断线恢复。它仍管不了绕过服务直接写盘的第三方程序。出现明确的跨宿主接管承诺后，才把同一内核搬进代理。 |
| 全权管理的只读代次目录，活动指针切换 | 对完全由启动器控制的布局，能预组装新树、缩短切换并保留旧代次。 | 外部布局、占用中的 Windows 文件、跨卷路径、用户可写层使全产品套用成本很高。保留为新建且可控制布局的实验。 |

窗口采用 WebView 或原生工具包是独立的选择。SQLite 是否成为某类数据的权威也是独立的选择。更换渲染器不要求增加常驻服务，把目录做成数据库也无法顺带提交游戏文件。这个拆分允许只替换成本被证实过高的一层。[当前架构](ARCHITECTURE.md) · [当前接口所有者](INTERFACES.md) · [OSTree 部署与可写配置](https://ostreedev.github.io/ostree/atomic-upgrades/)

## 数据流与身份

本轮用锁定的离线 Cargo metadata 核对了根工作区 9 个成员及独立 Tauri 壳。桌面直接依赖 app、contract、storage、suite-ipc。CLI 与桌面共用 AppService 代码，各自持有进程内状态。服主包直接复用合适的 core、download、storage、orchestrator 与 IPC 原语，由管理器拥有服务器业务。下图是目标数据流，同一个框在两个宿主中出现代表库复用。[根工作区](../Cargo.toml) · [独立桌面](../frontend/src-tauri/Cargo.toml) · [服主进程](../crates/ylmcl-server-suite/Cargo.toml)

```mermaid
flowchart TD
    UI["系统 WebView 管交互与草稿"] --> Host["Tauri 宿主 / AppService"]
    CLI["CLI / AppService"] --> Inputs["app 固定外部文档与目标事实"]
    Host --> Inputs
    Inputs --> Res["core 的 VersionGraph 与 LoaderAdapter"]
    Res --> Plan["材料与有序依赖"]
    Res --> Launch["classpath、natives、参数模板"]
    Plan --> Reconcile["对照已发布基线、现场、目标和归属"]
    Reconcile --> Exec["download 与 orchestrator 有界准备与暂存"]
    Exec -->|带回已校验的新索引| Inputs
    Exec --> Pub["storage 在根租约内发布并恢复"]
    Pub --> Rev["根内持久修订与实际布局"]
    Rev --> Bind["app/runtime 绑定本机 Java 与本次身份"]
    Launch --> Bind
    Bind --> JVM["玩家 JVM"]
    Rev --> Read["事实查询、解释和可重建视图"]
    Read --> UI
    Host -->|打开套件时经命名管道| Manager["服主管理器"]
    Manager --> Server["服务器 JVM、维护与世界快照"]
```

| 需要区分的身份 | 最少要表达什么 | 有效范围 |
| --- | --- | --- |
| 用户请求与执行尝试 | 稳定操作号、意图指纹、task ID、新的 execution ID | 相同操作号和意图可查原结果，同号不同意图拒绝。一次重试可以有新的执行尝试。已有 create/install 去重和套件 requestId 是接点。[现有请求判定](../crates/ylmcl-app/src/install_request.rs) |
| 解析输入与逻辑环境 | 来源、固定文档摘要、有序组件、求值规则修订、目标 OS/架构/side、真正影响规则的特性 | 相同的确定输入可重算同一语义。实际路径、令牌和临时带签 URL 不进入可共享的逻辑键。 |
| 材料字节 | 摘要算法和值、已知大小与类型、上游声明或本机观察的依据 | 相同字节可复用。来源可信、允许分发、拥有目标路径写权分别判断。 |
| 已发布修订 | 稳定实例或逻辑目标、唯一发布身份、父修订、材料及归属、实际隔离布局、请求回执 | 属于受管目标。回退到相同字节也产生新的发布身份。临时事务收据清理后仍能读取。 |
| 会话与视图 | 实际 Child/进程出生身份、session ID，或服务代次、查询修订、日志游标 | PID、页面内版本号和缓存键各限自身寿命。账号授权、写租约、界面选择均不能靠重放事件取得。 |

用成熟系统的描述符思路约束身份可以少付很多维护成本。OCI 用类型、摘要和字节数描述对象，Spack 的具体依赖节点将依赖关系纳入 DAG 哈希。YLMCL 应先固定规范化合同，再考虑持久缓存键。语义无序的键可排序，classpath、补丁、参数和覆盖顺序必须保序，未知外部字段和来源签名所覆盖的原始字节要保留。同一个“序列化后的 JSON 哈希”无法兼任以上五个身份。涉及 u64 时还须明确 JSON/TypeScript 的安全整数范围和缺省/null 语义。[OCI 描述符规范](https://raw.githubusercontent.com/opencontainers/image-spec/main/descriptor.md) · [Spack 具体依赖图格式](https://spack.readthedocs.io/en/latest/file_formats/specfile.html) · [RFC 8785 的规范化输入约束](https://www.rfc-editor.org/rfc/rfc8785.html)

对两个外壳，第一版只需三类用例语义。预览返回由 Rust 计算的基线、受影响的逻辑条目与冲突。执行提交请求身份和所选方案，在写入者处复核基线。解释按已发布修订和材料标识查询依据。预览允许按策略读取或缓存元数据，但不写受管游戏目标。前端提交选择与稳定标识，实际路径、归属和 Java 的使用条件回到各自所有者。可以复用现有命令逐项承载这些语义。

## 在一个真实整合包上走一遍

本轮直接读取仓内冻结的 Fabulously Optimized 5.4.1 原始 mrpack，SHA-256 为 `256b1ae9ebc3abfddd187e6fe0fb1bbc2119a9b2a71394b813340758080965a9`。它已固定 Minecraft 1.20.1、Fabric Loader 0.14.23。索引含 **51 个不同目标**，全部同时声明 SHA-1 和 SHA-512，**21 项有多条下载地址**。另有 **27 个非目录 overrides 条目**。例如 `mods/borderless-mining-1.1.8+1.20.1.jar` 是一个有多条取得途径的材料，`overrides/config/fabric_loader_dependencies.json` 是包内自带的配置文件。二者都有来源，角色和下一次升级时的处置不同。此处读取了归档和元数据，本轮没有安装或启动该包。[真实样本及来源](../fixtures/m4/README.md) · [冻结索引](../fixtures/m4/fo-5.4.1-index.json) · [mrpack 官方格式](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack)

第一次部署固定输入并展开执行。第二个实例可以复用仍受相应校验保护的 JAR，同时各自得到独立可写的目标。玩家手改了配置，升级先比较基线、现场和新默认值。另一份已冻结的 Forge 1.20.1-47.2.0 安装配置共有 **10 个处理器，6 个适用于客户端，其中只有 1 个明确给出非空 outputs**（按缺省 sides 或包含 client 计）。其余步骤可能通过识别输出参数及已有收据验证。仅从声明无法证明它们都可跨机缓存。这两份外部输入直接决定了材料身份、路径归属与外部效果必须分开建模。[Forge 原始 install_profile](../fixtures/m4/forge-1.20.1-47.2.0/install_profile.json) · [现有处理器跳过与校验条件](../crates/ylmcl-orchestrator/src/installer_run.rs)

### 私人整合包如何修复和升级

**修复先认旧版，升级先认来源。** 修复要知道上次选定的那一版应该有哪些文件，并能取回缺失的原文件。升级要先知道这份包属于哪个作品、跟随哪条发布线，以及是谁指定了目标版本。本机游戏目录编号只用来认出玩家的这套安装。压缩包的内容指纹能核对一份确切的原包，两个不同的指纹只说明字节有差异。相同包名、相似 Mod 名单、Minecraft 版本、压缩包日期或更大的版本号，都不足以建立新旧关系。

| 玩家手里有什么 | 修复当前版本时能依靠什么 | 新版从哪里来 |
| --- | --- | --- |
| 从资源平台选定的包 | 记录平台、整合包项目和当时选定的发行文件。按原版清单核对，优先使用校验通过的本地文件或缓存，缺件再按原清单或取回同一份原包补齐。 | 在同一平台的**同一整合包项目**中查作者发布的版本，再区分正式/测试、普通/轻量等作者实际提供的分支。若无法判断哪条线接续当前安装，列出选择。某个 Mod 发布新版只说明该 Mod 有更新。 |
| 群文件、网盘或作者私发的 ZIP，原包或可信安装记录仍在 | 导入时建议保留原包指纹、包内文件清单、包内自带文件与需外部下载文件的区别。修复可使用原包、已保留的文件副本、或清单中仍可取得且校验相符的下载。有些 ZIP 只带下载清单。原地址已失效、缓存也没有时，必须请玩家提供缺失文件或含它的备份，拿到同一份清单也补不出文件。 | 作者有可核对作品和发布版本的固定更新清单，可由玩家绑定后查新，无需社区上架。只有作者的普通网盘链接或新 ZIP 时，允许玩家明确选择“用这份包更新这个实例”，先预览差异。界面标注“你指定的目标包”。 |
| 玩家早已自行解压，YLMCL 只接手一个现成游戏目录 | 根据可读且有依据的游戏版本资料，能核对相应的游戏本体、运行库等基础文件。目录里已经消失的私有 Mod、作者配置和脚本，仅凭现状无法还原。玩家可补交原版包，或把今天的目录保存为自己的恢复副本。该副本代表保存当天的状态。 | 没有发布来源时显示“未关联更新来源”。拿到候选新包却没有可信旧清单时，默认装入独立新实例，保留旧实例。玩家可在确认兼容后复制自己的存档或设置。 |
| 玩家从零自配的一套 Mod | 由玩家自己命名一个可恢复的版本并保留实际文件，此后按这份记录还原。 | 新版由玩家自己建立，或者以后明确改为跟随某个作者。单独升级 Mod 是另一项操作，需另行检查整包兼容性。 |

如果本地原包与某个平台上的确切发行文件能核对一致，可以让玩家确认关联到该项目。只找到包内几个 Mod 的项目号或相同封面仍然不够。群里出现第二个同名 ZIP 时，启动器可以列出两个包分别增加、改变了哪些文件。若作者没有给出可核验的发布关系，只有玩家能决定把它当作这套游戏的后续版本。可信旧原包、当前目录和已选新包都到齐后，再去判断哪些文件是作者改的、哪些是玩家自己改的。修复与升级均保留存档和未认领的用户文件，恢复世界使用单独的备份操作。

**目前的实现有识别一份文件的基础。** 在线安装任务带平台、项目和文件编号，下载后走导入流程。本地导入在实例来源里写入格式与所选输入文件的 SHA-1，并用它核对中断任务是否仍对应同一份输入。线上包导入后会删除临时传输容器，不能据此承诺每份原包都永久可取。登记已有目录则记为本地版本，维修按本地版本文档和继承关系规划。实例级长期更新关联、作者自建更新源和手选新版的安全比较属于本报告的设计。仓内真实 mrpack 样本写有包名、版本“5.4.1”和 51 个文件，没有顶层平台项目号或更新地址，足以说明为什么要单独记录更新来源。[平台安装输入](../crates/ylmcl-contract/src/acquisition.rs#L1128) · [导入来源与指纹](../crates/ylmcl-app/src/modpack.rs#L382) · [在线容器收尾](../crates/ylmcl-app/src/resource_install.rs#L1043) · [已有目录的登记](../crates/ylmcl-app/src/instances.rs#L797) · [本地维修](../crates/ylmcl-app/src/install.rs#L463) · [冻结样本](../fixtures/m4/fo-5.4.1-index.json) · [mrpack 格式](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack)

设计验收用四个对照。同名但来自不同作者的两个 ZIP 不自动合并。本地包即使离线也能从保留的完整副本修复。只有现成目录且缺原件时，准确显示哪些项目无法判断或补齐。玩家手选另一个 ZIP 时，比较并保留用户改动，来源和旧基线都不明的实例走并排安装。

## 基础决策

### 一　版本与 Java，共享解释并保留三个出口

**现状与选择。** 受管安装已有 ResolvedInstallVersion，`finish` 从共享的合并结果产生安装计划与游戏版本文档。启动仍在 `resolve_internal` 中沿磁盘目录解析，本地维修先走 legacy 启动逻辑再建版本图。建议由 app 固定内存中的外部文档与可观察文件事实，core 纯化解释，输出**材料计划、游戏可读文档、有序启动模板**。继续沿 LoaderAdapter/Registry 扩展。安装器用的 Java、本次游戏用的 Java、本机具体路径分别选择，凭据只在最后绑定。仅有名称的库可以出现在 classpath，却没有本次可传输的工件。这个反例是公共模型设计的第一道验收。[安装解析](../crates/ylmcl-core/src/install_plan.rs#L947) · [启动解析](../crates/ylmcl-core/src/launch.rs#L507) · [外部目录维修](../crates/ylmcl-app/src/install.rs#L463) · [行为反例](../crates/ylmcl-core/tests/install_plan_parity.rs#L505)

**替代与收益。** Prism 的组件组合、packwiz 的带摘要索引、HMCL 的安装草稿都值得借鉴。HMCL 对更新目标和草稿基线的关联尤其适合“预览后再执行”。uv 的 PubGrub 能解释无解约束，但大量整合包已给出确切文件、版本和分端约束。来源没有提供依赖边时，通用求解器也不能补出事实。默认重放固定输入，只有确实需要在多个合法候选中选解的用例才引入约束求解。asset index 等动态输入到达后可以继续展开，保持纯求值边界。rust-analyzer、Skyframe 和 Buck2 分别展示了分离采集与求值、按需发现依赖和延迟物化。大批小 asset 可以按块处理，不必为每个文件永久保存一个任务对象。[Prism 组件实现](https://github.com/PrismLauncher/PrismLauncher/blob/d858654f543bb865a4273b8ae785bfd1c5b11f24/launcher/minecraft/LaunchProfile.cpp) · [HMCL 草稿入口](https://github.com/HMCL-dev/HMCL/blob/d8637d6245e616bc13f60cb5ba1b7779a6190b75/HMCLCore/src/main/java/org/jackhuang/hmcl/download/DefaultDependencyManager.java) · [packwiz 索引](https://github.com/packwiz/packwiz/blob/170b22d785959dda5876b54b7f16e1b807a57fb6/core/index.go) · [uv 解析器](https://docs.astral.sh/uv/reference/internals/resolver/) · [rust-analyzer 架构](https://rust-analyzer.github.io/book/contributing/architecture.html) · [Bazel Skyframe](https://bazel.build/reference/skyframe) · [Buck2 延迟物化](https://buck2.build/docs/users/advanced/deferred_materialization/)

**代价与验证。** 新的长期负担是规则修订与外部语义。先在同一操作内借用现有有序集合和 Vec，再决定有无跨操作缓存价值。用已有 5 组源自 C# 的独立 golden，外加 GTNH、真实处理器包、普通 1.7.10 反例和不同隔离布局，分别核对材料、实际 classpath 和 Java 选择理由。未标记编码的中文 ZIP 在导入边界保留原字节，优先使用 UTF-8 声明和校验成立的 Unicode Path 扩展，再根据包内引用判别有限候选，有歧义就报告。若一种统一规则改变既有合法行为，缩小共享范围。外部程序的输入、工具/JVM、参数、声明输出和环境约束都可说明时，才比较跨次动作缓存。否则在隔离暂存区执行并校验实际产物。[golden 来源](../fixtures/README.md) · [Java 组合边界](JAVA-MANAGEMENT.md) · [F34](../agents/FAILURES.md#f34--未标记编码的-gbk-整合包路径与版本-json-的中文-id-不一致) · [PKWARE 的名称编码与 Unicode Path](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) · [处理器输出校验](../crates/ylmcl-orchestrator/src/installer_run.rs) · [Gradle 可缓存工件转换](https://docs.gradle.org/current/userguide/artifact_transforms.html)

### 二　文件归属，用三份事实决定变更

**现状与选择。** 当前实例持有稳定 ID、来源和布局，资源收据能区分受管内容，Mod 更新已有 current/pending 记录。下一步给受管修订保存足够的信息，让预览、应用和解释共用同一份变更判定。对每个逻辑目标同时看 **B 上次发布的受管基线、L 此刻看到的现场、T 本次确切目标**。先判定角色和写入权，再比较摘要。软件材料、包提供的可编辑默认配置、仅供引用的外部库、玩家所有的世界与文件各有不同处置。[实例事实](../crates/ylmcl-app/src/instances.rs) · [外部根写入边界与资源收据](../crates/ylmcl-app/src/resource_install.rs#L57)

| 条件 | 默认行为 |
| --- | --- |
| B 无认领，L 与 T 恰好相同 | 可使用现有字节并记录观察事实。取得未来覆盖或删除权需要独立依据。 |
| L 等于 B，T 有已授权的替换或删除 | 为确属本目标的受管文件生成差异。若另一实例仍依赖共享路径，先解决归属或改用独立布局。 |
| T 等于 B，L 有改动或已被用户删除 | 可编辑配置保留修改或删除。对声明须完整的程序材料，展示漂移并通过明确的维修语义恢复。 |
| L 与 T 已相同，B 较旧 | 核对来源、归属和目标后可以发布新基线而不重写材料。相同内容不消除发布代次区别。 |
| L、T 相对 B 各自改变，或目标角色冲突 | 保留现场与候选，向用户展示冲突。对已理解的配置格式可提出局部合并，二进制或未知格式留给显式选择。 |
| 目标清单没有提到某路径 | 只有覆盖范围明确、上次属于自己且本次明确撤销的条目才是删除候选。目录枚举不完整、来源不可达和无权处理都不产生删除指令。 |

Debian 对本地配置修改的保留，以及 Kubernetes Server-Side Apply 对归属冲突的表达，说明“值相同”“知道来源”“具有写权”是三件事。YLMCL 采用文件级归属，只有双轨编辑器理解的标量才下钻到字段。玩家的整棵目录无须转成声明式数据库。对于 `.jar.disabled`、大小写、路径前缀、重解析点和共用版本池，要区分逻辑条目与本次实际解析到的文件或根。发布前持正确的根租约重新核验基线与目标身份。第三方写者不会遵守启动器的租约，在无法建立可靠独占的可写目录里应保留冲突或生成隔离副本。复查一次摘要也不能排除随后发生的外部改写。[Debian 配置文件政策](https://www.debian.org/doc/debian-policy/ch-files.html#configuration-files) · [Kubernetes 的归属与冲突](https://kubernetes.io/docs/reference/using-api/server-side-apply/) · [本仓失败事实 F22–F24](../agents/FAILURES.md#f22--本地-mod-覆盖复制失败后原文件消失)

**收益与代价。** 同一份差异同时用于“我要改什么”“为何没有删除”和“真正执行什么”。代价是维护角色、旧基线与权限。首个切片仅认领启动器实际发布的受管材料。既有实例没有可信清单时仍能按现状启动，下一次有明确授权的部署建立首个基线。用“两个实例共用库、一个人手写同名文件、旧配置被删、两个不同来源指向同一路径”四组反例逐项对照字节，才可扩大认领范围。

### 三　发布与恢复，只承认一次提交决定

**当前的关键事实。** storage 先保存 Applying，发布各条目和游戏 marker，再写 Committed。orchestrator 用该决定收尾 natives，临时收据可显式清理。AppService 随后另写实例的 LastInstall、install_revision 和真实隔离选择。登记失败时源码仍保留安装成功。可丢的统计与下一次启动必须知道的实际布局因此值得拆开。目标是把**持久受管修订**纳入同根文件事务，继续沿用 Committed 作为提交决定。目录数据库、任务页与另一卷的实例索引从这个结果更新。[当前提交顺序](../crates/ylmcl-storage/src/install.rs#L477) · [natives 恢复](../crates/ylmcl-orchestrator/src/natives.rs) · [提交后的实例记账](../crates/ylmcl-app/src/install.rs#L810)

1. **锁外准备，带上预期基线。** 固定材料证据、目标、请求身份、意图指纹和预览时的发布代次。下载到缓存只能证明材料已准备。动态安装器只在受约束的暂存区域运行。无法约束的外部步骤限定在隔离新实例或明确支持的操作范围。
2. **锁内恢复并重新比较。** 根租约协调同一物理写入范围，活动修订按受管实例和逻辑目标寻址，一个游戏根可容纳多个版本。相同请求和意图已提交则返回原回执。原操作的重试不应再增加安装代次。不同请求基于过期代次则重新规划。目录重新挂载或身份不明时重新观察，跨根共享可变目录不得冒充受当前租约保护。
3. **在同卷发布数据和记录。** 候选修订包括必要的已验证输出、实际布局和归属，可引用预写好的不可变清单。修订引用是根事务的一项，仍按当前约定最后发布游戏 marker，并在 Committed 落下前保留可撤销现场。恢复按日志决定撤销或完成收尾。可观察者先取得租约并恢复，再读修订。对未配合的外部读者，多文件原地替换不提供整树瞬时可见的保证。
4. **向另一卷或另一个窗口交付结果。** 以发布身份幂等刷新投影，迟到的旧结果不能覆盖新状态。请求在保留期内可从已提交收据找回。回执已过期或存在无法判定的外部副作用时，先核对现场再决定如何继续。特别要区分返回“操作 A 曾经成功”和“当前活动修订仍为 A”。

**本轮新增设计实验。** 我用可运行的显式状态枚举比较了四个规则。模型只有一个游戏根、一份材料、一个修订引用、一个可落后的目录投影及三条固定请求。A 与 B 从初始 O 制订计划。R 在 A 之后把材料还原成 O 的字节，但它有新的发布身份。逐步展开数据替换、引用替换、提交、进程退出、恢复途中再次退出及清理。只读观察器独立记录哪些提交决定已经发生，协议的准入与恢复不读取这个观察器。[模型源码与可重跑的完整反例](research/check-publication-model.mjs)

| 模型或对照 | 搜索得到的结果 | 它决定什么 |
| --- | --- | --- |
| 推荐规则组合 | 穷尽 **72 个可达状态、116 条转移**，其中 44 条为模拟进程退出边。四种可静止历史为 O、A、B、A→R。20 个可达的中断状态在不再退出且每步成功时，最多 4 个抽象步骤回到一致状态。 | 发布代次、收据查重、先恢复再读取、目录索引可重建，这四项可共存。 |
| 仅比较基线内容 | A 提交，R 还原原字节，旧计划 B 又被批准。 | **内容可以回到过去，写入权限和发布历史不能。** 内容摘要适合复用，发布身份适合协调写者。 |
| 以异卷目录投影宣告发布 | A 已提交并释放根，目录仍返回旧回执。 | 索引迟到时刷新或明确待刷新，不能据旧索引重做部署。 |
| 允许恢复前读取 | 新材料刚替换，进程退出，读到新文件配旧决定。 | 重开先恢复是读协议的一部分。 |
| 不查已提交请求的回执 | A 已提交后同请求重试得到冲突，原本成功的结果丢失。 | 重复交付请求必须返回可解释结果，不能靠“最新状态看起来一样”猜成功。 |

运行 `node docs/research/check-publication-model.mjs` 即可复核。模型假定根租约已串行化执行，统计省略了返回冲突或既有回执等不改状态的自环。这是协议研究，假定模型里的单步写入原子且持久、日志能保留前像、请求和收据在界定范围内、不受外部写者干预。真实 NTFS 的缓存重排、断电、损坏日志、多文件/多卷、natives、权限和活性均需另验。当前 atomic 对临时文件执行同步，父目录同步按平台分支处理，Windows 分支为空。下一层验收应让真实存储代码产生现场，独立子进程退出后重开两次，并另在目标卷/VM 模拟断电。CrashMonkey 说明有限操作组合可系统寻找崩溃反例，ALICE 的研究说明不同文件系统的持久性假设不能直接互换。仅增加 SQLite 或逐处调用 flush 都没有完成这项证明。[本仓原子发布](../crates/ylmcl-storage/src/atomic.rs) · [现有事务测试](../crates/ylmcl-storage/tests/install_transaction.rs) · [CrashMonkey/ACE](https://www.usenix.org/conference/osdi18/presentation/mohan) · [ALICE](https://www.usenix.org/conference/osdi14/technical-sessions/presentation/pillai) · [SQLite 的原子提交假设](https://www.sqlite.org/atomiccommit.html)

### 四　对象仓、目录索引与离线承诺分别管理

**现状与选择。** download 已有规范 blob、外部摘要别名、弱指纹的来源限制、使用租约与 GC。任务成功后常驻摘要已缩小，但 Tasks::load 启动时仍逐个读完整 JSON，历史翻页还会收集和排序摘要。Mod 列表在 Rust 枚举并读元数据后才交给虚拟列表。建议保持实例配置和用户文件的现有所有者，将缓存分为可驱逐材料、明确承诺保留的材料、可重建读索引。先试同一记录的轻量投影及有界会话内索引。按需返回行时，完整搜索要覆盖整个结果集，并说明仍在加载的元数据。[缓存身份](../crates/ylmcl-download/src/cache.rs) · [GC](../crates/ylmcl-download/src/gc.rs) · [启动读取](../crates/ylmcl-app/src/tasks.rs#L386) · [Mod 行构造](../crates/ylmcl-app/src/mods.rs)

如果跨实例关系查询、重开历史和磁盘枚举持续主导耗时，再把 **SQLite WAL 放在本机数据目录做派生索引**。以已发布修订和观察代次标记索引内容，删除索引后能从权威来源重建。WAL 支持读写并发但只有一个数据库写者，网络共享目录不是这种部署的合适默认。redb 适合点查，关系查询和二级索引则由本项目维护。对于已有目录的外部修改，先用重新枚举校正，只有长列表频繁重返才评估按需文件观察。Git FSMonitor 展示了用变化提示省去全盘扫描。Windows 的 ReadDirectoryChangesW 缓冲溢出会丢失详细变化，此时必须重新枚举。会话退出、驱动器离线、游标失效都使“没有收到事件”失去证明力。[SQLite WAL](https://www.sqlite.org/wal.html) · [redb](https://github.com/cberner/redb) · [Git FSMonitor](https://git-scm.com/docs/git-fsmonitor--daemon) · [ReadDirectoryChangesW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-readdirectorychangesw)

**离线是一组具体承诺。** 浏览目录可复用仍允许缓存的公开元数据。当前目录按来源偏好单飞，成功缓存 120 秒、错误缓存 2 秒。条件请求的验证器须绑定具体来源和响应表示，304 可省正文，仍需网络往返。离线启动依赖本机已具备的环境与合法可用的身份。离线再部署或回退还需要完整物料、合适的工具和可验证输出。只给选定的修订建立持久保留根，向用户说明留存代价。可移动盘失联时不能据此判定引用消失。物料仍可补取的普通下载缓存继续允许驱逐，恢复副本与用户文件不参与该 GC。成本主要是失效、磁盘预算和跨进程协调。以原站消失、缓存损坏、观察溢出、旧盘重挂和同一账号状态变化五种条件分别验收。[来源缓存](../crates/ylmcl-app/src/catalog.rs#L54) · [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111.html) · [既有架构与引用边界](ENGINEERING-REFINEMENT.md)

### 五　执行资源分开限额，内存按寿命归还

**现状与选择。** 保留 Tokio/reqwest/rustls 为控制与网络路径，沿现有 DownloadRuntime、来源自适应、Compio 小文件写入及有界 channel 发展。网络许可表达 CDN 压力，磁盘队列、打开文件数、解压/哈希 CPU 与在途字节有自己的上界。每个父作业拥有子任务、临时文件、取消门和发布屏障。文件可并发准备，发布阶段要等待已经交给内核的操作收尾。例如准备资产时先取得可容纳响应的字节预算，让填满的队列阻止继续读入，已完成网络读取的阶段尽快归还网络许可。不能让一组线程全部持许可等同一资源才能前进。Modrinth App 本身就把 API、网络和文件 I/O 的许可拆开。Reactive Streams 的需求反馈适合借作边界合同，无需整套引入流框架。[现有准备流水线](../crates/ylmcl-orchestrator/src/prefetch.rs) · [来源准入](../crates/ylmcl-download/src/admission.rs) · [Modrinth Rust 状态](https://github.com/modrinth/code/blob/1d0aac58b5f22a00d921e9b68db574ea82ede8cb/packages/app-lib/src/state/mod.rs) · [Reactive Streams](https://www.reactive-streams.org/)

**数据结构与并发原语。** 一次解析保留有序 Vec、稳定逻辑 ID 和按需查表，多视图共享不可变文档。优先移出大列表热行中不必立即构造的描述、图像与绝对路径。借用、Bytes、批次持有的 FileLease 可以避免无意义的复制，同时明确最后一个读者何时释放底层资源。将“持租约可读取的已校验对象”和普通 PathBuf 区分，复用现有 CommittedInstall 约束收尾。高频计数可本地合并，带多字段不变量的状态保持短锁。不能把旧统计窗口中的字节刷新进新代次，取消、失败和退出均须结算。ArcSwap 适合读远多于写且需一致快照的局部区域，若重建大快照或旧读者延长峰值内存，保留原 store。Rust 类型能约束本进程的资源寿命，外部文件的当前内容仍需要现场证据。[小文件暂存](../crates/ylmcl-download/src/asset_writer.rs) · [缓存读取租约](../crates/ylmcl-download/src/cache.rs) · [ArcSwap 的适用场景](https://docs.rs/arc-swap/latest/arc_swap/)

**为何保留运行时与分配器。** 三个 Rust 二进制已经使用 mimalloc。它负责 Rust 分配，WebView 与 JVM 有独立堆。当前 Windows 宿主在游戏窗口可见且用户选定后才回收 WebView，调用分配器收集及工作集修剪。最小化时的 WebView2 低内存提示允许脚本继续运行。已知长度、满足校验条件且至多 64 KiB 的小文件，其单块响应能移交已有 Bytes，多块会拼接。TLS、摘要与同步仍需工作。默认来源从 16 起步，128 个小文件槽、每来源并发和全局预算应分别解释。Linux 目标编入 io_uring/polling 与普通写入回退，未据此认定已在实机命中。只有整条负载证实减少了跨线程转移、CPU 或尾延迟，才考虑统一为 thread-per-core。EcoQoS 可在目标 Windows 机上作为**后台工作**的独立实验，用游戏运行期间的交互、完工时间与耗电共同判定。[窗口回收](../frontend/src-tauri/src/window_memory.rs) · [mimalloc 3.3.2 的收集入口](https://raw.githubusercontent.com/microsoft/mimalloc/v3.3.2/src/theap.c) · [Compio](https://docs.rs/compio/0.18.0/compio/) · [Windows QoS](https://learn.microsoft.com/en-us/windows/win32/procthread/quality-of-service)

验收比较回环冷装、暖缓存维修、大文件续传、来源总限速和“后台安装时查询 Mod”。记录完整墙钟、CPU 秒、有效负载与重试流量、物理写入、进程私有提交及取消到最后一次 I/O 的延迟。若降低排队只换来吞吐下降，或小实例为全局调度器支付更高固定成本，缩回对应生产者的局部限额。SHA-1、MD5 等按实际来源协议校验，独立消息可批量 SIMD，单流不能任意切片后拼摘要。每条性能结论都带上缓存、硬件与输入条件。[既有底层实验](research/SYSTEMS-ENGINEERING-2026-11-29.md) · [F09–F15](../agents/FAILURES.md#f09--低信号门槛让已开始的并发试探无法结束)

### 六　进程边界服从寿命，权限跟随实际所有者

桌面与 CLI 内嵌服务。普通玩家窗口会查询一次套件安装指针，服主 UI 正文和管理器按需加载。玩家 JVM 可独立存活，服主 JVM 由独立管理器的 Windows Job Object 约束。继续保留此拓扑。受管游戏的 Child、日志与租约由 runtime 持有。重开后的历史记录只能保守观察。需要准确辨别复用 PID 时，应从真实句柄读取宿主和游戏的内核创建时间，和 PID 一起匹配。权限不足或旧记录缺身份时保留未知，停止或接管另有权限判断。短期账号令牌仅在内存按有效期使用，Windows 用户级 DPAPI 保存刷新凭据，账号代次阻止迟到刷新覆盖更新后的账号。下载或安装器日志、诊断导出、清单键均不能变成凭据副本。[运行账本](../crates/ylmcl-app/src/runtime.rs#L451) · [账号单飞与代次](../crates/ylmcl-app/src/auth_service.rs) · [服主管理器](../crates/ylmcl-server-suite/src/transport.rs) · [GetProcessTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes)

同仓共享编译期领域适配器，可独立升级的官方能力保留签名包、协议版本和命名管道。VS Code 的独立 extension host 提供了按扩展执行环境划边界的实例。未来若第三方只需提供纯元数据变换，可以比较 WIT 接口、受限宿主能力与普通声明式规则文件。先明确允许的输入、输出、资源预算和维护者。若用户只要求 GUI 退出后继续一个大文件下载，Windows BITS 也是局部替代。它不负责加载器处理器、游戏根租约和提交回执。只有任务整体要跨进程接管时，才值得为玩家侧增加完整服务。验收同一份 EXE/套件在未启用、已装未开、管理器工作、窗口销毁与换版五种状态下的进程、句柄、读盘和拒绝新工作的行为。[签名套件装载](../frontend/src-tauri/src/suite_install.rs) · [VS Code Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host) · [WIT](https://component-model.bytecodealliance.org/design/wit.html) · [BITS](https://learn.microsoft.com/en-us/windows/win32/bits/about-bits)

### 七　视图以快照重建，交互保有自己的寿命

**状态与 IPC。** 保留 Rust contract、Tauri 命令、可靠查询、可合批 Channel 和二进制资源协议。命令传意图，列表传分页投影与修订，进度传可丢中间样本，大图传经过校验的原始字节。窗口先订阅再读快照，读取中收到的新变化合并后补读。服务代次不同、游标过期或丢消息时回到快照。CLI 或其他进程的写入须通过持久修订重新对账。etcd 的按修订 watch 和历史压缩说明了游标必须有有效范围。在单机上借这个语义即可。现有任务合批已按积压采用 33/66/132 ms，终态有独立通道与状态查询，服务器日志另有分代游标和空闲退避。先比较正式 Serde 样本的跨语言消费与 ts-rs 构建期生成，只导出真实 wire，保留手写展示表单和边界校验。特例映射或生成器维护代价超过防漂移收益时，保留样本对照。此前任务摘要 8 个字段和 7 种状态的名称一致，null、字段省略、开放 JSON 与大整数才是更有价值的反例。[任务 wire](../crates/ylmcl-contract/src/tasks.rs) · [Tauri 订阅](../frontend/src-tauri/src/service.rs#L156) · [ts-rs 的 Serde 支持](https://docs.rs/ts-rs/latest/ts_rs/) · [etcd watch 的修订语义](https://etcd.io/docs/v3.6/learning/api/) · [Tauri Channel](https://v2.tauri.app/develop/calling-frontend/)

**渲染与艺术完成度。** React 19、Zustand selector、虚拟化与按需 WebGL 各管一个时钟。业务事实变化时更新投影，用户交互改变选择、焦点或滚动锚点，动画帧只改变呈现。用稳定条目 ID 在重建后恢复筛选、锚点和键盘位置，目标消失时把焦点还给可见列表。系统减少动态时仍响应直接输入。默认优先 transform/opacity，实际比较大面积模糊、叠层与核显显存。诊断开发版统计无关组件提交，正式窗口量输入到可操作的延迟。若 React 渲染仍是主因，先对一块工作区比较 React Compiler 的构建期记忆化与现有选择器，记录正式工件帧时、包体和构建耗时。Solid 的细粒度响应直接更新依赖的 DOM 节点，却也意味着替换组件与测试生态。它并不能缩短 Rust 枚举 JAR 或跨进程传输的时间。[现有状态接口](../frontend/src/lib/store.ts) · [玩家 GPU 场景](../frontend/src/lib/vanilla26/scene.ts) · [React 外部快照](https://react.dev/reference/react/useSyncExternalStore) · [React Compiler](https://react.dev/learn/react-compiler/introduction) · [Solid 的更新模型](https://raw.githubusercontent.com/solidjs/solid/main/README.md) · [Chromium 渲染管线](https://developer.chrome.com/docs/chromium/renderingng-architecture)

**保留一个能击败主线的对手。** 同一 AppService 上做 Slint 工作区可以比较摆脱 WebView 进程组后的冷启动与内存。Qt Quick 的专有渲染线程、GPUI 的自绘路线都显示线程和呈现模型会改变整套产品责任。AccessKit 在 Windows 提供 UI Automation 适配，语义树及控件关系仍需应用提供。对照必须包含中文 IME、读屏、文本选区、多 DPI、低端 GPU、设备丢失及原有服主 HTML 的成本。只有用户功能等价且整机获益稳定，才选择新壳。JSON→FlatBuffers 或 WebView2 共享缓冲同理，先比较精简投影与二进制响应，给映射设所有者、字节上限和窗口销毁时的释放时刻。[Slint 后端](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/) · [Qt Quick Scene Graph](https://doc.qt.io/qt-6/qtquick-visualcanvas-scenegraph.html) · [GPUI](https://gpui.rs/) · [AccessKit](https://raw.githubusercontent.com/AccessKit/accesskit/main/README.md) · [WebView2 共享缓冲](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2sharedbuffer)

### 八　服主数据完整，人的操作也要完整

当前服主套件在独立管理器中运行服务器，维护配置草稿、解析日志、持有世界锁，制作停服快照。客户端可共享来源、校验、归档与租约原语，Paper 布局、分端材料及停服条件仍属于服主域。三项业务给目标架构施加了不同的检验。

| 业务及当前实现 | 选择、收益与代价 | 验收与替代 |
| --- | --- | --- |
| 配置编辑已有原文、标量范围、草稿与基线哈希。 | 保留原文为权威，局部补丁只改目标区间。文本视图和文件字节使用不同坐标，改变格式的代价由显式操作承担。CodeMirror 的变更映射可用于复杂连续编辑，当前简单字段沿用已有数据结构。 | 对同一字符串试验得到 textarea 位置 11、原始 JS 位置 12、UTF‑8 字节位置 18。覆盖注释、续行、重复键、复杂 YAML、中文和 CRLF，外部同时修改时返回冲突。[配置编辑器](../server-suite-ui/config-editor.js) · [CodeMirror 的位置映射](https://raw.githubusercontent.com/codemirror/state/main/src/change.ts) |
| 原始输出分流写盘，Rust 分类与聚合，前端读有界尾部。 | 把“服务仍在产生日志”“管理器观察到 ready/TPS”“人正选取的行”分开。选择期间冻结有上限的阅读快照和原生节点，采集继续。慢展示通道直接丢消息可能损失 ready 事实。需要更强隔离时，比较先记录必要事实再采样，或由 JVM 直接写文件、管理器按流尾读。 | 验证 F61、代次变化、静默后的首条输出、磁盘满与有界内存。JVM 直接重定向会改变缓冲与就绪延迟，双流只各自有字节顺序。原生选区不能靠原地更换被选节点恢复。[采集](../crates/ylmcl-server-suite/src/runtime.rs) · [F61](../agents/FAILURES.md#f61--持续输出淘汰已选日志行时原生选区折叠) |
| 当前每代保存完整清单与 SHA-256。相邻已发布快照可硬链接，CoW 或有界复制生成独立目标。 | 保持逻辑完整、物理按条件复用，定期验证选定代次能否实际读回。跨历史快照的硬链接共享损坏范围，恢复到活服要独立可写。世界区域、玩家数据和配置按已知范围分别处理。 | 核对复制/克隆结果、物理新增空间、停服与恢复时长、历史损坏涉及的代次。先隔离恢复，再实际进服、保存退出。若大区域文件的小改动连续多代造成大量新增物理字节，再做分块原型。[完整恢复](../crates/ylmcl-server-suite/src/backup.rs) · [局部恢复](../crates/ylmcl-server-suite/src/rollback.rs) · [restic 的读数据校验](https://restic.readthedocs.io/en/stable/045_working_with_repos.html) |

### 九　构建参数、交付信任与验证共同设计

桌面独立 release profile 为 s 级优化、LTO、单 codegen unit、strip、unwind。根 workspace 有自己的 profile。保留双锁与制品边界。安装流水线的故障合同限制了这里的编译选择。当前实现通过 JoinError 将任务 panic 转成可等待的失败终态。把 release 切到 `panic=abort` 会让宿主退出，从而改变这个合同。优化体积前先用实际发布 profile 验证故障隔离。比较 s/2、薄 LTO/现有 LTO、构建时间、冷/暖启动与完整安装。PGO 仅在稳定的 CPU 热点上训练，并用留出的包和机器交叉验证。[桌面 profile](../frontend/src-tauri/Cargo.toml) · [流水线终态处理](../crates/ylmcl-app/src/lib.rs#L752) · [其独立行为测试](../crates/ylmcl-app/tests/app_service.rs#L799) · [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) · [rustc PGO](https://doc.rust-lang.org/rustc/profile-guided-optimization.html)

**字节一致、发布者受信和构建输入可追溯需要不同证据。**当前套件签名已覆盖逐文件摘要，宿主用内置公钥校验。上一轮实际调用桌面源码指纹谓词，套件打包读取的 9 份独立 UI 输入均在其范围之外。给主程序与套件分别记输入清单、工具链、feature、公钥指纹、输出摘要及实际验过的配对，优先从打包器的真实输入派生。ZIP 的条目次序与时间、签名前有效载荷、最后容器各自核对。SLSA 和 in-toto 可以借用 subject、构建者与材料的语义。只有公网自动更新成为产品承诺时，再引入 TUF 式版本、过期、密钥轮换与恢复流程，并把自动更新的新鲜度策略与用户主动选择旧签名包区分。离线及本机时间不可靠时要有独立的验证和交互约定。[套件打包](../scripts/pack-server-suite.mjs) · [宿主验签](../frontend/src-tauri/src/suite_install.rs) · [桌面指纹](../frontend/scripts/candidate-fingerprint.mjs) · [SLSA provenance](https://slsa.dev/spec/v1.1/provenance) · [in-toto Statement](https://github.com/in-toto/attestation/blob/main/spec/v1/statement.md) · [可复现归档](https://reproducible-builds.org/docs/archives/) · [TUF 规范](https://theupdateframework.github.io/specification/latest/)

## 值得保留但有采用门槛的技术

这些对手方案可能在自己的负载上胜过主线。下表给出触发条件、需支付的成本与一次可以否决它的实验。它们均不阻塞首个部署引擎切片。

| 当前方式 → 候选 | 适配场景与可取得的收益 | 技术成熟度、代价和淘汰实验 |
| --- | --- | --- |
| 普通真实目录 → **composefs 式元数据与内容分离，或 ProjFS 按需物化** | 受控的大型只读内容库里，如果实际访问集合远小于包体，可复用对象、缩短首次准备。composefs 的 EROFS 元数据树与独立内容提供了可借用的数据模型，Windows ProjFS 是另一种平台实现。 | 机制已有实现，Windows 整合待证。需维护 provider、预取、离线策略、故障和卸载。比较首次可玩、运行中首次读缺件的长尾、断网以及空间。若把卡顿转移到游戏线程，就维持预先物化。[composefs 设计](https://github.com/composefs/composefs/blob/ec2573a0f68f548ae91f3e10acc990a08f9122dc/README.md) · [Windows ProjFS](https://learn.microsoft.com/en-us/windows/win32/projfs/projected-file-system) |
| 上游整文件摘要与断点 → **经证明的分片读取，例如 Bao** | 自己控制发行格式且能提供受信根摘要、分片证明的大制品，可在部分下载时验证对应字节并更细地恢复。普遍的 Mojang 或 Maven 整文件 SHA‑1 不提供这样的证明。 | 技术专门化，需生产端、协议和额外元数据。只对自有受控工件比较中断重取量、证明开销、CPU 和总墙钟。继续按第三方协议校验其原始字节。[Bao 的验证流与切片](https://github.com/oconnor663/bao) |
| 全目录清单、整文件复用 → **FastCDC/casync 式内容定义分块** | 多代大型世界区域文件小幅变化、文件系统又无法高效克隆时，块级重用可能降低物理空间和跨盘传输。 | 算法成熟，产品运维成本高。新增块索引、GC、损坏隔离和恢复依赖。用连续多代的真实规模副本对比**新增物理空间、读放大、停服时间、完整恢复时间**。只看分块内核吞吐不足以立项。[FastCDC 原论文](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia) · [casync](https://github.com/systemd/casync) |
| JSON 摘要与有序集合 → **SQLite、redb 或 rkyv 映射索引** | 数万条历史、元数据频繁点查或跨集合检索时，比较持久索引与轻量读取。关系查询偏 SQLite，点查可比 redb，稳定只读批次可试映射表示。 | 工具可用，格式、映射寿命、跨版本失效与重建增加成本。损坏或丢弃索引后必须得到同一权威结果。若常见小库变慢或瓶颈在 JAR 打开与磁盘，停在更小的改造。[SQLite 适用范围](https://www.sqlite.org/whentouse.html) · [rkyv](https://docs.rs/rkyv/latest/rkyv/) |
| 现有传输、CPU 哈希与按需绘制 → **专用 I/O、GPU 或跨进程共享缓冲** | 本地读取高速盘的大量资产、持续的大二进制流与 HTTPS 下载写盘有不同瓶颈。DirectStorage 面向游戏资产加载。io_uring 的零拷贝接收另有网卡和队列要求。 | 平台机制存在，默认桌面适用性待测。记录编入、实际选中和实际命中三层结果，比较完整业务、低端设备、CPU/GPU 占用、数据校验及回退。单块 Bytes 移交不能推出端到端 DMA 已实现。[DirectStorage](https://github.com/microsoft/DirectStorage) · [Linux 零拷贝接收](https://docs.kernel.org/networking/iou-zcrx.html) |
| 有界模型与真实文件夹具 → **TLA+/TLC 或确定性模拟** | 若未来引入跨进程接管、并行发布或多个可独立回收的保留根，状态空间可能超过手工审查能力。可把作业、租约和恢复条件写成独立规格。 | 工具成熟，规格和实现会漂移。先拿已知反例证明模型有辨别力，再将真实实现轨迹投影到规格的动作。若小型穷举和实盘负例已能覆盖变更，就保留现有工具。[TLC](https://github.com/tlaplus/tlaplus) · [FoundationDB 的模拟与实机验证](https://github.com/apple/foundationdb/blob/main/documentation/sphinx/source/testing.rst) |

## 性能成本的下界

对每种场景先说清必须支付的工作，优化才有可比较的对象。

- **冷部署。** 在整文件传输且缓存无命中时，理想有效数据量是缺失的不同对象的字节总和。镜像数、实例数与重试次数分别计量。解密、校验、生成物和发布决定额外的 CPU 与磁盘成本，多个并发阶段的累计耗时不能简单相加。
- **暖维修。** 受管目标已验证且符合当前修订时，重写材料字节应为零。独立可写副本可能有复制开销。外部目录任意可改又没有可靠变化记录时，遍历或校验可能覆盖全部文件。要同时取得强现场校验和次线性重开成本，必须有可信失效证据，或明确把完整核验延后到写操作之前。
- **窗口与日志。** 界面可只传可见行和少量预读，完整搜索仍需后端覆盖全数据。游戏运行期间宿主、渲染进程和 JVM 分开采样。对于无限输出与任意慢的磁盘，有限内存、无损留档、JVM 永不反压三者无法同时无条件成立，应明示失败与显示采样策略。
- **小实例的反面检验。** 单个原版、无历史、用户一周仅启动一次时，常驻服务、全库哈希、同步构造全部解释文字都可能是净损失。首次交互前只取得必要事实，详细解释按需生成。性能候选须同时报告这条低负载路径。

## 极客精神怎样成为玩家的能力

首个用户可见入口建议叫**“解释本次操作”**。普通用户只看到安装或启动结果。展开一项材料，CLI 与桌面从同一份证据给出组件或覆盖规则、校验依据、实际取得途径和发布位置。玩家可以进一步查看本次是核对本地目标、读缓存复制还是新下载，以及最后是哪次事务完成发布。对只存汇总收据的旧实例，逐文件去向显示未知。零网络字节可以同时出现在“无需替换”和“从缓存写入实例”两种完全不同的操作中。历史 F15 就是一个已证实的反例。[受管文件解释设计](research/SYSTEMS-ENGINEERING-2026-11-29.md#先让引擎能解释自己的决定) · [F15](../agents/FAILURES.md#f15--零文件替换不等于没有事务提交) · [Nix why-depends](https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-why-depends)

“为什么这样做”由有限的计划理由和收据回答。“哪里耗时”才开启追踪，按 task/execution/transaction/session 的真实关联输出有界阶段记录。前端重建后另记时钟起点，跨进程先关联请求与响应，校准后再比较绝对时间。用 WPR/ETW 分离等待、CPU、缺页与系统 I/O，必要时输出可由 Perfetto 查看的一次操作时间线。默认不开逐材料日志、不采私人路径与令牌。失去诊断样本不能改写业务事实。这使普通模式安静，也允许懂行的人验证每一句性能主张。[本仓计量口径](../frontend/NATIVE-PERFORMANCE.md) · [Git Trace2](https://git-scm.com/docs/api-trace2) · [Windows Performance Recorder](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/windows-performance-recorder) · [Perfetto 追踪输入](https://perfetto.dev/docs/getting-started/other-formats)

## 既有证据究竟支持什么

| 来源与条件 | 已得到的结果 | 对本报告的约束 |
| --- | --- | --- |
| Windows 上的研究用 release CLI。两批、6 种条件、每种每批 12 个新进程，热文件缓存，合计 144 次，工件含当时尚未提交的产品候选。 | 查询同一份空实例列表，0 条历史的两批中位数为 **36.9 / 35.7 ms**，192 条小历史为 **58.0 / 57.4 ms**，仍是 192 条、额外 48 MiB 正文为 **66.1 / 66.4 ms**，输出始终为 17 字节。 | 先分开量枚举/打开文件和解码。正文解析不能解释全部开销，CLI 命令时间也不能替代桌面首屏。[原始计时](research/cli-read-baseline-2026-11-29.json) |
| 同一组 CLI 实验中的 Mod 查询。独立普通文件，各含相同合成 Fabric 元数据与 128 个小资产。 | 0 个 JAR 为 **37.9 / 35.7 ms**，64 个为 **48.7 / 47.5 ms**，512 个为 **122.3 / 121.6 ms**，末组 JSON 输出 264,102 字节。 | 首批可操作有后端读盘、行构造、传输和渲染四段，虚拟化只覆盖其中一部分。要在真实大型包测每段。[复现脚本](research/measure-cli-reads.mjs) |
| 独立 Rust 高写频计数，两批共 128 个计时样本，带单线程对照，没有网络、哈希或应用 I/O。 | 四线程共享一个原子 **23.68 / 22.69 ms**，不同原子同一段 64 B **23.02 / 22.10 ms**，各自 64 B **4.11 / 4.21 ms**，每 64 次本地合并 **1.01 / 0.95 ms**。 | 先问谁在写、多久需要对外可见，再选同步原语。缓存行大小、机型与负载要记录，实验没有测得 L1/L2 命中率或启动器提速。[原始样本](research/systems-probes-2026-11-29.json) |
| 两份全新隔离 Edge 158 profile，生产终端与虚拟列表 JS、原生 Range、受控 IPC/时钟。 | 1,000 行尾部选择 10–12，累计再收 5 行仍完整，累计追加 13 行后折叠为空。选择 990–992 的对照一直完整。 | 人的阅读状态不能由实时尾部淘汰决定。F61 仍待产品修复，最终另验签名 WebView2 和实际系统复制。[复现与范围](research/SYSTEMS-ENGINEERING-2026-11-29.md#实验二-选区必须拥有自己的阅读寿命) |
| 既有 Windows 工件的独立交接记录。 | 可见游戏窗口后 WebView 子进程由 **6 到 0**，宿主工作集 **42.12 → 8.22 MiB**，私有提交仍约 **104 MiB**。另次 1,024 × 4 KiB 回环冷装三对中位数 **9.550 → 8.841 s**。跨盘第一份快照为物理复制，第二份复用 258 个硬链接，该盘组 CoW 命中为 0。 | 三个不同场景各说明一件事，不能合成为总倍率。当前研究未新增公网速度、低端 GPU、Linux 实机、断电或游戏内保存证据。[历史工件与验收口径](../agents/CURRENT.md) |
| 本轮发布模型 | 72 个可达状态、116 条转移，撤掉四项保护各产生可重放的反例。 | 它验证设计中的因果顺序，后续还需证明代码能产生相同轨迹并满足目标卷持久性。[运行模型](research/check-publication-model.mjs) |

## 价值、成本与实施顺序

下表的成本是熟悉本项目的一名工程师完成**首个可独立验收的切片**的粗估。已有工件、代表性测试包与 Windows 环境可用。全面推广、额外硬件和真人游戏验收另计。各行共享前置工作，不可直接相加为承诺工期。

| 优先级与决策 | 价值 / 成熟度 | 首段投入与所有者 | 通过门槛或停止条件 |
| --- | --- | --- | --- |
| P0 共享环境解释 | 兼容与维护价值高，现有图和适配器已成形 | 3–6 人周，core 与 app 的来源适配 | 原版、处理器包、旧外部目录三种输出有独立依据。仅合并已经证明等价的规则。 |
| P0 归属与同根受管修订 | 用户数据与恢复价值最高，原语成熟，新持久合同待验 | 4–8 人周，storage、orchestrator、instances | 旧目录可读、同一请求可重试、过期计划被拒、恢复后字节与收据一致。模型之外做真实进程中断。 |
| P0 制品边界与可解释证据 | 能绑定验证和答复玩家，已有签名与收据基础 | 1–2 人周接入一对制品，解释一条材料另约 2–5 人日 | 改动套件 UI 能识别相应制品，解释能区别本地、缓存和网络，缺证据时返回未知。 |
| P1 有界执行和资源归还 | 大包及混合负载价值高，运行时成熟，策略须本机测 | 2–5 人周，download/orchestrator/宿主 | 减少完整等待或给出明确上界，取消与精确结算经得起竞争，普通小实例的固定成本可接受。 |
| P1 本地查询、协议与窗口 | 高频操作价值高，分页、selector、虚拟化均有基础 | 2–4 人周，app、contract、Tauri、React | 首批行、完整搜索、视图回收、失效重读、焦点与中文输入均经真窗验证。无瓶颈的入口保留。 |
| P1 服主原文、阅读与恢复 | 对服主信任价值高，基础实现成熟，F61 有明确反例 | 阅读快照 2–5 人日，多代恢复演练 2–4 人日，套件独立推进 | 未编辑区间字节一致、跨淘汰点选区保留、恢复副本可写且旧代次不受影响。 |
| P2 索引、PGO、专用内存/I/O | 按场景产生价值，库成熟，热点与整机效果待证 | 每个 1–3 人周原型，归对应所有者 | 用预先约定的正常/极端两组负载、留出数据及独立机器复测。收益在噪声内即保留现状。 |
| 条件性改道（代理、原生壳、整树代次、CDC、公开更新或插件运行时） | 上限可能高，各自解决不同的产品承诺 | 原型以数人周计，完整替换以人月计，每次独立评估 | 分别需要跨宿主接管、渲染器可归因成本、布局完全可控、长期快照空间压力、远程发布或独立第三方能力。 |

**第一步贯通语义。** 选一款真实 Forge/NeoForge 包、一个普通原版和一个已有外部旧实例。冻结输入，生成三种输出，记录 Java/加载器选择依据。在隔离夹具将现有路径与新解释对照，再切换实际安装或维修入口，并让启动端复用已证明共同的规则。切换后删除不可达的重复实现，Rust contract 与 CLI/Tauri/TS 消费者同步更新。历史版确有不同语义的分支保留在相应 adapter。

**第二步贯通发布。** 让一个具备归属的受管目标走完“预览、材料准备、发布、故障后重开、解释回执”。再加第二个实例共享一个库，一个手工 Mod、一份变过的配置、一次缓存缺件和一次过期计划。从模型反例反推存储子进程的中断点。收据切换后，原实例登记只投影本域需要的摘要，根外登记写失败不改变已发布的决定。评价暖维修时，已验证且相同的受管材料重写字节目标是零，租约、验证读与记账另计。全链结果按下载、提交、可见窗口、进世界和保存退出分别举证。

**第三步只扩最值钱的边界。** 让真实窗口从打开同一套数据走到首次可操作、滚动、启动、窗口回收和退出恢复，再用普通小实例测固定成本。交替 A/A 和 A/B，带上制品 SHA、OS/CPU/盘、WebView/JVM、缓存、来源与负载。样本量配合所要辨别的差异。若主要时间在上游等待或游戏自身，则保持核心简单。若可定位到读取、排队、序列化或渲染的一端，再实施对应切片。

### 阅读与复核入口

[当前实现](ARCHITECTURE.md) 与[接口索引](INTERFACES.md)说明今天由谁负责。[前轮架构详解](ENGINEERING-REFINEMENT.md)保留各层论证与数据流草图。[系统研究附录](research/SYSTEMS-ENGINEERING-2026-11-29.md)对应两张参考图的底层专题。首轮 14 项调查已分别落到正文的 Java/旧包、故障恢复、首屏与诊断、进程身份、制品、连续性、Mod、wire、HTTP、磁盘调度、备份和编译选择中。直接比较实现的 HMCL、Prism、Modrinth、packwiz 和 composefs 链接已固定到本轮核过源码的提交。本报告交付技术选择和验证设计。NeoForge/Java 组合、真人账号、实服、低端核显、Linux 驱动及真实游戏世界的证据边界继续以[主仓交接](../agents/CURRENT.md)为准。
