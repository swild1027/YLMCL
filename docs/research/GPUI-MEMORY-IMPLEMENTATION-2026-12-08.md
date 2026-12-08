# GPUI 双工作区内存优化：实施记录与验收边界

2026-12-08 · 对照 [总方案](GPUI-DUAL-TARGET-ARCHITECTURE-2026-12-08.md)、[复用审查](DEPENDENCY-REUSE-AUDIT-2026-12-08.md)。工作区有前置的图片所有权和三态设置改动及独立的下载、存储和旧界面改动；本轮不回滚、不发布、不替换稳定预览、不迁移真实用户资料。两端共用窗口规则，签名管理器仍按需安装并独立持有 JVM、日志与世界写入权。

## 一、落地的实现

| 归属 | 实现与不变量 |
| --- | --- |
| 窗口路由 | [路由切换](../../desktop-gpui/src/main.rs)统一负责旧页离开，覆盖普通入口、历史、引擎回执和双端切换，不再靠调用方记得停 Java/下载页观察和关闭临时控件。继续按原路径恢复焦点/滚动，不重复执行业务命令。游戏窗口的保持、最小化和回收规则不改。 |
| 玩家数据与图片 | [实例架](../../desktop-gpui/src/player.rs)让 Java、诊断和主页共读同一份行快照和警告；局部更新才按写时复制。封面仍按实例授权重新读取，完整字节与格式一致才共用，哈希碰撞不会误借；临时共享表不常驻。资源画廊的通知只唤醒当前浏览实体，而不是所有留在历史中的实体。 |
| 服主工作坊 | [Workshop](../../desktop-gpui/src/server/workshop.rs)只在实际打开配置、扩展、回退点、待办、备份或启动参数时创建对应面板；没访问的面板不分配状态，不启动其工作。已访问的草稿及同速度返回所需的状态继续保留，不触碰独立管理器。 |
| 服主终端 | [Journal](../../desktop-gpui/src/server.rs)是唯一日志所有者；未筛选直接访问原环形缓冲，筛选仅维护行索引。同一过滤条件下追加只检查新行，环前移裁掉失效索引，换代重置传播。查询保持原有大小写与连续子串语义，列表仍只构造可见行，跟尾不重复筛整段日志。原始日志、行代次/序号、ANSI、上下文与复制不另建支路。 |
| 下载历史 | [任务索引](../../crates/ylmcl-app/src/tasks.rs)在同一锁下维护 ID 查找与 `创建时间↓、任务 ID↓` 的顺序，按页才构造摘要、不在每次请求时克隆和排序全量。GPUI 已加载页以一次前缀查询取回；详情进度与历史读仍分开。公开分页上限、重试执行代次、终态与已存任务保持原合同。索引给每条任务增加一个时间键和共享 ID 引用，是空间换重复查询开销，未声称这项本身降低空闲内存。 |
| 基础 ZIP 导出 | [导出器](../../crates/ylmcl-app/src/export.rs)复用已锁定的 ZIP 库写 Stored 归档，整个归档只复用一份 64 KiB 读缓冲。保留条目、路径、输入长度变化拒绝、总量预算、临时文件和最终原子发布边界。ZIP 字节不是旧写入器的逐字节拷贝；现有共享读者和隔离 Java 读者核对的是条目/内容兼容，不把归档当成常驻内存收益。 |

## 二、分配器对照：保留系统分配器与现有 Segment Heap

