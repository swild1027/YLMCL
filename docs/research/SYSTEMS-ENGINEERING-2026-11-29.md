# YLMCL 的极客精神如何落到系统设计

2026-11-29。两张参考图强调按需隔离、页回收、数据导向、I/O、IPC、无损编辑、快照与原生交互。本次研究沿用[部署引擎架构](../ENGINEERING-REFINEMENT.md)，把这些主张转成可以观察的行为。基线为 `main@037c36336cd7a391eec2cfa5dec4658491aa67d9`。文中区分已提交实现、主树既有未提交候选、本轮复现以及建议的设计。

**建议让玩家选中本次操作中的一个文件，就能在本机看到为什么需要它、字节从哪里来、如何校验，以及哪次事务发布了它。** 普通玩家仍然只需点“安装”或“启动”。希望深挖的人可以沿同一份计划和收据追到具体文件、线程或系统调用。未开启诊断时，玩家模式不应为服主管理、逐帧仪表或逐块追踪额外支付常驻成本。

## 先让引擎能解释自己的决定

建议将“解释本次操作”做成部署引擎的只读查询，CLI 与桌面调用同一个 AppService。以两份整合包共用一个库为例，计划给出依赖它的组件、选择规则、逻辑目标和预期校验依据。执行结果给出实际来源、缓存命中、传输字节、发布或跳过的原因。“本地目标已符合”“从缓存复制”“本次从网络取得”是三种不同结果，零网络字节本身不能区分前两种。若无法确定已有本地文件的上游来源，就明确显示“本机观察到的内容”。这样才能区分“已下载”“已校验”“已发布”和“游戏已实际加载”。[现有版本图与计划](../../crates/ylmcl-core/src/install_plan.rs) · [缓存与来源别名](../../crates/ylmcl-download/src/cache.rs) · [受管文件事务](../../crates/ylmcl-storage/src/install.rs)

