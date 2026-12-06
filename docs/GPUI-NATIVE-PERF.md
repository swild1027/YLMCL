# GPUI 原生性能：研究与验收

性能与功能正确、视觉及手感同为切换门槛。不上来就全局加缓存、请求固定帧率或搬 Web 的刷新模型。先定位触发一帧的输入、失效的实体和占住资源的拥有者；再让同一轨迹的证据判断收益。

## 已查源头与应用决定

| 来源及适用范围 | 对 YLMCL 的决定 |
| --- | --- |
| [Zed/GPUI `list.rs`](https://github.com/zed-industries/zed/blob/main/crates/gpui/src/elements/list.rs)；[Slint 的 ScrollView 与 ListView 区别](https://docs.slint.dev/latest/docs/slint/reference/std-widgets/views/scrollview/) | 目录内的滚动容器不是虚拟列表。用 GPUI 原有的 `ListState`：筛选条、项目、分页尾项共享一个滚动面；追加只 splice 新项，变化的头/尾重测，展开详情时保留原逻辑位置。按真实视窗与邻近行准备封面，不维护一份全量界面树。 |
| [Zed 行布局字符串 PR #22566](https://github.com/zed-industries/zed/pull/22566) 与 [文本滚动讨论 #24260](https://github.com/zed-industries/zed/discussions/24260)；[GPUI Kit #3695](https://github.com/longbridge/gpui-kit/issues/3695) | 排版缓存不一定改善连续滚动，输入、布局、GPU 提交要分别测。在 YLMCL 先限制项目行的实例化，把版本选项的构建放在数据变化时，不因每张封面加载而重建选项。短选择本来就无需搜索输入、查询状态或加载提示。 |
| [Zed 的前台/后台执行器分析](https://zed.dev/blog/zed-decoded-async-rust) 与 [性能调查流程](https://zed.dev/docs/performance) | 文件、网络和解码在后台；UI 侧只提交结果。新版本/来源淘汰旧读取，过期任务主动中止且仍比对结果代次。取消只读查询不等于停止安装或建服，不把后台持久任务挂在一个组件上。 |
| [Zed 关于图片生命周期的讨论](https://github.com/zed-industries/zed/discussions/56737) | 这不是固定版本定论；对照实际锁定源码。目录封面后台限尺寸解码成 GPUI 的 BGRA 图片，供 GPU 图集使用；不再转 PNG 让 UI 重解码。缓存驱逐时删界面侧引用并释放图集项。图片 URL 与像素不得影响安装凭据。 |
| [GPUI Kit 可选 Fast 后端 PR #3375](https://github.com/longbridge/gpui-kit/pull/3375)；[GPUI Fast #48](https://github.com/longbridge/gpui-fast/pull/48) / [#55](https://github.com/longbridge/gpui-fast/pull/55)；[其测量方法](https://github.com/longbridge/gpui-fast/blob/main/CONTRIBUTING.md) | 实查锁定的 Kit 0.12.0 当前默认走 **GPUI Pre 0.3.15**，锁有 Fast 不等于产品进行了保留式渲染。另做同源码、同配置、同显示设备的 Release 对照；不要只用 Gallery 数字代替 YLMCL。上游修过滚动区域的依赖追踪、虚拟行移出视窗和复入问题；Fast 切换还要核对焦点、命中和关闭，不先定结论。 |
| [Zed 的 120 Hz / Metal 改动及其回归](https://zed.dev/blog/120fps) | 高帧率结论必须绑定平台、GPU/实际显示器和动态轨迹。Metal 提交同步的取舍不能直接抄到 Windows；帧送得多也不等于人物更跟手。以帧时间尾部、停顿和空闲开销验证，不让隐藏层永久驱动帧。 |

## 首个真窗读数：目录的工作量不随已过页数积累

用 [目录滚动探针](../scripts/gpui/measure-catalog-scroll.ps1) 在同一台 Windows、144 DPI、1050×690 逻辑窗口向 Modrinth 模组目录发送相同的 64 个滚轮刻度。对照旧的原生非虚拟目录提交 `c6a1617`，归一化方案 `cb36a3f` 已实测浏览和分页。

| Release | 滚动期间走到的不同项目 | 任一采样时 UIA 暴露项目按钮峰值 | 终点进程工作集 |
| --- | ---: | ---: | ---: |
| 非虚拟目录 | 60 | 60 | 180.9 MiB |
| 虚拟目录、近视窗封面 | 41 | 6 | 173.9 MiB |

按钮数量证明可交互树没有把之前每一页都留在当前视窗；它不是精确的 GPU 绘制项计数。采样窗口、实际经过项目数与后台传输量并不相同，不能从这两次记录计算同负载 CPU 加速或帧率改善。原日志保留独立工件哈希、时间及 CPU，供后续在固定夹具上配对。

## Windows：避免不必要的前台唤醒

- 服主配置、维护等页面只查运行状态；运行概况和终端才消费日志游标。页外没有持续的 `logTail`，返回沿用旧游标追上。终端失败时保留上次有效日志并单列报错，不把它和 JVM 运行状态混为一谈；常态空批次不失效渲染。
- 人物在系统窗口外的鼠标跟随仍保有原来的采样节奏。系统查询搬到工人线程，只有物理位置或窗口矩形有变化时才唤醒实体；同一帧前的多个变化合并。最终坐标仍在窗口线程转换，避开工人线程 DPI 上下文差异。失活、隐藏、禁用动效会撤销采样。这个改动减少的是空闲前台工作，不等于已经测出卡顿改善。
- Windows 实验以 `db560a7` 的独立归档切换 GPUI Fast：Release 编译成功，但真窗启动前进程以 `0xC0000139`（`STATUS_ENTRYPOINT_NOT_FOUND`）退出，尚未定位具体入口；Pre 的同轨迹此次未取得可用前台窗口。没有可配对的新旧帧时间，保留 GPUI Pre，不能把编过或调用了 retained API 当成生产收益。

## 真实产品证据如何分层

- **启动与交互。** 冷/暖到第一个可用按钮；点下第一反馈、搜索切条件、列表滚动/分页、弹层打开与返回和窗口关闭。记录长尾、焦点、取消及掉队结果，不用新装数据的空白首页外推重载项目。
- **渲染。** 固定 DPI、尺寸、显示刷新率、皮肤和固定输入轨迹。报告像素实际变化的间隔与（工具可测时）主线程/绘制/呈现分项、P95/P99、最坏帧和丢帧比；明确是合成画面、提交时刻还是 CPU 时间。布局行数是架构证据，不是 FPS。
- **资源。** Release 下分空闲、活跃、离页回收、重开；测本进程 CPU、工作集及可用的 GPU 引擎/内存信息。相同轨迹先找明显成本，再改代码；未见采集工具的指标写“未测”，不用框架广告补数据。
- **组合门槛。** 玩家与服主都要跑相同协议，重点检查记录多、列表/终端/备份同步进行、弹层套选和低速源。先保真、新旧可退；后端修订、焦点与图形没有相同结果时，即使某项时间更短，也不切默认。
