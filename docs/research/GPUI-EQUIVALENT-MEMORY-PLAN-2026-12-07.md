# 同流程、同画面的 GPUI 内存优化实施清单

现行实施方案见[双工作区目标架构与内存优化](GPUI-DUAL-TARGET-ARCHITECTURE-2026-12-08.md)，已纳入 mimalloc 及自研轮子审查中与内存相关的候选。下文保留旧探针、25 项清单及当时的判断，不再作为独立实施路线。

对象：YLMCL 当前主仓与用户指定的 `GPUI-layout-review-40f90d2/ylmcl-gpui-preview.exe`。目标是在**现有窗口仍可见并可立即正常交互**时，尽可能降低静置内存。5×/10× 是挑战值，不是交付门槛，达不到不放弃已经验证的收益。不要拿缩小窗口、换模式、关进程、搬进另一个进程、改变可见画质、延迟现有功能或强制换页换数字。保留 GPUI、桌面入口、所有任务和原有交互。优化不从必须达到某个数字倒推删功能。

前一轮已经验证的产品窗口实验、构建摘要和数据路径见[资源生命周期审计](GPUI-RESOURCE-LIFETIME-2026-12-07.md)。本轮新增独立的像素等价、D3D11 图集上传和空设备探针；没有将原型接到产品，也没有修改交付二进制或资料。

两端分别如何持有资源、签名套件实际占用和双端切换成本，另见[双工作区架构审计](DUAL-WORKSPACE-ARCHITECTURE-2026-12-07.md)。

## 已经能给出数值的部分

### 一份像素替代两份：180 组字节相等，具体的产品补丁

