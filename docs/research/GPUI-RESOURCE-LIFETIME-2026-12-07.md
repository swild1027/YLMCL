# GPUI 资源生命周期审计 · 2026-12-07

继续研究：[同流程、同画面的内存优化实施清单](GPUI-EQUIVALENT-MEMORY-PLAN-2026-12-07.md)，含上游源码、Issue/PR 对照及三个新增本机探针。

**结论：呈现栈已替换，资源与调度只迁移了一部分。** 空首页没有复现「旧壳含 WebView2 120 MB，新壳 129 MB」；但已经定位两个比 9 MB 更大的产品成本：衣柜单独建第二套图形设备，首页把展示用图片当编辑原图常驻。不要用单一工作集读数给框架定性，也不要把可复用的小页面缓存当成泄漏。

## 测量对象与结果

- 主样本是用户指明的稳定预览：`lab/deliveries/GPUI-layout-review-40f90d2/打开新版界面预览.lnk` 的实际目标 `ylmcl-gpui-preview.exe`，界面产品 `40f90d2`，正常入口已修补 Windows 调试栈预留，SHA-256 `bd367efc3fa120ed6f05a28235ecd7f3373838f500472890723045b1e8879a88`。稳定是交付身份，不是 Cargo Release：实测进程加载了 `DXGIDebug.dll`、`D3D11_3SDKLayers.dll`。
- 旧壳取 `lab/history/version-discovery-20261204/版本库修正版/YLMCL.exe`，SHA-256 `d8856ae8832d6f62518f06c986e676f56124e480df276886f2cd8781acc91e44`。新旧壳的正常入口分别使用全新空资料目录，旧壳使用独立 WebView 配置目录，按进程归属计宿主及后代。使用 Windows PerfProc 的 `WorkingSetPrivate`（私有驻留）与 `PrivateBytes`（私有提交）；总工作集、GPU 计数器分别看，不把它们相加，不把 WebView 共享页重复当独占内存。30 秒窗口已出现，不代表画面和所有预取都等价。
- 另一份 `GPUI-preview-20261207-220510` 是较老的 Release，仅作为旁证，不能用它和当前 Debug 的差算“优化收益”。它两次 30 秒私有工作集分别是 162.9、91.8 MiB，说明顺序、启动状态和驱动预热等变量值得单独控制，现有数据不够拆分这次波动。

| 正常入口，约 30 s，两轮 | 进程数 | 私有工作集，MiB | 私有提交，MiB |
| --- | ---: | ---: | ---: |
| 旧版 Tauri + 本次所属 WebView2 | 7 | 266.0 / 274.6 | 770.9 / 822.3 |
| 用户指定 GPUI 预览 | 1 | 95.6 / 93.9 | 248.1 / 248.3 |