这里有两个不同寿命的接口。**解释决定**复用已解析环境、有限的理由和事务收据，关闭窗口后也能查询可持久重建的部分。**诊断花费**只在主动录制时关联 execution ID、事务 ID、运行会话、阶段计时和资源计数。缺失采样显示未知，诊断流丢失不能改写业务结果。理由文字按需生成，重复的规则引用共享一份。旧实例只有汇总收据时，无法重建的逐文件结果显示未知。可选追踪只导出明确允许的字段，不记录原始凭据、私人路径和临时签名 URL。Nix 的 why-depends 可沿依赖关系回答“为何存在”，Git Trace2 则把细粒度结构化追踪留给显式启用的目标。YLMCL 可以借用这两个接口思想，继续使用自己的事实所有者。[Nix why-depends](https://nix.dev/manual/nix/stable/command-ref/new-cli/nix3-why-depends) · [Git Trace2](https://git-scm.com/docs/api-trace2)

## 实验一　四个线程写的是同一个数，还是同一条缓存行

主树未提交候选已把来源接收字节移到 `AtomicU64`，每块响应还会累计任务网络字节。这里有两个问题。多个核写同一个计数器是真共享，给它加填充也仍在写同一个值。多个核各写自己的计数器，但这些计数器挤在同一缓存行，则可能发生伪共享。放宽到 `Relaxed` 能满足独立计数语义，仍需要维护该内存位置的原子性与缓存一致性。[候选来源计数](../../crates/ylmcl-download/src/admission.rs) · [接收字节路径](../../crates/ylmcl-download/src/manager.rs) · [Linux 内核的伪共享说明](https://docs.kernel.org/kernel-hacking/false-sharing.html) · [Rust 原子顺序](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html)

我用独立 Rust 探针对同一份计数工作做了两批轮换。Windows x64、Ryzen 9 9955HX3D、rustc 1.99.1、优化级别 3。每线程 1,000,003 次逻辑事件，每次增加 4096。验证退出后的精确总数，批量模式最后剩余的 3 次也计入。计时从工作线程就绪后开始，包含起止栅栏。每个条件预热一次、每批 8 轮，另设单线程对照。未绑核，未采 PMU，整个探针没有网络、磁盘读写或哈希工作。[复现源码](probe-cache-lines.rs) · [全部原始轮次与工件指纹](systems-probes-2026-11-29.json)

| 四线程计数方式 | 第一批中位数 | 第二批中位数 |
| --- | ---: | ---: |
| 所有线程逐次写同一个原子 | 23.68 ms | 22.69 ms |
| 各写各的原子，四个值放进同一段 64 B 对齐空间 | 23.02 ms | 22.10 ms |
| 各写各的原子，每个值独占 64 B 对齐空间 | 4.11 ms | 4.21 ms |
| 每线程本地累加，每 64 次合并到同一个原子 | 1.01 ms | 0.95 ms |

这组对照改变了选型顺序。**先决定谁写、多久需要让其他线程看见，再决定用哪种原语。** 一线程时前三种方案的两批中位数均在 3.7–4.4 ms。四线程的差异支持在真实下载回放中检查同一来源高频写入的成本，尚不能说明它已经是启动器瓶颈，更没有测得 L1/L2 命中率。若实际每块到达都被网络或磁盘等待隔开，保留一次简单的原子加法很可能更划算。

建议只对**可延迟的统计**试验按 worker 或活动传输聚合，并在采样期限、取消、失败和结束时结算。设置变更会重置来源观察窗口，迟到的旧窗口统计必须能分代。限速扣账、文件完整性、取消与提交竞争属于不同语义，继续由精确的预算与阶段门维护。减少深拷贝也应先区分 `Arc::clone`、字符串复制与整份 DTO 重建。对 Mod 枚举，可优先让 ID、状态、大小等热字段连续，延迟路径描述、作者和图像的构造，再对比真实打开 JAR 数、读取字节、CPU 栈和首屏。SHA-1 的单流分派与 MD5 对独立消息的 SIMD 批处理各有输入前提，simdutf8 的用途是 UTF-8 校验。F10 已有增加哈希并行度反而变慢的记录。[现有哈希实现](../../crates/ylmcl-storage/src/file_hash.rs) · [MD5 多消息分派](https://github.com/houseme/md5-simd) · [simdutf8](https://docs.rs/simdutf8/latest/simdutf8/) · [F10](../../agents/FAILURES.md#f10--更多哈希线程在该负载下反而更慢)

## 实验二　选区必须拥有自己的阅读寿命

服主终端已有分代游标、原始 stdout/stderr 文件、Rust 分类、33 ms 有界合批与 TanStack Virtual Core。当前原生拖选会临时固定列表并暂停自动跟随，但前端仍继续接收日志，超过 1,000 行时淘汰队头。浏览器的原生 Selection 依附活的 DOM Range，移除端点节点会改变 Range。[终端刷新与淘汰](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/server-suite-ui/terminal.js) · [虚拟列表](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/server-suite-ui/virtual-list.js) · [Selection API](https://www.w3.org/TR/selection-api/)

本轮直接加载仓库的 `terminal.js`、`virtual-list.js`、DOM 辅助函数、样式和锁定版 virtual-core 3.19.13。两次使用新的隔离 Edge 158 配置，控制 logTail 回执和定时器，派发指针事件并建立浏览器原生 Range。起始为 0000–0999，空闲时挂载 17 行，进入选择后挂载 1,000 行。下表两次相同。[复现脚本](probe-live-selection.mjs) · [逐步观察](systems-probes-2026-11-29.json)

| 初始选区 | 累计追加 5 行 | 累计追加 13 行 |
| --- | --- | --- |
| 0010–0012 | 三行原文仍完整 | 三行已被淘汰，选区折叠，取得空串 |
| 0990–0992，对照 | 三行原文仍完整 | 三行原文仍完整 |

原有真窗脚本验证了输出 10,000 行后能选取保留尾部。本次多验证了**持有选区期间继续输出并跨过淘汰点**。本实验覆盖真实浏览器 Range 与生产页面逻辑，IPC 使用桩，未操作系统剪贴板，也未把 headless Edge 等同于签名 WebView2 的端到端验收。[已有真窗用例](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/scripts/server-terminal-window.mjs) · [F61](../../agents/FAILURES.md#f61--持续输出淘汰已选日志行时原生选区折叠)

**建议把执行、观察和阅读分开。** 按住并选择时保留这份有上限的阅读快照及原生 DOM 节点，采集继续。旁边只提示有新输出。回到实时后再按最新游标追赶。若 generation 已变或游标落在尾部之前，就明确提示重新定位并提供原日志入口。只为当前正在阅读的窗口支付一次有上限的保留成本。优先保留原生选择与复制语义，不需要接管剪贴板。用跨淘汰点、跨重启、未淘汰对照和正常跟随四类场景验收。

另一条边界在 JVM 与管理器之间。当前读管道的线程先写原始文件，再通过容量 256 的通道阻塞发送显示记录。聚合线程同时更新 ready、TPS 和显示尾部。一个慢消费者理论上可以将压力传回 JVM 管道，本次没有观察到实服停顿。简单改成遇满即丢可能把 ready 一并丢掉。一种设计保留逐流原始归档，在有损展示之前记录必要运行事实。另一种让 JVM 直接写分运行文件，由管理器按流和字节偏移另行读取。后者须验证 Java 输出缓冲、启动就绪延迟、文件共享与轮转、磁盘满以及服务退出。两种流只各自有确定的字节顺序，接收顺序应标作观察顺序。任意慢的磁盘、无限输出、无损记录和有界内存不能同时保证永不反压。[采集与运行事实](../../crates/ylmcl-server-suite/src/runtime.rs) · [Windows 管道满时的写入行为](https://learn.microsoft.com/en-us/windows/win32/ipc/anonymous-pipe-operations) · [systemd 的不透明日志游标](https://www.freedesktop.org/software/systemd/man/latest/sd_journal_get_cursor.html)

## Windows、下载与文件系统的三个物理边界

**窗口能退场，进程仍有职责。** 当前原生首页检查一次套件安装指针，打开套件后才加载其页面并访问管理器。历史真窗记录中的玩家模式服主页面资源请求数与管理器进程数均为零。保留固定宿主桥接，继续以无服主采样任务、无服主管理进程及不加载套件正文作为普通模式的验收。最小化时宿主给 WebView2 低内存目标，恢复时改回正常。微软明确说明此提示允许脚本继续运行。等游戏窗口可见、用户选择关闭并销毁 WebView 后，才在宿主上调用分配器回收和工作集修剪。[扩展探测](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/lib/useExtensions.ts) · [窗口内存策略](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/window_memory.rs) · [WebView2 内存级别语义](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_19)

这次沿独立桌面 Cargo feature 图核到更深一层。锁定的 libmimalloc-sys 0.1.49 走其内置 mimalloc 3.3.2，当前没有启用 v2 feature。该版本 `mi_collect(true)` 从调用线程的默认 theap 发起收集。其他活跃 worker 的堆仍有各自的寿命。`EmptyWorkingSet` 请求移出处于进程工作集的页面，私有提交与仍存活的对象要另计。此前 JVM 探针中宿主工作集 42.12 → 8.22 MiB、私有提交约 104 MiB、WebView 子进程 6 → 0，是三个独立观测。下一次同机对照要连同重建可操作时间、软/硬缺页、私有提交、空闲线程唤醒与未启用套件的子进程一起报告。调低数字却让玩家回来时明显卡顿，应撤回该回收策略。[锁定依赖](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/Cargo.lock) · [对应上游的 mi_collect](https://raw.githubusercontent.com/microsoft/mimalloc/v3.3.2/src/theap.c) · [Windows 工作集](https://learn.microsoft.com/en-us/windows/win32/memory/working-set) · [既有 Windows 实测](../../agents/CURRENT.md)

**按字节经过的边界选择 I/O 技术。** 下载分成连接与来源预算、TLS/HTTP 解码、取得响应块、计算摘要、同卷同步暂存和事务发布。已有小文件单块路径可移交 Bytes，多块走拼接，大文件/续传走流式路径。来源控制从 16 起步，guarded 可至 128，auto 可探索到 256，全局请求预算及 128 个小文件暂存槽另有所有者。重新核对锁定 feature 后，Linux 目标同时启用 Compio 的 io-uring/polling。驱动按能力选择，初始化失败还有应用层普通写入路径。该结果来自依赖解析，运行时是否命中仍须 Linux 实机记录。[来源控制](../../crates/ylmcl-download/src/adaptive.rs) · [响应块移交或拼接](../../crates/ylmcl-download/src/manager.rs) · [底层暂存与回退](../../crates/ylmcl-download/src/asset_writer.rs) · [Compio](https://docs.rs/compio/0.18.0/compio/)

建议在主动诊断时分别报告**编入的后端、实际选中的驱动、本次命中的快路径、最后的物理结果**。以热缓存维修、大包冷装、同源总限速及取消四个负载比较有效吞吐、CPU 秒、暂存峰值和前台响应。Windows IOCP 的主要合同是报告异步完成。Linux 真正的 io_uring 零拷贝接收另有网卡、收包队列和 header/data split 等条件。DirectStorage 的强项是从高速盘加载本地游戏资产。两种前沿机制各有成立条件，均不能把当前普通 HTTPS 安装改称“网卡 DMA 直写已校验文件”。[IOCP](https://learn.microsoft.com/en-us/windows/win32/fileio/i-o-completion-ports) · [Linux 零拷贝接收的硬件条件](https://docs.kernel.org/networking/iou-zcrx.html) · [Microsoft DirectStorage](https://github.com/microsoft/DirectStorage)

**快照的“完整”和“增量”是两个维度。** 保留每代完整逻辑清单。只有上一代已发布内容才参与硬链接复用，活服文件与可写恢复副本保持独立。优先使用适合该卷的 CoW，否则做有界物理复制。主树候选在拆分复用路径时还校验前一代文件本体。即使本次复用的文件没有写入整份数据，也可能要读源与上一代做完整校验。历史跨盘样本首份走物理复制，第二份 258 个文件复用相邻快照硬链接，该样本没有 CoW 命中。给服主分别显示逻辑大小、验证读取量、硬链/CoW/复制命中、耗时。只有取得可信的卷分配观测才显示“物理节省多少”，尤其要区分跨卷的活服→仓库与同卷的上一快照→下一快照。[快照捕获](../../crates/ylmcl-server-suite/src/snapshot_files.rs) · [恢复时独立校验](../../crates/ylmcl-server-suite/src/backup.rs) · [硬链接的同卷语义](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions) · [ReFS 块克隆](https://learn.microsoft.com/en-us/windows-server/storage/refs/block-cloning)

## 文本、总线和图形必须保留人的操作语义

| 截图里的要求 | 建议采用的合同与验收 |
| --- | --- |
| 原文无损编辑 | 以用户原文为权威。表单只替换有可靠范围的标量，Rust 保存前检验基线、语法与受管范围。JS 字符串偏移、textarea 归一化后的偏移和 UTF-8 字节偏移不能混用。对 `提示=🧭\r\nport=25565\r\n` 中的值，本次独立计算得到显示字符串下标 **11**、原始 JS 下标 **12**、原始 UTF-8 字节偏移 **18**。这三个数分别正确，跨语言补丁接口必须约定坐标所对应的那一份文本。现有编辑器已将换行映射回原文。验收以目标区间外字节一致、外部改动产生冲突为准，覆盖手写注释、未知字段、复杂 YAML、续行、重复键及混合换行。[编辑器](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/server-suite-ui/config-editor.js) · [维护草稿](../../crates/ylmcl-server-suite/src/maintenance.rs) · [YAML 节点与范围](https://eemeli.org/yaml/) |
| 事件合批与 TPS | 下载进度用有界 Channel 合批，33/66/132 ms 是按积压选择的发送间隔。终态立即尝试发送，断线后由作业快照确认。服主日志用另一条分代游标，忙时约 33 ms 拉取、空闲时退避到 2.5 s。于是“管理器每 33 ms 聚合”不能保证安静一段时间后的第一条消息在 33 ms 内可见。只有测出这段等待影响使用时，才试仅可见窗口订阅、空队列转为有数据时通知一次、最多一个在途读取。窗口关闭、套件停用均须退订并归还租约。Paper TPS 保留采样有效期和缺测语义。[下载批次](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/service.rs) · [服主终端](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/server-suite-ui/terminal.js) · [TPS 来源](../../crates/ylmcl-server-suite/src/performance.rs) |
| 图片与大二进制 | 保留已校验的摘要协议、原生二进制请求体与普通命令 JSON。共享内存候选只用于持续的大载荷且复制确实主导的场景，先与二进制协议对照。提案需说明生产者、只读映射、在途总字节上限、WebView 销毁或客户端泄漏时的回收。对封面还要单测解码、纹理上传与缓存生命周期。[外观传输](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/appearance.rs) · [Tauri Channel](https://v2.tauri.app/develop/calling-frontend/) · [WebView2 SharedBuffer](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2sharedbuffer) |
| Selector、虚拟化与合成 | 玩家页使用 React Virtual，独立服主 UI 使用 virtual-core，保留选区必须另验。Zustand 的 selector 让无关组件避开更新，布局、字形与合成仍有成本。优先 transform/opacity，独立核算模糊区域、叠层与显存。举例说，1280×820 CSS 像素、DPR 2 的单张完整未压缩 RGBA8 表面约 **16.0 MiB**。浏览器实际分块及驻留须用工具观察。HEAD 的四处 backdrop-filter 在现有候选中已移除，本轮没有低端核显收益数字。验收比较输入到绘制的帧时间分布、空闲绘制与选择时的峰值节点数，另验缩放、减少动态、GPU 上下文恢复。[玩家 Mod 列表](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/NativeVersionMods.tsx) · [Chromium 渲染管线](https://developer.chrome.com/docs/chromium/renderingng-architecture) · [动画性能指南](https://web.dev/articles/animations-guide) |

## 接入主路线的先后顺序

| 顺序 | 交付给谁、取得什么 | 首试成本与停止条件 |
| --- | --- | --- |
| **P0 写进设计合同** | 在受管修订里留足“为何需要、校验依据、谁发布”的事实。在服主端明确阅读快照、原文区间、历史快照独立可恢复的合同。在玩家模式分别计宿主探测与服主业务。 | 复用已有所有者，避免平行账本。只要复原一项现有操作还需要 UI 事件历史，就先解决事实归属。 |
| **P1 首个用户可见切片** | 让同一份受管材料在 CLI 或桌面可解释，配一个确实命中缓存、一个从源补齐和一个来源不明的例子。服主端独立试验冻结阅读快照，让选区在本轮反例中稳定。 | 分别约 2–5 人日做单路径原型。核对收据来源、默认玩家模式开销、选区释放与尾部有界。未证明的状态显示未知。 |
| **P1 有负载依据的底层原型** | 用同一下载候选与受控来源比较逐块原子和分批汇总，在真实整包安装检查 CPU、吞吐、取消结算和公平性。另用产生高输出的 JVM 比较采集、语义解析与显示积压。 | 每个约 2–4 人日验证。若真实热点不在计数或展示通道，保留原实现。PMU 不可用时用已有可解释指标并标注缺测。[WPR 的硬件计数能力](https://learn.microsoft.com/en-us/windows-hardware/test/wpt/recording-pmu-events) |
| **P2 专有硬件或平台路径** | 显式比较 WebView2 共享缓冲、支持卷上的克隆、普通写入后端及低端核显合成策略。 | 按功能逐项试验。只在有代表性设备上得到完整行为与可持续净收益时纳入默认。 |

可用以下只读命令核对本文引用的两组 Cargo feature。它们输出编译选择，实机驱动另行验证。

```powershell
cargo tree --offline --locked --manifest-path frontend/src-tauri/Cargo.toml --target x86_64-pc-windows-msvc -e features -i libmimalloc-sys
cargo tree --offline --locked -p ylmcl-download --target x86_64-unknown-linux-gnu -e features -i compio-driver
```

本阶段交付研究数据与设计。计数实验观测了孤立高写频内核，浏览器实验观测了生产 JS 的选区语义。真实 JVM 背压、Linux 驱动命中、低端核显帧时和整装提速仍要分别取证。复现时用优化编译的独立 Rust 探针和现有锁定前端依赖。浏览器脚本接受 Edge/Chrome 可执行文件的绝对路径，只在新的隔离 profile 与合成日志上运行。[完整实验条件与输入指纹](systems-probes-2026-11-29.json)
