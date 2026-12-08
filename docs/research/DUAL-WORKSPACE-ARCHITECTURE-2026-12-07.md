# 玩家端与服主端：一个工作台，独立的业务所有权

在这份审计基础上收敛的完整设计见 [YLMCL 双工作区目标架构](GPUI-DUAL-TARGET-ARCHITECTURE-2026-12-08.md)。本文继续保留当时的签名 QA 样本和上游对照，不作为分散实施路线。

当前范围：玩家端、服主端本机及远程工作区、签名管理器、两类 JVM、后台任务和跨端关联启动。优化只改变内部资源/工作怎么被拥有和调度，不改变现有窗口、功能、操作、时序及回执。项目双端设计以自己的任务为准；外部源码只借鉴观察、生命周期和性能方法。

## 现有分工要守住

| 层 | 权威状态与工作 | 不能跨过去的边界 |
| --- | --- | --- |
| 桌面壳 | 当前模式、导航、窗口、焦点、弹层与共享入口 | 切换模式不能修改实例或服务端实际状态；不把桌面根变成所有业务的第二个真源。 |
| 玩家 | 页面持有读模型与草稿，AppService 和共享启动链持有真实实例、身份、下载事务与客户端会话 | 请求已提交 ≠ JVM 已创建；JVM 已创建 ≠ 窗口可见或已经进世界。游戏前后的保持打开、最小化、收起偏好照旧。 |
| 服主 | 页面持有选服和工作坊草稿；签名管理器持有服务端 JVM、指令、持久任务、日志及配置事务 | 切回玩家不停止后台活。远端状态和权限不可当本地 JVM 状态，管理器的观察错误也不是“服务已停”。 |
| 跨端桥 | 传递已关联的玩家实例、选中的服务器、已观察运行代次与端口，复用共享玩家启动 | 仍按服务器身份、运行代次和实际端口确认；不改玩家常用地址来实现一次性直连，失败仍走原恢复入口。见[服主直连订阅](../../desktop-gpui/src/main.rs#L843)和[共享启动面板](../../desktop-gpui/src/transfers/launch.rs#L33)。 |

套件安装不等于玩家侧启动管理器。签名管理器现有按需运行、空闲退役、活动任务阻止退出机制是有用的所有权边界；不为压数字合并进 UI，也不把视图缓存搬到它那里。

## 补测的签名 QA 双端样本

使用历史签名 QA Release 配对（仓外 local-detach-parity/.tmptolkI0），只将签名制品目录复制到新资料。用正常窗口验证管理器启动，登记一台隔离合成停服样本：假 JAR 只有识别元数据，eula=false，没有启动 JVM，没有发命令、接公网或读写真资料。终端和双端切换用所属窗口 UI Automation，没有模拟全局键鼠。

| 正常窗口状态 | 桌面私有工作集 / 私有提交（MiB） | 签名管理器私有工作集 / 私有提交（MiB） |
| --- | ---: | ---: |
| 玩家直开，装好套件但未进服主 | 99.38 / 260.52 | 未启动 |
| 服主直开，空库存 | 56.96 / 203.07 | 1.88 / 8.03 |
| 服主直开，一台已登记停服 | 58.62 / 205.80 | 2.16 / 10.17 |
| 该服打开终端 | 60.30 / 207.44 | 2.18 / 10.30 |
| 同一桌面，从服主切到玩家 | 88.60 / 246.64 | 2.05 / 10.13 |
| 同一桌面，切回服主 | 88.08 / 245.92 | 2.20 / 10.59 |

这条路径里，切回服主的桌面比切前多约 29.5 MiB 私有工作集，管理器变化很小。**证明单端的冷启动不能代替双端使用后的驻留基准，不证明 29.5 MiB 全是玩家视图**；其中可能有驱动、字体、图片、后端首次接触，要做分层归因。也不代表有 JVM、高频日志、真实远端面板或大服务器库的成本。历史 QA 已用原协议正常退役，无本次测试进程留存。

用户指定稳定预览也在隔离资料试了该 QA 制品，未观察到它拉起匹配的签名管理器，未通过此预览的签名端到端验证。没有改公钥、跳过验签或把旧版结果冒充新版；未确定具体未拉起的原因。此前空服主回放仍单列。

原始证据在仓外 lab/diagnostics/runs/gpui-dual-boundary-20261207/：正向为 matched-paired/signed-metrics.jsonl、matched-paired/measure.ps1 和 matched-paired/retire-result.json；指定预览的尝试在 current-paired/、current-sign-diagnosis/。较早的尝试对 Windows 长路径归属处理有缺口，不作为正向证据。

## 把所有权和调度落到现有路径

### 一、按寿命存状态，不按页面名称全量留存

- **玩家端**：区分实例/账号/下载的事实、筛选/焦点/草稿、可重建的图和行数据。Java 与诊断共享同修订事实，避免根刷架子时深克隆；封面和露出的场景按真实来源身份复用。检查纯服主入口的玩家专属实体，只去掉不会被使用且此前不可观察的初始化，不把首次切换的既有准备成本推到点击之后。[切换与原页恢复](../../desktop-gpui/src/main.rs#L777)已有逻辑，优化中保留。
- **服主端**：[saved_workshops](../../desktop-gpui/src/server/workspace.rs#L461)按服务器存整个旧工作坊；[Workshop::new](../../desktop-gpui/src/server/workshop.rs#L83)同时创建配置、扩展、维护、备份、点位实体。查实际访问多服后**哪一页持有多少已加载数据**。每服应当保留的是草稿、未完成确认、与注册和修订绑定的选择等；不是无界保留所有历史库存、备份详情、生成的展示文本或重复的 diff。先共享和断开重派生数据的多余引用，保留能维持原热回退速度的那份必要缓存。草稿和业务状态不进入缓存逐出，返回不增加旧版没有的等待、闪烁或预热。
- **别把远程等同本地。** 本地有服务器 ID、JVM 代次与可靠日志游标；远程还有面板会话/权限代次、请求确认与实际观察的区别。缓存只在相同归属和修订下共享，续签后不沿用旧拒绝或旧授权，不把凭据/原始日志进通用遥测。

### 二、区分结果作废和实际工作结束

- [本机观察](../../desktop-gpui/src/server/workspace/observation.rs#L154)已按状态用 450/1000/4000 ms，只有概况/终端读取日志尾；[远程 Session](../../desktop-gpui/src/server/remote.rs#L168)已有可见性、generation、取消轮询。这些应保留，不预设“越少轮询越好”。只去掉两条路径重复观察同一事实、或没有消费者却仍生成重投影的工作。
- [run_read](../../desktop-gpui/src/server/workspace.rs#L312)有两个许可，外层异步句柄可 abort，但已经开始的阻塞读取不一定停。给每笔可取消观察记住委托者、对象 ID 和代次，区分排队取消、运行中可主动检查点退出、运行中不可中断。许可由实际工作持有到它退出，不因为视图不再接结果就提前还。业务命令不按可见性取消，真实事务继续到原终态，不默默重发。
- [完整上下文](../../desktop-gpui/src/server.rs#L89)和实时状态/尾部来自多个 RPC。先删同修订下的重复序列化与解析。只有测到 IPC/解析是大头才提协商式的只读轻量查询，保留旧协议、错误粒度和采样语义。打包读请求不自动成为跨所有者的原子快照。

### 三、终端少复制一份快照，不少一条日志

管理器已按 33 ms/最多 128 条聚合，且保留原始文件、告警和代次；桌面 [Journal](../../desktop-gpui/src/server.rs#L234) 已限制 1000 行及约 1 MiB 文本，校验断段。不要为了 RAM 再无故减历史。

实际可改的是 [visible_lines](../../desktop-gpui/src/server/workspace.rs#L731)：每次渲染扫描筛选，并克隆所有匹配行，跟尾又调用同一函数只取长度。用日志代次、游标和筛选条件维护有序索引，跟尾直接用索引长度，只为可见行组装样式和交互。已打开的单行详情保留一份独立快照，不随尾部滚动指到别行。验证 stdout/stderr、跨行 ANSI 状态、滚动锚、日志断代、完整日志和复制按钮全部保持原意。

远程面板的输出不假定有本机增量游标；先消除同正文的额外副本和重建，有提供方顺序/片段契约才做等价增量。不能用“只留最后一次状态”替代日志、指令回执和终态。

## 实际查过的长桥与 GPUI Kit 源码

| 公共资料 | 可借鉴点 | 不将其外推为 |
| --- | --- | --- |
| [Longbridge Pro Showcase 清单](https://github.com/longbridge/gpui-kit-showcases/blob/c7c7d61a933a86f45b053cbbdc36872f7cac889d/apps/longbridge-pro/manifest.json) | 公开目录说明是密集行情/图表生产场景，清单的 source 为 null。 | 不声称看过 Pro 产品内部源码或它的 RAM，不把 Lite 当 Pro。 |
| [Longbridge Lite 图表状态](https://github.com/longbridge/longbridge-lite/blob/31cfea85615da44207aea7d4cd43f69a5d936d20/app/main.js#L772)和[行情连接](https://github.com/longbridge/longbridge-lite/blob/31cfea85615da44207aea7d4cd43f69a5d936d20/app/quote_stream.js#L385) | 偏好单独持久化，行情响应缓存按标的/周期/时间划分、有限、命中不重建；变更标的时退旧订阅和 generation 双门控，旧响应不能发布。 | 不引入其 QuickJS Shell/交易流程，不把可覆盖的行情更新语义用来丢服务器终态或日志。 |
| [Longbridge Terminal watchlist](https://github.com/longbridge/longbridge-terminal/blob/main/src/tui/systems/watchlist.rs) · [公开协议](https://github.com/longbridge/longbridge-terminal#json-rpc-server) | 首屏快照加后续事件供多个投影消费，连接拥有者不放在每一行表格。 | 这是另一款终端，不是 Pro 内部实现；不改现有签名 IPC 边界。 |
| [GPUI Kit 的 Tig 示例](https://github.com/longbridge/gpui-kit/blob/c9fbc41e6511c38f98579d2b9f778d3b6896142f/examples/tig/src/app.rs#L206) · [虚拟列表源码](https://github.com/longbridge/gpui-kit/blob/c9fbc41e6511c38f98579d2b9f778d3b6896142f/crates/base/src/virtual_list.rs) · [维护者讨论 #2896](https://github.com/longbridge/gpui-kit/discussions/2896) | 历史摘要与选中详情分别加载，修订淘汰旧结果；行渲染可能重复，永久订阅不能在行 renderer 中注册。 | 虚拟显示不代表提前加载的数据少；[Kit #2566 的大文本问题](https://github.com/longbridge/gpui-kit/issues/2566)也是反例。不要把整个服主日志塞进通用编辑器来逃避所有权问题。 |
| [GPUI Fast 的 Windows 图块源码](https://github.com/longbridge/gpui-fast/blob/0790213d2756c158fd254fabfdd1e05550b05173/crates/gpui_d3d11/src/fast/layers/tile_cache.rs) · [保留式等价测试](https://github.com/longbridge/gpui-fast/blob/0790213d2756c158fd254fabfdd1e05550b05173/docs/retained-mode.md) | 默认每窗 64 MiB 图块预算、闲置纹理池最多 8 张；淘汰先池后旧图块，当帧要用的东西不为凑数字而淘汰。 | 预算不是固定分配，不是实际 RAM。可借预算/等价测试，不替换已锁定的 GPUI 后端，也不让玩家和服主各持一份大绘制缓存。 |
| [GPUIFileManager，Windows GPUI Kit 客户端](https://github.com/XPOL555/GPUIFileManager/blob/52df4eeff90594db5f62dc2b789b493f8889e909/src/folder_sizes.rs) | 目录扫描按 listing 一组取消；既能清旧排队，也在遍历途中检查取消，结果缓存有上限。 | 用于可取消的观察、扫描投影，不照搬遍历范围和时延，不取消核心下载、备份和写事务。 |

向 Linux 学的是纪律，不是把内核机制移植到桌面。用 [workqueue](https://docs.kernel.org/core-api/workqueue.html) 作“工作与执行资源分开，按实际需求管理并发”的思想参照；用 [RCU 的发布与回收分离](https://docs.kernel.org/RCU/whatisRCU.html) 检查旧读者和 GPU fence，Rust 中优先使用项目已有的不可变 Arc、修订、拥有者和完成语义，不手造 RCU；用 [devres](https://docs.kernel.org/driver-api/driver-model/devres.html) 检查资源是否跟真实拥有者收尾，取消、关窗和设备丢失时不靠到处写定时清理。

## 按双端真实路径验收

1. 玩家直开（未装/已装套件）、服主直开（空/一台/多台停服）、玩家→服主→玩家→服主、同名切服 A→B→A、重页后空闲和未保存草稿。对有后台工作时，另验本服运行时切玩家、在配置页期间日志继续收集、回终端归属正确、远端断线及权限续期、当前服务端代次直连玩家。
2. 分开统计桌面 UI、共享玩家/下载引擎、签名管理器、客户端 JVM、服务端 JVM、系统图形。远端服务本身不计本机 RAM，但本机对它的连接/投影计。各组分别记录冷首次、热回退、第一次实际输入、静置后和多次切换的内存平台；没有归属就保留缺口，不能用退役进程和清工作集补足目标。
3. 第一批各做小且有证据的独立修复：玩家共享快照及已证实的像素副本，服主日志投影与工作坊留存。保留现有共用所有者。只有量到真实压力才加共享读取或修订索引；不先加全局总线、多层代理或通用调度框架。
4. 只认两端体验同时不退步：起手首帧、读屏、IME、标题栏、焦点、同一滚动、草稿、终态、后台 JVM/任务/音乐以及实际直连语义。GPUI 用项目回放核控件，涉及真签名、活服务、系统窗口和首次呈现再用隔离正常入口。以[等价优化的统一计量](GPUI-EQUIVALENT-MEMORY-PLAN-2026-12-07.md)衔接，不用空壳替换真负载。

本轮未改变产品代码。后续评审每条路径问相同的问题：**归谁拥有，为什么现在仍活着，谁能取消，哪个代次能发布，什么时候真正释放，以及哪条实验验证过这个取舍。**