这不是用用户真实资料和旧 EXE 对原数字的复现，不等于等价优化发布版基准；也没有用旧壳宿主 CPU 冒充整棵进程树 CPU。WebView2 按用户资料目录建立进程组，不能把系统所有 `msedgewebview2.exe` 算给启动器。[Microsoft WebView2 进程模型](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model) · [VMMap 提交与工作集分类](https://learn.microsoft.com/en-us/sysinternals/downloads/vmmap)

### 同一当前二进制：只改变首页图片

正常窗口、每次新资料，合成静态 PNG，固定取景参数，仅改变像素尺寸或模糊；约 15 秒采样，两轮逆转顺序。未用预览资料中的真实配置。

| 图片 / 效果 | 私有工作集，MiB | 私有提交，MiB |
| --- | ---: | ---: |
| 512×288，无模糊 | 96.31 / 61.26 | 244.37 / 189.61 |
| 4096×2304，无模糊 | 167.64 / 132.45 | 356.35 / 305.98 |
| 同一 4096×2304，模糊 8 | 232.30 / 238.46 | 406.86 / 428.24 |

大图相对小图分别多 **71.33 / 71.19 MiB 私有工作集**。4096×2304 的四通道缓冲是 36 MiB；两个缓冲约 72 MiB，与实测方向和量级吻合。模糊再带来一份显示像素及处理时的额外分配；观察到的差额不能全部归给某一个缓冲。系统的 GPU 专用/共享报告留在原始数据里，不拿它证明具体纹理占用或泄漏。

### 同一当前二进制：项目回放，不截图

- 玩家首页 → 实例库 → 下载目录 → 任务 → Java → 诊断 → 设置 → 首页，重复 6 次。私有工作集 **33.0 → 43.1（首轮回首页）→ 43.5（第六轮）→ 42.1（再等 12 秒）MiB**；私有提交 171.9 → 190.4 → 190.7 → 189.1 MiB。符合小夹具首次触碰后平台化；不外推到大型实例库或日常长会话。
- 无套件服主空壳，扩展抽屉开关 5 次：22.9 → 23.3 MiB；切到玩家首页后 32.7 MiB，进入衣柜 273.8 MiB，Esc 回首页等 8 秒 50.8 MiB。这里没有启动或安装套件、连接服务器、启动 JVM。
- 独立玩家回放再做 3 次开关，等待衣柜特有控件出现和消失。首页起点 32.4 MiB，打开后 **271.6 / 273.9 / 277.0 MiB**，每次关闭约 5 秒后 **48.2 / 53.3 / 54.2 MiB**。D3D12、D3D12Core 和 SDK 层在首次打开后才出现，关闭后仍列为加载；大部分驻留已释放，约 16–22 MiB 仍在，不能从 DLL 列表认领全部差额或把三次观察称为长时泄漏。需要同源 Release 对照和更长的重复序列。
- 回放用隐藏真窗、独立夹具和调度入口。绝对值不能替代正常入口；相同会话内的增量可用于定位。没有使用截图触发像素读回。

原始采样与实验脚本在仓外 `lab/diagnostics/runs/gpui-memory-audit-20261207/`：`metrics.jsonl`、`current-stable/image-metrics.jsonl`、`replay-metrics.jsonl`、`operator-lifecycle-metrics.jsonl`、`wardrobe-metrics.jsonl`。发布前需固定相同素材、窗口尺寸、DPI、镜像、应用道具和预热规则；采样时把首次、30 秒、120 秒、切页、最小化、收起到游戏及恢复分开。

## 优先级和分工

| 优先级 | 已读到的代价与触发条件 | 推荐的设计与应保留的行为 |
| --- | --- | --- |
| P0 衣柜渲染 | GPUI 在 Windows 已有 D3D11/DirectWrite。衣柜另起 `wgpu` 设备（优先 D3D12），自己保有色彩、深度、readback 缓冲；每次新姿势经 GPU → CPU BGRA → GPUI 图集。关闭会丢弃 worker，但进程工作集不保证回到冷值。[人物调度](../../desktop-gpui/src/portrait/mod.rs#L224) · [设备/读回](../../desktop-gpui/src/portrait/gpu.rs#L47) · [关闭](../../desktop-gpui/src/portrait/wardrobe.rs#L28) | 先做**保持同等画面**的有/无第二设备实验。用现有首页小人物的 CPU 栅格路径做小范围衣柜透视原型，按需出帧并正确处理透视插值；或核对框架是否提供可共享同设备的正式合成接口。按首帧、帧时、拖动、外层透视、透明边缘、恢复和内存共同决策。不因峰值直接删 3D，也不先把第二设备常驻换重复打开速度。 |
| P0 首页媒体 | `Photo` 保留一份 RGBA 工作像素及一份由 clone 转为 BGRA 的无效果图；`Applied` 另外持有模糊结果；显示区域没有用来定解码预算。离首页只更新可见/轮换状态，不丢已应用对象，实例页横幅还共用它。112 px 标题小图走一次完整图库解码再缩。[像素](../../desktop-gpui/src/home_scene/storage.rs#L120) · [复制](../../desktop-gpui/src/home_scene/storage.rs#L258) · [缩略图](../../desktop-gpui/src/home_scene/storage.rs#L355) · [切页](../../desktop-gpui/src/home_scene.rs#L378) | 磁盘保留原片；普通展示只持有按物理 viewport/裁切分档的衍生图。编辑才租用工作像素和无效果对照；关闭后回收，不动原图、轮换、拖动、取消与高 DPI。一次解码不等于直接把原始大图丢进图集；对图库和标题图做共享缩略产物验证。 |
| P1 实例封面与选择 | `player::shelf` 在首页刷新中遍历所有实例，读每个自定义封面压缩字节；选择实例和返回首页都会走完整刷新。封面以 `Image` 直接给 GPUI；画框缩至 32 px 并不会缩解码图，有 GIF 动画整帧成本。锁定的 `gpui-pre` 按内容哈希共享相同字节的解码，不是“同一张换个 Arc 就重解”；但 App 的 `ImageDecoder` 资产结果保留到显式移除，这条实例封面路径未做容量限制/逐版本回收。虚拟列表只削减建控件，不会削减前面的 I/O。[读模型与封面](../../desktop-gpui/src/player.rs#L75) · [刷新](../../desktop-gpui/src/main.rs#L549) · [实例库](../../desktop-gpui/src/player/library.rs) | 选择只更新选择和依赖字段，保留事务顺序与旧异步结果代次保护；发带稳定 ID/修订的轻行模型，用可见行加载有像素/字节预算的封面，概览和编辑单独请求大图。借已有目录缩略缓存的边界，不让两套缓存同时拥有相同像素。先用大量自定义封面和反复替换命中验证。 |
| P1 页面数据寿命与失效范围 | 根视图启动即建多个相关实体；Java、目录、下载、设置、服主按需创建后又多由根持有。离页部分观察已正确停，但详情、列表、表单、快照和其他缓存不因此释放。架子刷新把整份 `rows` 深克隆给已创建的 Java/诊断，并使根 `notify`；首页、徽标和隐页结果会共用较广的绘制路径。小回放测到首次上涨，不是每轮持续上涨。[根状态及 fan-out](../../desktop-gpui/src/main.rs#L66) · [根绘制](../../desktop-gpui/src/view.rs#L149) | 分开真业务状态、返回需要的少量 UI 书签和可丢弃的渲染数据；按修订共享只读指针或轻投影，重表/详情/纹理用明确上限或退出策略。保留选择、滚动、焦点、未保存草稿和任务真源；缓存要有命中与回收指标，不能为压内存盲目卸载。 |
| P1 调度与收起 | 首页启动并发准备架子、公告、首页场景/布局、标题、音乐和实例发现；首次自动扫描在产品策略允许时由启动入口触发。通用 `FileWork` 直接进 Tokio blocking，没有本层可见性优先级；丢弃回调也不必然取消已跑的阻塞 I/O。人物离窗跟随用 6/12 ms 计时，已有合并与失焦停止，但前台、指针静止在窗外仍有采样成本。为游戏销毁窗时服主及人物明确暂停，`Desktop` 与其他已开页面仍被保留，未见对下载详情同等的离窗处理。[启动](../../desktop-gpui/src/main.rs#L514) · [文件工作](../../desktop-gpui/src/file_work.rs#L13) · [窗外指针](../../desktop-gpui/src/portrait/pointer.rs#L50) · [停放](../../desktop-gpui/src/session_window.rs#L39) | 先保证启动入口/选中实例可用，次要装饰和发现按状态安排；优先对重 IO / 解码做细粒度并发预算、代次及背压，不新建一个无所不包的调度器。可见性和任务所有权分离：停窗口观察、人物和作废计算，不停止下载、游戏、服主管理器或该继续的音乐。分别验证首可操作、不可见 CPU 唤醒与窗口复原。 |
| P2 大列表和实时内容 | 实例库、资源网、Mods、本地终端已有窗口化；版本目录部分展开、Java 实例行、服主库、下载历史和失败文件仍存在把本页全部项建成元素的路径。服主本机以 450/1000/4000 ms 自适应轮询、只在终端相关页取尾部，这部分已避免全量日志；还需实测远程与任务详情高频更新对布局和文本状态的影响。[下载项](../../desktop-gpui/src/transfers.rs#L771) · [Java](../../desktop-gpui/src/java/view.rs#L538) · [服主库](../../desktop-gpui/src/server/ui/library.rs#L49) · [日志门控](../../desktop-gpui/src/server/workspace/observation.rs#L16) | 对实际能长大的列表虚拟化并保留稳定键、键盘焦点与滚动锚点。分开数据读取量、保留量与可见节点数；已限制的小列表不机械全改。 |
| 单独核实 框架/驱动/分配器 | 离线 Cargo 图为 `gpui-kit 0.12.0 → gpui-pre 0.3.15`，并非 `gpui-fast`。当前正常入口实测稳定时约 135–137 条线程，产品 Tokio 显式仅 4 个 worker，不能把其余全归 UI 或把线程栈的地址预留当 RAM。旧 Tauri 有 mimalloc 及专门收起路径，不能拿工作集裁剪当资源真正释放。[旧分配器](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/main.rs#L8) · [旧回收](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/window_memory.rs#L155) | 构造同尺寸 Release 空 GPUI Kit 窗口、共享后端不画首页、真实首页三段对照；采 VMMap/ETW 分出 image、heap、private data、thread stacks 与 GPU。GPUI Fast 另开同提交 A/B，观察滚动/局部更新和内存双指标，不把换后端和资源改造绑在一起。 |

## 现有做法不是从零重建

目录封面已做 144 px、160 条和并发 4 的边界，淘汰会让图集条目退出；实例库实际只为可见行建节点；本地服主只在需要时取日志，离开时撤销读和计时；首页小人物已不创建第二台设备、姿态不变时复用像素；衣柜只保留最新请求而不积帧。这些应当推广而不是推翻。[目录缓存](../../desktop-gpui/src/catalog_art.rs) · [小人物](../../desktop-gpui/src/portrait/inventory.rs) · [服主离页](../../desktop-gpui/src/server/workspace.rs#L253)

对标 [Zed 项目面板](https://github.com/zed-industries/zed/blob/main/crates/project_panel/src/project_panel.rs) 的长列表窗口化，以及 [GPUI Fast 的 retained mode](https://github.com/longbridge/gpui-fast#retained-mode) 的布局、文本和视图复用。前者不替项目做媒体读取和缓存；后者主要展示帧/CPU 改进，有缓存成本，不能直接换算本项目内存。Windows 调试图形层与优化发布基线分开采样，参考 [Direct3D 调试层](https://learn.microsoft.com/en-us/windows/win32/direct3d11/using-the-debug-layer-to-test-apps)。

下一轮先固化三条验收：同源 Release 的空闲/功能等价基线、衣柜 10 次关闭后是否平台化、图库与大实例库只为预算内的可见资源付费。长期目标不是某列任务管理器越小越好，而是**首次可操作不被次要资源拦住、重功能的内存只在有用时付出、切走后的无效工作归零，并且返回不明显变慢**。本轮未改变产品代码或交付文件，未验证签名套件、真实玩家资料、真人手感与游戏期间的性能。