[首页存储](../../desktop-gpui/src/home_scene/storage.rs#L120)的 `Photo::pixels` 只为模糊保留全尺寸 RGBA，`Photo::plain` 同时持有同尺寸 BGRA。图库的 `prepared` 从 RGBA 克隆转换；`open_preset` 则从已创建的 BGRA 复制、转换回 RGBA。前端取景实际使用 `RenderImage`，不是通过 `pixels` 访问原色序；落盘的图库原文件另由 `source` 路径处理。

锁定 [image 0.25.10 模糊实现](https://github.com/image-rs/image/blob/v0.25.10/src/imageops/fast_blur.rs)按通道处理，但现有签名要求 `Vec` 存储。探针复制该版本到仓外，仅把输入放宽为可借用的容器，退化尺寸仍原样保留色彩元数据处理。对比**旧：先模糊 RGBA 再换红蓝通道**与**新：直接借用 BGRA 进行相同模糊**，180 个组合逐字节相等，涵盖透明像素、细窄/空图、2880×960 和 4096×2304。后者采样了模糊 0、4、8、12、16。探针计时不是正式时延基准。

产品落法：`Photo` 只持有 `plain: Arc<RenderImage>`；图库解码完就地换色序并移动缓冲，内置图不再反向复制；`blur=0` 继续直接借同一 Arc，`blur>0` 只读借用 `RenderImage::as_bytes(0)`，仍用同一 sigma、三轮 box blur、边缘规则与 alpha 运算。把借用输入的小改动落在一处维护，不在每次拖动时 `to_vec`；按图像库可维护的 API 或窄补丁选择实现。保留含 ORIENTATION 的原解码、源文件和落盘逻辑、取景及 GPU 退休。接入后须核内容色彩资料、合成、像素和编辑延迟；探针没有覆盖整个编辑产品路径。

**能消去的字节数**：4096×2304 一份 36 MiB；内置蓝夜场景 2880×960 一份约 10.55 MiB，都是每张在场图片的 CPU 像素数据量，不是本轮测到的整进程节省。默认山谷走另一条 `Image` 资产路径，不能拿这 36 MiB 充默认空首页收益。进一步把模糊临时全图变成等边缘、等舍入的条带/环形缓冲，只在逐字节与互动时延测试都过后再计入。

### D3D11：有上游机制，当前机器的合并收益却不大

锁定 `gpui-pre-windows 0.3.15` 的 `directx_atlas.rs`：页初始 1024×1024，每个新 tile 走 `UpdateSubresource`。[Zed #56349](https://github.com/zed-industries/zed/issues/56349) 是 Adreno/ARM64 的公开报告，非本机既定缺陷；报告比较过批量上传和 staging 后的 GPU copy。微软说明有争用时 [UpdateSubresource 可能造成两次复制](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-updatesubresource)，但不会由此自动推得启动器一定省几十 MiB。

本机 RTX 5070 Ti Laptop GPU，以 R8/RGBA 两种 1024² 纹理、6 个绘制帧、每帧更新同一 128² 区域进行隔离对照。逐个 16² 块上传共 384 次，与每帧一个合并矩形共 6 次，**8 次运行的纹理回读全部逐字节通过**。按各自设备基线扣除，私有提交增量之差约 **0.76–1.12 MiB**。没有复现上游的大量级问题；还没有用完整 GPUI 真实字体、同窗遮罩、缩放以及 staging/GPU copy 路径重放。不要把这个提案当成本机必然的降内存主力；完整路径若也只有该量级，只有不增加持续成本时才值得引入。

### 只初始化设备，不开窗，也有底座

三个新进程，无窗口、无着色器编译、无 swap chain、无图集；直接在本机创建无 Debug 标志的 D3D11 硬件设备：

| 阶段 | 私有工作集 | 私有提交 |
| --- | ---: | ---: |
| 设备前 | 0.73–0.77 MiB | 1.09–1.14 MiB |
| 只创建 D3D11 设备与 immediate context | 11.16–11.41 MiB | 52.77–54.17 MiB |
| 释放设备引用后约 0.4 s | 4.11–4.35 MiB | 17.67–18.93 MiB |

这是当前环境的**量级证据，不是跨机器的数学下限**，也不能与整窗的资源数字机械相加。按已测空首页约 94–96 MiB，5× 是约 19 MiB，10× 是约 9.5 MiB：后者已经低于本试验的裸设备私有驻留，不能承诺原有窗口模式的 10×。5× 也意味着完整窗口必须做到非常接近设备底座。真正的问题是逐层找出差额，而不是强制让工作集变小。

复现工件：仓外 `lab/diagnostics/runs/gpui-equivalent-memory-20261207/`；`blur/src/main.rs`、`blur/probe.log`、`atlas/probe.cpp`、`atlas/results.log`、`atlas/floor.cpp`、`atlas/device-floor.log`。两个 D3D11 程序只使用自己的设备和离屏纹理。图集统计读回前计数，以免把验证读回缓冲算入上传效果；进程退出后不留资源。

## 可实施项：每项独立计算，不把效果互相重叠的数字累加

分类：**实证**＝有本机组件或窗口证据；**已定位**＝源码有对应成本，收益未测；**有条件**＝上游或推导有做法，需先证明此处真实成本、且完全保留现有效果。前者也不等于代码已经集成。

### A. 窗口与合成：保留当前窗口、GPUI 和后端

| 编号 | 改动与落点 | 不变量和停止条件 |
| --- | --- | --- |
| A1 · 实证 | 图集小上传同帧合并。只合并已初始化的脏矩形，保留图集键与纹理页；另比较 ring staging + CopySubresourceRegion。看 `DirectXAtlasTexture::upload`，先用 Runtime/driver 栈确认命中。 | 不用每帧全页 CPU 镜像换小收益，不多等一帧，不覆盖旧字。不同页格式、CJK、透明字、缩放、显卡切换与设备重建测试通过才启用。RTX 合成场的效果已知很小。 |
| A2 · 已定位 | 按实际用量建小页、满了再增长；普通字形页、位图页、独立大图分开记账。不做一张大图把整个小图预算提升一档，优先复用空槽，最后一张引用退掉才退页。 | 先读/测每种页的真实数量、页上有效面积、GPU 上传与绘制批次；小页变多导致 draw calls 或第一现字慢就撤。Mozilla [WebRender Bug 1495977 和动态增长补丁](https://bugzilla.mozilla.org/show_bug.cgi?id=1495977)就是分离增容和逐出两步，不照搬数字。 |
| A3 · 已定位 | D3D11 `StructuredBuffer::ensure_capacity` 向 2 次幂涨，没有对应变小分支；记录各 buffer 空闲后的实际容量。把罕见大场景溢出放在单独的命令生命周期内，基本容量保留；只在 GPU 不再引用时归还超额部分。 | 不靠“空闲 30 秒就缩”让下一次滚动重复分配；以峰值场景、重复场景和慢帧差分决定。 |
| A4 · 有条件 | 按帧/单调 generation 复用上传 scratch，测动态 buffer 整块更新是否重复复制；CPU `Scene`、GPU 上传、DWM/呈现不能盲目叠加。resize 先检查旧深度目标和新目标是否短暂并驻、资源退休是否等到正确时点。 | 不修改 VSync、buffer count、显示同步与背压作为默认优化；缩放、Alt-Tab、跨屏和重建不能闪屏。Vello [#1781](https://github.com/linebender/vello/pull/1781)把旧中间纹理先销毁；[#1777](https://github.com/linebender/vello/pull/1777)区分外部引用释放与纹理生命周期，不能直接照搬到仍在 GPU 使用的对象。 |
| A5 · 已定位 | 避免启动后无变化也重复递交相同数据；稳定区域保留失效边界，命中时跳过 CPU 构造与 GPU 上传，必要实际呈现仍正常。 | 不使用截图代替活窗口。重放的命中区、焦点、读屏、标题栏拖动、关窗按钮和光标必须完整。Zed [#67915](https://github.com/zed-industries/zed/pull/67915)就修缓存命中导致的非客户区命中丢失。 |
| A6 · 有条件 | 剖析主窗 Direct3D 管线、色彩目标、D32 深度与其他阶段的真实字节；只有证实有重复/未用的输出才能合并或延迟创建。 | 锁定后端的深度在正常 quad 顺序中参与渲染，不是“2D 不需要深度”就能删。三缓冲改双缓冲也不是当前约束下默认可接受的方案。 |
| A7 · 有条件 | 终止无变化内容的无效动画唤醒，复用已稳定的布局；局部 cache 要有容量和生命周期、需监控重建。 | 保持光标闪烁、真实进度、悬停、帧时和插值。只看帧时改进不等于省内存。[GPUI Fast retained mode](https://github.com/longbridge/gpui-fast/blob/main/docs/retained-mode.md)保留更多记录；Zed [#67917](https://github.com/zed-industries/zed/pull/67917)明确是额外窗口缓存换锁开销，并非本次内存补丁。 |

### B. 像素、字形和衣柜

| 编号 | 改动与落点 | 不变量和停止条件 |
| --- | --- | --- |
| B1 · 实证 | 用上面的借用 BGRA 补丁删除首页 RGBA 常驻，[storage.rs](../../desktop-gpui/src/home_scene/storage.rs#L120)。 | 背景、取景、原图、模糊、切换对照和取消完全照旧；不允许借用路径退回到临时整图复制再计算。 |
| B2 · 已定位 | 固定同一解码尺寸/同一滤镜，把首页模糊的两块临时工作缓冲按经验证的条带复用，不改变现有滤镜。编辑器合并同图、同取景、同模糊的重复请求；前一代已过期的结果不能覆盖新草稿。 | 不抹掉可观察的中间反馈或更改现有 debounce；像素要求与 B1 相同，另测拖动→松开→撤销时延。 |
| B3 · 已定位 | 实例封面缓存建立唯一所有者。对于锁定 GPUI 的 `Image` 路径，已完成结果保留到 `remove_asset`；CPU 引用计数和 GPU atlas 独立，二者都要在安全点退休。优先清换图/已删除 ID 留下的旧代，之后清可无延迟恢复的闲项。[封面所有者](../../desktop-gpui/src/player.rs#L126) | 保持 GIF 的所有帧和时序、封面来源权限判定、替换抢占及同图复用。静态缩略使用目标尺寸只有在最终显示像素不变的优化路径才启用；不给用户可见列表增加先空后绘。 |
| B4 · 已定位 | `Gallery` 已有 160 个条目、144 px 衍生图和并发 4；把队列中下载体、解码峰值、CPU BGRA 和 GPU 页一起按字节核算，内容相同且使用参数相同的图只解码一次。复用实例与资源使用的通用预算策略，不合并不同信任域的访问。[目录图](../../desktop-gpui/src/catalog_art.rs) | 同请求热命中、合规安全边界和首屏完整；不是把 FIFO 替换成随手清空。参考 [Chromium 解码锁与像素预算](https://chromium.googlesource.com/chromium/src/+/refs/heads/main/cc/tiles/software_image_decode_cache.h)以及 [Skia GPU 资源所有权](https://github.com/google/skia/blob/main/src/gpu/ganesh/GrResourceCache.cpp)。 |
| B5 · 已定位 | 标题缩略和资源缩略目前先解码大图再缩；试验精确输出的行级解码/裁切复用、相同参数按修订缓存。以 Qt 的 reader 与pixmap 预算为设计参考，而不是按渲染位置盲降解码规格。 | JPEG 原生降采样与旧解码后缩放不必等价；差一个像素就不能作为对应场景的无损修改，默认保留路径。[Qt reader](https://github.com/qt/qtbase/blob/dev/src/gui/image/qimagereader.cpp) · [Qt pixmap cache](https://github.com/qt/qtbase/blob/dev/src/gui/image/qpixmapcache.cpp) |
| B6 · 已定位 | 只有已进入最终可见帧的 BGRA 保持活跃。整理人物旧帧、sidebar poster、屏幕更新世代中的重复反馈引用。用已完成旧帧作为下一帧工作空间仅在没有 GPUI/显卡引用时尝试；没有必要持有多个过期姿势。 | 保留原帧率、静止复用、人物透明层与还焦。当前已有“只保留最新姿态”，不要重复加一层时间过滤。 |
| B7 · 有条件 | 衣柜保留当下 D3D12/wgpu 的同一渲染结果；重点检查读回对齐尾部、临时通道转换、窗口缩放重建及关闭后的资源 fence/映射/设备所有者。已经使用 `MemoryHints::MemoryUsage`，锁定的 [wgpu 30.0.1](https://github.com/gfx-rs/wgpu/blob/v30.0.1/wgpu-hal/src/lib.rs)对应起步块 device 8/host 4 MiB，不是默认 Performance 的 128/64。测实际分配报告后，才试较小上限、已完成页的复用/退休。[本仓设备](../../desktop-gpui/src/portrait/gpu.rs#L98) · [wgpu 内存提示讨论](https://github.com/gfx-rs/wgpu/issues/8625) | 不说“改开 MemoryUsage 就省 180 MiB”；主窗空闲且从未开衣柜时不把衣柜实验记收益。不换 3D 算法、不保留第二台设备来做预热，不让关闭后下次打开变慢。 |
| B8 · 有条件 | 只复用真正同键的字形、布局与字体元数据；键包含比例、子像素位置、style、字体代次。量一下 CJK fallback 是否重复枚举，稳定文字复用 `SharedString` 与当前帧文本布局。 | 不把跨 DPI、主题、fallback 的缓存串起来；不禁止彩色 emoji、不换渲染模式。Zed [#67913](https://github.com/zed-industries/zed/pull/67913)只在证明不会交互的文本边界里合并，并非通用强行合并 runs。 |

### C. 数据、任务和分配器

| 编号 | 改动与落点 | 不变量和停止条件 |
| --- | --- | --- |
| C1 · 已定位 | 一个 `Arc<[Row]>` 或按实例修订共享的只读模型，Java/诊断只存自己需要的引用或轻投影；根的 `Event::Shelf` 不再把整份数据深克隆两次。[刷新写入](../../desktop-gpui/src/main.rs#L169) | 保留账户 epoch、注册表 epoch、前台选择和失败后的回落，本次一致的快照不拆成跨代。小型库别为减少几十 KB 创造一套复杂应用框架。 |
| C2 · 已定位 | 选中实例时重算选中实例、登录等依赖字段；复用版本、描述、封面当且仅当真实修订没变。文件级变更及外部写入仍触碰旧的刷新检查点，可合并的是验证过相同的重复 I/O。 | 不允许为了命中缓存而隐去一项旧版在返回时能立即看到的变化；并发移除、快速切换、外部修改、大库校验。 |
| C3 · 已定位 | 分页不能每次复制并排序全部历史。[下载历史](../../crates/ylmcl-app/src/tasks.rs#L1561)先保留现有历史授权、筛选、排序和首屏查询结果，尝试只排必要区间再 clone，或按现有修订维护小型索引。活动任务徽标只算它实际消费的聚合数据，不从完整任务列表反复派生。 | 顺序、同时间 tie-break、恢复记录和原子终态必须相同。正在编辑或读的历史不被“内存清理”伪造为不存在。 |
| C4 · 已定位 | 实例列表已虚拟绘制，但后台仍可预先读数据和为全部行建辅助状态；长 Java/下载/服主库把渲染、数据量和焦点三个账分开，先消除重复，再按可见区准备重字段，复用有稳定键的行状态。 | 键盘可到任意行、可访问名称、焦点恢复与滚动锚点不变。任何可能让原本即刻可用的筛选变迟的惰性工作不进入等价补丁。[实例行模型](../../desktop-gpui/src/player/library/rows.rs) · [Zed 项目面板](https://github.com/zed-industries/zed/blob/main/crates/project_panel/src/project_panel.rs) |
| C5 · 已定位 | 协调通道按语义拆：界面级可覆盖进度用 revision/watch；登录、错误、确认、提交和终态保留原顺序及可靠交付。合并重复算同一结果，兼用现有徽标聚合和下载变更订阅，不把业务队列变成“一律最新覆盖”。 | 并发恢复、取消、快速重试、失败日志、终态到达时机不回归；路径上的回压不阻塞 GUI 线程。另查隐藏页是否仍生成无消费者数据，不能停其独立业务工作。 |
| C6 · 有条件 | 按阶段测文件 worker、Tokio、Windows 线程池及 GPU 线程的栈提交与缓存。只裁掉可证冗余的运行时/重复队列，用 Tokio 的 blocking pool/keep-alive 由实际延迟决定，不先砍并发。 | 下调并发不得改变读盘/下载吞吐、首个操作或误触栈溢出。之前 Debug 已有栈溢出，禁止通过盲降栈预留省指标。[Tokio Builder 源码](https://github.com/tokio-rs/tokio/blob/master/tokio/src/runtime/builder.rs) · [阻塞线程复用讨论](https://github.com/tokio-rs/tokio/discussions/3251) |
| C7 · 有条件 | 对同时活跃堆、已释放但仍驻留页、Windows/COM/驱动私有区分别归因。只有 Rust/Win32 heap 确实留空页时才比系统分配器、mimalloc 和寿命分区；可独立归还的大块 scratch 与生命周期长的小对象分开。 | 保持最坏帧时、导入、重复打开和低内存下行为；只看程序启动一次的 RSS 无效。参考 [mimalloc purge/decommit](https://github.com/microsoft/mimalloc)与 [jemalloc #2751 关于 freed/dirty/resident 的讨论](https://github.com/jemalloc/jemalloc/issues/2751)。不能把分配器调优用于“修驱动私有内存”。 |
| C8 · 有条件 | 已打开的 HTTP/TLS、会话和流仍正常工作；同协议/配置相同才消除重复的只读全局数据、公共根证书或重复缓存。对 AppService 启动保留旧的同步错误检查，仅去掉确定同义/不可观察的冗余初始化。 | CurseForge 的独立策略、授权边界、超时、透明失败和网络回执保持原样。不能为省内存把第一次该报的错误延到点击后。 |
| C9 · 有条件 | 以固定 Release 比较编译特性，对非运行必需的诊断/回放代码与实际被触碰的映像页分开量；同一份源码保留 Debug 定位能力，最小交付基线不捆绑实验。 | 体积、文件映射和私有工作集不是同一数据。不能关掉产品能力来减少链接体积；也不拿跨版本 Debug→Release 的差额当业务优化。 |
| C10 · 有条件 | 用稳定输入下的 IO/CPU trace，拆出重复序列化、整页 format、列表搜索下临时字符串和重复元数据；常用字段可预先按修订缓存或用紧凑的行投影。优先只做数据上能独立定位的大块。 | 字符归一化、排序、过滤、可访问名称、诊断文本不变；没有 MB 证据的微重构放后面。页面首次打开、长日志刷新与冷首帧都不拖慢。 |

## 实施顺序与验收

1. **用两个独立入口立基线，避免干扰证据。** 同提交同锁定 Release，测试探针版记录所有者字节，另用不插桩的正常入口做最终测量。空 Win32、D3D11 device-only、同尺寸空 GPUI Kit 窗口、同窗 ASCII/CJK、完整默认首页、4K 自定义图、衣柜开关后、访问全页后的首页，分别独立测并交换先后。固定 DPI、适配器、分辨率、资料副本、焦点、线程追踪和网络夹具；从首次可用和 30/120/300 秒记录，不用“最小那次”。先看实际空窗距设备底座有多远。默认首页和大图场景分别报告，不汇总成一个虚假的百分比。
2. **第一批可写代码：B1 + C1/C3，彼此独立提交。** B1 已有逐字节原型，直接做实际编辑器集成；C1/C3 在当前数据和使用时机内移除副本、重复分页和徽标投影。跑 0/1/1000 实例、同名实例、历史排序和外部修改。若产品空首页没有分到大图，不预报这批能显著降低空首页；它会降低重资料场景的真实常驻及峰值。
3. **第二批针对测出来的大桶：A2/A3、B3/B4、C2/C5。** 加资源清单字段：owner/revision、已分配字节、有效字节、GPU 在途、当前可用态与最大高水位。常用数据已命中就不清；GPU 用完再回收。A1 全窗复跑，只有该设备与完整帧数据能证实更大收益或几乎零成本时合入。不要用合成离屏的 1 MiB 直接代表所有 GPU。
4. **最后才做当前窗图形底座等价改造。** 按 A4/A5/A6 顺序验证真实驱动私有区、实际表面和 buffer 的有用字节；可以减少中间副本和闲置容量，不能替换窗口模式、删 depth 功能、改变 present 帧时或把所有像素转进 DWM 计数。做不过等价验收就保留收益较小但正确的组合。框架更新/GPUI Fast 另做可逆对照，不混进资源补丁。

**验证不是只测 RAM。** 记录私有工作集、私有提交、总工作集、整组进程及可取得的 GPU/DWM 增量、页错误、CPU 唤醒和窗口可用时间；不要将共享 GPU 与 RAM 相加，也不要把同一共享页面重复算独占。用 [VMMap](https://learn.microsoft.com/en-us/sysinternals/downloads/vmmap) 和 [WPR/WPA](https://learn.microsoft.com/en-us/windows/apps/develop/performance/disk-memory)分别采堆、VirtualAlloc、线程与驱动，判别不同内存币种。换缓存/分配器的候选做 A→B/B→A、多轮，拿较短典型输入和长尾都对照；P50/P95/P99 的首个真实响应/呈现时延不能恶化。在不预热的情况下，测静置后第一次点击、滚动、输入法、打开衣柜/对照与读取同一页面；按[项目回放](../GPUI-UI-REPLAY.md)核真控件和状态，正常窗口另测 present、焦点和 DPI。包含 CJK、emoji、子像素、透明、圆角、叠层、调主题、窗口遮挡再出现和设备丢失。再验证下载、游戏、服主、音频、日志终态及草稿、格式版本、持久数据全保持。动态画面按同一时间科学抽帧，不用“肉眼看差不多”替代像素或语义证据。

**排除项：** `EmptyWorkingSet`、内存压力伪造、降窗口分辨率/帧率、定时全量 GC、为抢读数提前销毁仍可能马上使用的资源、压缩响应需要的活数据、把私有页改成映射后不计实际占用、把热启动挪到首次触发、后台关 UI、拆进程、用一张截图托管交互。Windows 提供 [DXGI OfferResources1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_5/nf-dxgi1_5-idxgidevice4-offerresources1)，但资源可能丢失/解除提交，不能用在要求下次立即可用的活像素上。只有中立统计和相同可用态下的真实收益才计入接近倍数。