Windows 本机构建 26300。安装的 Rust 1.100 `System` 实现通过 `GetProcessHeap` 和 `HeapAlloc`；锁定 GPUI 0.3.15 的 `gpui.manifest.xml` 已设置 `<heapType>SegmentHeap</heapType>`。从实测基线 EXE 读回的嵌入清单也包含它，同时保留 `asInvoker`、PerMonitorV2 和 supportedOS。换 mimalloc 指的是替换该试验的 Rust 全局分配器，**不代表同时关闭现有 Windows 进程堆**。[Microsoft heapType](https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests#heaptype)

原有 Segment Heap 对照：复制同一个 EXE，仅在复制品的资源语言和 manifest ID 不变的前提下移除 `heapType`，没有写系统注册表或改程序逻辑。两个轮次交错，窗口 1920×1230、DPI 1.5，隔离资料、隐藏 GPUI 回放。以下 MiB 是 GPUI 本进程，不含远程或游戏 JVM：

| 工作负载 | Windows 回退堆私有工作集 | 现有 Segment Heap 私有工作集 | Segment Heap 私有工作集差额 |
| --- | ---: | ---: | ---: |
| 玩家默认首页静置 | 30.92–32.74 | 29.34–29.54 | 少 1.58–3.20 |
| 开过蓝夜营地后关闭大图 | 44.71–45.87 | 41.77–42.11 | 少 2.94–3.76 |
| 未安装可选套件的服主管理页 | 21.85–21.94 | 20.69–20.86 | 少 1.08–1.16 |

玩家首页的私有提交没有同方向稳定下降，不外推为提交也节省相同数量。一个独立的小进程 `HeapCompatibilityInformation` 探针在两边均返回 `2`，只能说明该查询不能区分两类堆；不把这个返回值当成堆类型证据。这里的堆策略证据是正式文档、嵌入清单读回和只撤销该设置的 A/B。

官方 [mimalloc v3.7.2](https://github.com/microsoft/mimalloc/releases/tag/v3.7.2) Rust 绑定仅在仓外构建。同条件两轮下，系统/Segment Heap 玩家默认首页约 29.48–29.70 MiB，mimalloc 默认 43.21–43.93 MiB；`16 MiB` 大区即时回收、`250 ms` 延时、倍率 `1` 为 30.65–32.87 MiB，仍无净收益，私有提交也更高。关掉营地图后的私有工作集分别约 41.82–42.33、70.77–71.34、46.06–46.39 MiB。未装套件的服主静置，系统约 20.55–21.10，mimalloc 两组约 22.21–22.85 MiB。**不引入分配器依赖、不叠加回收定时器、不计已有 Segment Heap 为本轮新增收益。** 这不是其他 Windows 版本或其他应用的比较结论。

## 三、范围与证据

- 整合 Release 桌面测试：79 通过、21 原有专项忽略。覆盖两轮日志断代/淘汰、对照原筛选顺序、GPUI 可见行与频道切换、按实际入口创建配置面板而其他面板仍未创建，以及封面碰撞不误复用。应用层下载任务 15 项与导出 3 项全部通过。未签名的双端 Release 回放前后同一任务通过：玩家 10 个检查点，服主模块打开/关闭并返回玩家 4 个检查点。该回放不冒充签名套件或真实 JVM 的验收。
- 使用 Windows SDK `mt.exe` 从用户指定的 `40f90d2` 稳定预览、实验基线、回退对照和最终整合 EXE 重新提取清单：稳定预览、基线与整合版都是 `SegmentHeap`，回退对照不指定 `heapType`。现行交付稳定预览 SHA-256 保持不变。
- 整合改动和前置基线的双轮隐藏回放（两实例小资料、未装可选套件）未显示一致的静置下降。玩家冷开私有工作集两次为 29.48 → 27.76、29.37 → 29.38 MiB；玩家走过实例库、Java、诊断、下载任务再返回，35.60 → 35.95、35.55 → 35.75 MiB；服主未装套件的首页约 20–21 MiB，切回玩家约 29 MiB。该夹具并无大规模历史、终端数据或大量同图实例，因而不能拿它量出这些路径的收益，也不能把实现上的少分配宣称为默认首页内存降低。
- 充分区分已完成、局部完成与仍须验证的项：航迹仍保留有未提交编辑/快速返回义务的编辑器与资源会话；已访问服主面板的草稿及首次返回所需数据仍留着。懒创建和渲染投影收敛不等于这些保留状态已拆成可恢复的轻快照。
- 本轮没有替换 Direct3D、换 GPUI Fast、改深度/交换链/帧率，或把衣柜的第二套图形设备改成未经像素与动态交互证明的实现；没有为省内存延迟服务的原有启动反馈或降低运行并发。大图单份归属已在[上一批](GPUI-DUAL-TARGET-ARCHITECTURE-2026-12-08.md#实施批次-1首页图片的像素所有权2026-12-08)实测；关图是用户主动选择，不作等画面对照收益。
- 仓外复现实证目录 `<workspace>/lab/diagnostics/runs/gpui-optimization-20261208/`：`allocator.jsonl`、`segment-results.jsonl`、`classic.exe.before.xml`、`classic.exe.embedded.xml`、`stable-40f90d2-mt.xml`、`heap-probe.log`、`integrated-memory.jsonl`、`dual-replay.json`、`app-tasks.log`、`app-export.log`，以及带 `gpui-tests-` 和 `gpui-build-` 的整合构建日志。分配器实验二进制不作为产品交付。

## 四、第二轮收尾：历史、工作坊与图形等价门

### 可重建的状态与必须保活的会话

- [实例编辑历史](../../desktop-gpui/src/navigation/history.rs)现在区分书签和活会话。尚未打开个性化表单、没有打开子编辑器、读回已经结束的实例页，只把行事实、已读取的个性化数据和返回焦点/位置放入历史；离开玩家工作区内的该页面可丢弃控制器，回来同步重建，不重新读磁盘或发请求。已经进入编辑、展开过表单、有子工具或工作未结束的会话继续保活，避免丢失撤销、焦点、读写或回执；切去服主端的当前实例访问保持原来的热返回方式。
- [资源目录](../../desktop-gpui/src/player/resources.rs)的列表不提前创建项目详情、版本、安装目标、世界和 Java 控件；只在打开对应详情或确认下载时挂载。未编辑的目录挂起时释放搜索框与三个筛选控件，已编辑控件仍保留撤销和文本；已开始的查询、取得的结果、已测量的滚动布局和返回焦点都留在本次访问，重新挂载不因释放控件而重发查询。资源浏览历史仍保留负责这些事实的会话，不伪称所有 Community 访问均已变成纯值。
- [服主配置工作坊](../../desktop-gpui/src/server/workshop/config.rs)分开保留配置正文与输入控件。未编辑过的字段在挂起时释放控件，已解析的行与读回留在原拥有者，返回从已解析值同步还原；编辑过的控件、源码输入的撤销/选择、草稿、基线和待确认动作仍由原会话持有。原始配置只有原授权操作才能发布，切服和返回不写盘。
- 使用当前管理器二进制和独立临时 QA 签名包，在两台停服的合成服务器上通过 GPUI 验证 A→B→A→B：A 的未提交原文还在，B 的只读字段能重建，两个 `server.properties` 仍逐字相等。没有启动真实 Minecraft 服、也没有触碰任何生产签名密钥。常规 GPUI 79 项通过，23 项默认忽略，其中本轮另外执行了签名夹具和衣柜实验。

### 衣柜与主窗口不是同一条呈现链

- [衣柜原生路径](../../desktop-gpui/src/portrait/gpu.rs)在目标尺寸变化时先释放上一帧拥有的色彩、深度和暂存对象，再创建新尺寸。其画法、像素规格、设备选择和已完成帧的读回顺序不变。原生整窗在初始、缩小、放大、回到原尺寸四个检查点，前后 PNG 逐字节相同；这是应用对象寿命收敛，不能把驱动何时把已释放页交还 OS 当作保证。
- CPU 透视候选实跑了 18 个对照：两种手臂模型、半透明外层、不同姿态及 640×540、1024×768、1536×1024。轮廓接近，然而对比实际 GPU 输出，每组有 461–24,989 个像素至少一个通道不同，最多 416 个像素的通道差超过 4。候选 1.06–5.59 ms，GPU（含读回）0.44–2.64 ms。本轮严格守住画面和响应，不将该候选接入生产；它只作为明确标注的测试原型。现有衣柜仍有独立渲染设备，不能提前记掉那笔驻留。
- 主窗口缩放的 [DXGI 释放规约](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiswapchain-resizebuffers)与衣柜分开。仓外试验只把锁定 GPUI 后端的旧深度目标提前释放；该对照以本轮资源目录控件停用改动前的同一份 Release 源码为基线。保持相同构建设置、起止尺寸、像素、事件时序，不强制 `Flush`、不主动重建设备。回到相同 1920×1230 像素端点后约 28 秒，固定尺寸时原版/候选私有提交 159.82/161.29 MiB；往返缩放后 210.81/210.70 MiB。四张端点截图逐字节相同，缩放后的私有工作集都是约 20.36 MiB。提前释放深度目标没有实质改变提交高水位，不引入 GPUI fork；现有证据也不能把这笔差额断言为泄漏或归到某个驱动分配栈。

在两实例的小资料中，连续六次打开未编辑的实例概况再回首页，整合前后私有工作集两轮分别为 35.32 → 34.93、35.23 → 35.00 MiB。冷开本身也有波动，不能预记稳定降幅；能确定的是回退验收证明活编辑器确已释放、恢复没有重新请求，且打开过表单的会话不被这种规则释放。

最终 Release 项目回放覆盖玩家 10 步、无套件服主 4 步，以及资源目录的两次原生历史回退：第一次重挂未编辑的控件，第二次返回时截图确认 `retained draft` 原样保留。[资源生命周期回归](../../scripts/gpui/agent-resource-lifecycle.mjs)使用回环元数据额外覆盖搜索、打开项目、选择发行文件、确认层、取消并重开两次，以及历史返回已搜索会话；未执行下载安装。回放等现有对话框动画结束再截取检查点，未修改运行时动画。

无回放功能、无 QA 公钥的 Release 构建和 Clippy 检查通过（4 条其他位置的 lint 警告）。本地候选 `ylmcl-gpui-closeout-local.exe` 在两个独立资料目录分别创建玩家、服主入口的窗口并正常退出；重新提取 PE 显示 `SegmentHeap`。这个无公钥候选不用于验证真实签名套件，签名链由独立的 QA 构建验证。

原始依据位于 `<workspace>/lab/diagnostics/runs/gpui-closeout-20261208/`：`complete-replay.json`、`catalogue-return-crop.png`、`resource-lifecycle-a6e37890/resource-lifecycle.json`、`signed-workshop-complete.log`、`gpui-tests-complete.log`、`production-build.log`、`production-clippy.log`、`production-manifest.xml`、`production-smoke.jsonl`、`wardrobe-probe.log`、`resize-samples.jsonl`、`resize-pixels.jsonl`、`history-ab.jsonl`、`wardrobe-native-resize.jsonl`。本地候选、QA 公钥构建与回收实验副本均不替换稳定预览；未改 Segment Heap 策略。

## 五、实机补测：任务管理器显示 144.8 MB

- 用户实际运行的是本轮交付的玩家 Release（PID 24844、独立预览资料，无子进程），不是旧版。只读首次采样：私有工作集 147.65 MiB、私有提交 315.98 MiB、专用显存 88.33 MiB；可见窗口客户端 1920×1217 px、DPI 144。后续同时采样约 156–160 MiB 私有工作集。桌面窗口可见时的读数是真实使用案例，不是隐藏回放数字的另一种单位。
- [VirtualQueryEx](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-virtualqueryex) 与 [QueryWorkingSet 页标记](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-psapi_working_set_block)交叉抽样时，141.85 MiB 是驻留的私有匿名分配，另有 6.84 MiB 是映射为程序映像、但页已私有的驻留内存。只读扫描不读取或导出应用内存内容。103 个线程的入口在 NVIDIA 的 `nvwgf2umx.dll`，另观察到 GamePP 模块。线程入口与 GPU 计数让图形/进程内附加模块值得首先对照，但不能将匿名私有页归给特定模块；GPU 专用显存也不能从任务管理器的 RAM 中直接扣除。无窗口的 D3D11 设备对照约 11.29 MiB 私有工作集，不等价于正常的窗口呈现。
- 空白隔离资料、同机、同名 EXE、同 DPI、同为隐藏原生窗口，按稳定→候选→候选→稳定顺序启动：20 秒时稳定版 38.94、39.47 MiB，候选 32.84、33.00 MiB，四次专用显存均约 11.61 MiB。只能证明此隐藏场景下降约 6 MiB，不支持可见窗口同样下降，更不能和早期 WebView2 的 120 MB 作同口径比较。正式验收应将正常可见、同页面/资料/尺寸/DPI 的旧新对照作为主结果。下一步用可见空 GPUI 窗口与完整首页划分基础呈现成本，再抓匿名私有分配的调用栈；不依赖关图、修剪工作集或改变用户窗口行为。
- 原始证据位于 `<workspace>/lab/diagnostics/runs/gpui-visible-146-42dce891/`：`native-compare.jsonl`、`live-working-set.json`、各实验子目录的 `working-set.json` 与 `d3d11-device-only.log`。未关闭、交互操作或改写用户的预览进程和资料，未替换任何版本。

## 六、按层拆账：首次呈现、首页与用户高占用样本

使用同一个交付 EXE（SHA-256 `9AED19C8…CD77`）和独立资料，固定客户区 1920×1230 物理像素、DPI 144。只对新开的实验窗口执行显示/隐藏，不激活它。初始隐藏私有工作集/提交为 35.65/169.68 MiB，首次可见静置 62.93/217.07 MiB，再隐藏仍为 62.93/217.07 MiB，复显为 62.88/217.00 MiB。专用显存另计，首次可见由 11.61 升到 78.95 MiB。这证明首次呈现建立了一批会留下的资源（约 +27 MiB 工作集、+47 MiB 提交）；这一次复显未继续增长，不能据此宣称泄漏。将实验窗放到 Z 序前而不激活、使用与实机相同的“自定义但没有选中图片”，静置仍为约 63.3 MiB；该配置按源码仍显示默认山谷，不等于关闭。可见缩放中约 63–65 MiB；还原检查点发生了最小化，不能用于归纳同尺寸恢复或排除所有缩放情形。

同一个带计数的仓外实验 EXE，在相同窗口与 DPI 的首次可见静置检查点：

| 情形 | 私有工作集（MiB） | 私有提交（MiB） | 经 Rust 系统分配器申请、仍存活的字节（MiB） |
| --- | ---: | ---: | ---: |
| 空 GPUI 窗口（同一窗口选项，只有底色） | 20.39 | 150.63 | 2.31 |
| 玩家首页，默认大图 | 63.44 | 217.00 | 27.98 |
| 玩家首页，显式关大图 | 54.41 | 199.84 | 23.60 |

Rust 列含经 Rust 全局分配器的应用和框架对象，不含原生库和驱动自行申请的内存；也不保证这些字节都驻留，不能与工作集、提交或显存相加或简单相减。完整首页从隐藏到首次可见，Rust 活对象由 16.66 增至 27.98 MiB。关默认大图在此场景少 9.03 MiB 工作集、4.38 MiB Rust 活对象，是有视觉变化的对照，不计入等画面收益。当前 GPUI Windows 后端创建三个交换链缓冲和 D32 深度目标；1920×1230 下单个 32-bit 面约 9.0 MiB，这一几何尺寸不是对任务管理器 RAM 的归因。

- 实际高占用样本最大的十个私有分配组共有 116.55 MiB 驻留；它们是虚拟分配组，不代表十个独立的 Rust 对象。干净完整首页只复现约 63 MiB，仍有约 **85–95 MiB 工作集差额**未重现。用户进程加载了 GamePP 的 `GPP64.dll`，干净样本未加载它；两边均有 NVIDIA 用户态驱动和 RTSS 钩子。附加模块与操作历史均是待隔离的变量，不能把整笔差额直接归给其中任何一个。
- 系统 [WPR VirtualAllocation](https://learn.microsoft.com/en-us/windows/apps/develop/performance/disk-memory) 返回 `0x80070005`，没有改系统注册表或权限。仓外用 [Microsoft Detours v4.0.1](https://github.com/microsoft/Detours/tree/v4.0.1) 只在实验 EXE 内捕获 NT 虚拟分配的指针、大小和返回地址，不读取页内容。完整窗口静置时逐页对应的匿名私有提交不到 3 MiB，约 125.5 MiB 没有经该探针记录到调用栈。仅确认少量 NVIDIA 驱动分配；不能用低覆盖率的记录给其余匿名内存归账。下一项有效验收需要正常可交互的高占用样本和从启动前开始的系统提交栈。
- 证据位于 `<workspace>/lab/diagnostics/runs/gpui-visible-origin-542b9bf9/`：`candidate-visibility.log`、`candidate-top-empty.log`、`rust-ownership-summary.jsonl`、`traced-full-verified-beec150c/attribution.json`。实验程序及附加计数只构建在仓外；不修改交付 EXE、用户窗口、第三方模块或系统设置。

## 七、复现连续拖拽：逐尺寸同步重建交换链

用户提供的新线索：后台静置后读数回落至约 100 MB，连续拉伸窗口时内存显著增长且拖动卡顿。审计改为测试独立可见窗口内的连续尺寸消息，而不是三个相互隔开的固定尺寸。在预演中，同一交付 EXE 正常前台启动确实加载了 `GPP64.dll`，静置约 60–66 MiB；加载该模块本身不足以触发高占用。VMMap 对用户现有 PID 只读快照约 154.46 MiB 私有工作集，其中 Windows 堆约 98.62 MiB、私有数据约 49.88 MiB、其余约 5.96 MiB 为映像私有页和栈等；类型不是所有者。另一次复查，实机工作集约降 47 MiB，而同期私有提交变化不到 1 MiB，说明后台回落不能单凭工作集解释为释放了同等大小的分配。

实验对新进程的自有 HWND 发 `WM_ENTERSIZEMOVE`，连续改变物理宽高后回到原客户区 1920×1230、DPI 144，再发 `WM_EXITSIZEMOVE`。这是系统尺寸消息回放，不是假称采集的鼠标拖拽事件。原交付 EXE 的 188 次变化加恢复，峰值 **292.16 MiB 私有工作集 / 696.95 MiB 私有提交**，`SetWindowPos` 往返 P95 **108.60 ms**。独立的 Rust 计数构建复现高位（316.88 MiB 私有工作集），同期 Rust 全局分配器的活对象仅 **28.40–28.48 MiB**。另一组非前台空 GPUI 窗口也达到约 499.86 MiB 私有提交，却没有等额驻留。不能用 Rust 堆对象增长解释这次尖峰。

在同一个仅加计时的仓外 EXE 中，两组均在前台收到全部 97 个尺寸更新，均加载 GamePP、RTSS 与 NVIDIA 驱动：

| 前台同程对照 | 尺寸调用 P95 | 私有工作集峰值 | 私有提交峰值 |
| --- | ---: | ---: | ---: |
| 原路径 | 108.71 ms | 278.52 MiB | 664.30 MiB |
| 诊断开关：保留尺寸回调及绘制，移除拖动中的交换链重建 | 6.18 ms | 73.25 MiB | 229.08 MiB |

锁定的 `gpui-pre-windows 0.3.15` 在 `handle_size_msg → handle_size_change → DirectXRenderer::resize` 中同步调用 DXGI `ResizeBuffers`；97 条消息均上交给 DXGI。前台计时中，`ResizeBuffers` P95 **102.26 ms**，重建视图/深度目标 **0.14 ms**、布局回调 **0.03 ms**、`Present` **3.99 ms**。后台有另一组仍出现提交增长、但 `ResizeBuffers` P95 约 1.02 ms，表明卡顿表现与呈现活动条件密切相关。原路径停止后，实验私有提交回到约 216 MiB，不支持把这一轮持续上涨解释为永久泄漏。实验确认的是同步交换链更新是本机拖动的主要阻塞点与峰值放大器，不把其内部成本进一步全归给 NVIDIA 或某个附加模块。

跳过缓冲更新是用于界定因果的实验开关；中间帧不保证正确尺寸，**不是可交付修复**。候选架构应在 Windows 呈现所有者里分开客户区几何与交换链物理容量，保留拖动时的实时布局与裁切，只在必要时变更容量；用前台连续缩放、大小回到原点、DPI/跨屏、不同驱动及逐帧画面做验收。资料与这两个交付 EXE 未更改。

原始记录：`<workspace>/lab/diagnostics/runs/gpui-high-footprint-9cf05353/`，其中 `live-vmmap.csv`、`drag-release-171aa725/`、`drag-counted-v2-8b7e7ef2/`、`phase-stock-active-343ecd63/` 与 `phase-no-live-buffers-6c16cf54/` 分别保存内存分类、逐尺寸压力与分阶段对照。DXGI 链路参见 [Microsoft DXGI 最佳实践](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/dxgi-best-practices)；历史上游模态循环问题 [zed#10703](https://github.com/zed-industries/zed/issues/10703) 不是本机卡点归因的替代证据。

## 八、落地：Windows 原生缩放不再逐像素重建交换链

保持锁定的 `gpui-pre-windows 0.3.15`，只把该 Windows 平台 crate 的已授权 Apache-2.0 源码置于 [vendor](../../desktop-gpui/vendor/gpui-pre-windows/YLMCL-NOTES.md)。锁文件相对开始本轮前只移除该 crate 的 registry source/checksum，不改其它包的已选解析。玩家和服主窗口共用修复，不接触领域服务、套件、输入法、图片格式、DPI 或窗口设置。

- DirectComposition 仍按真实客户区像素绘制、布局及读回。仅在原生拖动期间，交换链/深度存储按需扩容：只给增长的轴留空间，平台正常在 HWND 客户区裁切超出的存储。没有把快照拉伸成新的部件画面，也不依赖鼠标停止才更新布局。普通 HWND DXGI 路径仍按确切尺寸分配。
- 实验否决了只调用 `IDXGISwapChain2::SetSourceSize` 的候选：其截取区域会在这个 DirectComposition 路径中被放大至底层表面，虽然性能好，却改变了可见画面的比例。最终使用 [DirectComposition 的 HWND 客户区裁切规则](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createtargetforhwnd)。隔离首页以真实屏幕在缩小、放大、回原尺寸、松手后四种状态取证，原版与候选的差别超过 4 个色阶的像素只落在侧栏中原本已会随指针转动的头像区域；没有出现全局缩放或错位。
- 在鼠标释放路径立即把容量收紧的首轮产品构建，虽已在 97 次真实前台尺寸变更中将玩家端 P95 由 110.96 降到 7.41 ms、峰值私有工作集由 284.55 降到 86.15 MiB，验收却发现释放消息本身耗时 106.84 ms（原版 0.78 ms）。因此最终把收紧放在手势后的低优先级窗口定时器，新的拖动会取消待回收；保留正确尺寸的帧，不在鼠标释放处理器执行 DXGI 阻塞调用。用 [本地真实窗口压测](../../scripts/gpui/measure-live-resize.ps1)分别记录尺寸消息、释放消息及五秒后驻留供复测。

最终 Release，97 次前台更新，DPI 144，起止 1920×1230：

| 对照 | 尺寸调用 P95 | 松手消息 | 缩放期峰值私有工作集 | 生命周期峰值提交 | 五秒后私有提交 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 未修复的玩家交付 | 111.62 ms | 1.02 ms | 271.28 MiB | 585.86 MiB | 254.93 MiB |
| 修复后玩家 | 10.16 ms | 1.99 ms | 96.19 MiB | 349.14 MiB | 236.15 MiB |
| 修复后服主入口（无套件） | 6.98 ms | 1.31 ms | 72.91 MiB | 264.96 MiB | 256.04 MiB |

最后复验用同一隔离首页捕获正常、缩小、放大、拖动中回原尺寸、松开后五张原生窗口 PNG，交付旧版与最终版在各自对应的五个检查点 SHA-256 均相同。主动呈现时的尺寸和鼠标释放延迟独立于截图记录。

Windows 平台单元测试的缩放容量测试通过；跳过一个需交互桌面剪贴板的原 upstream 测试后 21 项通过。该剪贴板用例的全量运行在读回时返回 None，未修它，也未用缩放结果宣称此处已验证。

## 九、DirectX 字形上传与前台内存研究

- [Zed #56349](https://github.com/zed-industries/zed/issues/56349) 的后续纠正实验在 Snapdragon/Adreno 上复现：部分早期小字形上传伴随约 4 MiB 的私有提交跳变；暂存纹理复制有明显作用。报告不证明驱动内部一定复制整张图，也未证明 NVIDIA 同样受影响。[Zed #67952](https://github.com/zed-industries/zed/pull/67952) 讨论的是 `RenderImage` 及其图集寿命，和这里首次字形上传及窗口交换链是不同的所有者。
- 本机 RTX 的 Release 对照在相同前台、尺寸、字体模式、输入法和叠层条件下：空窗 47.35 MiB 私有工作集；256 个位置复用同一汉字 50.39 MiB、实际上传一次；256 个不同汉字 53.70 MiB、实际逐次上传 256 次。字形单次观察到的最大私有提交变化 0.125 MiB，未见每字额外约 4 MiB。逐字形暂存纹理复制改变了上传路径，最终 CJK 工作集 53.65 MiB，无足够收益，不接入生产。单张山谷图片对照 55.89 MiB、图文混合 62.32 MiB，说明图片与字形要分开记账。
- [GPUI Kit 的 GPUI Fast 开关](https://github.com/longbridge/gpui-kit/pull/3375)是另一实现选择，不是对现有发布包的原位修复。锁内 GPUI Fast 0.1.20 的 Windows 源码依然包含 `directx_atlas.rs::UpdateSubresource` 和 `directx_renderer.rs::ResizeBuffers`，另有组合层和动态纹理上传逻辑。其[保留布局设计](https://github.com/longbridge/gpui-fast/blob/main/docs/retained-mode.md)明确在 resize/refresh 等情况下不能从上一帧照搬所有图元，故可借鉴其逐帧 oracle 对照，不能把保留布局当作交换链修复。[GPUI Kit #2488](https://github.com/longbridge/gpui-kit/issues/2488) 是 dock 分隔条观察，也不能混当本机 HWND 交换链停顿的证明。
- 用户随后截图显示长期静置后为 38.6 MB。同步只读样本是**同一个旧 Release 进程**（PID 24844、13:44 启动），15:06 为 38.91 MiB 私有工作集、377.53 MiB 私有提交、108.28 MiB 专用显存。低读数与高提交同时存在，不能算作释放了 100 MiB，更不能用于证明修复有效。验收以真实前台任务管理器接近口径的私有工作集为主，结合私有提交、专用显存和输入延迟解释变化，不承诺所有会话都常驻在 60 或 38 MiB。
- 在独立只读空窗探针中，两个前台案例都加载 NVIDIA、RTSS、GamePP，只在对照案例启动前用 [进程局部 ImmDisableIME](https://learn.microsoft.com/en-us/windows/win32/api/imm/nf-imm-immdisableime) 切断输入法。正常案例 47.75 MiB 工作集、181.93 MiB 提交，搜狗两 DLL 已加载；禁用案例约 20 MiB 工作集、149 MiB 提交，搜狗未加载，专用 GPU 计数未变。这量出了本机输入法路径的一个分量，不等于已经把用户进程的全部差额拆完。产品不禁用输入法。

上述本机原始输出位于同一审计目录的 `atlas-base-*`、`atlas-copy-*`、`live-long-idle.jsonl` 与 `release-*`。图集与 GPU 归因试验不随产品分发。

后续延续[提交内存审计与验收](GPUI-COMMIT-FOOTPRINT.md)：统一记录私有提交、私有工作集、峰值与交互，以分配栈区分过早提交、分配器保留、碎片、驱动提交和容量过配。
