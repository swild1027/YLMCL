# 全项目实现对照：哪些成熟方案值得借，哪些不必换

2026-12-03，本轮是选型审查，不是迁移记录。比较对象是 `main@abcdb68` **加当时保留的工作区改动**。已决定的产品与工程项在[双端升级计划](../SHARED-UPGRADE-PLAN.md)，本页保留当时的对照依据；后续采用、试点与保留的实际结果见该计划文末。不同技术要分别判断它改善的是结果正确性、机器开销、互操作性还是维护成本。

现行 GPUI 与双端源码的复核见[自研轮子审查（2026-12-08）](DEPENDENCY-REUSE-AUDIT-2026-12-08.md)，其中单列已完成替换的项、仍可替换的部件和新的隔离实证。

## 范围与证据分级

根工作区 9 个 Rust crate，另含独立 Tauri、玩家 React、独立服主 React/传统 JS、游戏侧 Java 适配器和权限桥、CLI、工程脚本、CI、测试与基准。按文末口径清点 568 个源码、样式、入口或工程验证文件，归入 21 组；依赖声明、锁文件、工程协议及既往反例另外核对。**全量是指文件清点与模块覆盖，不代表逐函数等价证明。** 每组挑决定其取舍的实现作源码对照；本轮直接探针只覆盖下表标出的场景。二进制、图片素材、运行数据、归档和第三方依赖不是自研实现，不以其数量充覆盖率。

- **实证差距**：用生产源码的函数或实际导出接口得到可核对的差异；指出没有量到什么。
- **外部先例 / 试点**：社区有在用的实现或方法，但没有本项目端到端赢的证据。
- **保留 / 不等价**：已有成熟实现，或领域约束比通用库的保证更强。两端共享比较口径，不把一端结果推给另一端。

## 直接核过的四个差距

| 场景 | 本机观测 | 应该怎么判断 |
| --- | --- | --- |
| Forge/NeoForge Maven 版本目录 | 抽取当前 [parse_maven_versions](../../crates/ylmcl-app/src/catalog.rs) 和路径段校验，用合法合成 XML：注释中提到已退役的 47.99.0，真正的版本节点只有 47.1.0。现逻辑列两项，roxmltree 0.21.2 只遍历正确层级的元素，列一项。 | 这是正确性反例，不是声称官方源现在含这段注释。优先用 XML 解析器按 Maven 的 metadata/versioning/versions/version 取值；镜像回退、Forge/NeoForge 过滤与排序留给业务。[Maven 数据模型](https://maven.apache.org/ref/current/maven-repository-metadata/repository-metadata.html) · [roxmltree](https://github.com/RazrFalcon/roxmltree) |
| 玩家基础 ZIP 导出的 CRC32 | 抽取[导出器](../../crates/ylmcl-app/src/export.rs)逐位 CRC 函数，与锁中的 crc32fast 1.5.3 对同一 16 MiB 合成字节执行 release 对照。交错顺序、一次预热、各七次计时：中位 **26.928 ms / 0.319 ms**，两侧均为 `4585fa68`。后者按 64 KiB 更新。 | 只量校验内核，不是整包导出快 84 倍。先用真实 Mod/config 包测端到端；优先换单一校验点，或试现有 zip crate 的 Stored 写入器。保留大小检查、文件筛选、失败不发布。[crc32fast 上游](https://github.com/srijs/rust-crc32fast) · [ZipWriter](https://docs.rs/zip/latest/zip/write/struct.ZipWriter.html) |
| 服主远程面板连接复用 | [面板构造器](../../crates/ylmcl-server-suite/src/panel.rs)每次建 Client；[翼龙状态查询](../../crates/ylmcl-server-suite/src/panel/pterodactyl.rs)至少有 detail 和 resources 两次请求。用该构造函数在 HTTP/1.1 回环服务同源顺序 GET 8 次：每次新建 **8 个 TCP 连接**，复用一个客户端 **1 个**。 | 证明连接可复用，未测真实面板 TLS 时间。按传输策略复用客户端，凭据仍按绑定、按请求设置；保留禁重定向和电源/备份写命令不自动重发。玩家下载已有共享 runtime，不要仿照面板另建一层。[reqwest 文档](https://docs.rs/reqwest/latest/reqwest/struct.Client.html) · [Rust 社区讨论：连接池与并发是两回事](https://users.rust-lang.org/t/reqwest-http-client-fails-when-too-much-concurrency/55644) |
| 时刻截图过桌面 IPC | [玩家契约](../../crates/ylmcl-contract/src/player.rs)返回 Image(Vec<u8>)，前端把 number[] 转 Uint8Array 再建 Blob。[时刻页](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/components/InstanceMoments.tsx)同时有展示和设为背景两个消费者。用仓内 temurin-official.png 作替代输入：原始 **23,926 B**，按该返回形状序列化 **85,690 B**。 | 是格式体积，不是 IPC 实测耗时、不是 RSS。Tauri 原生二进制响应或借鉴现有 raster 资源协议即可，不必上共享内存。保留实例与时刻归属、摘要核对、限制及 CLI JSON 行为。服主图片独立盘点，不能推定同样走 JSON。[Tauri：返回二进制](https://v2.tauri.app/develop/calling-rust/) |

另有一个可见的**规则分歧**：实际调用[前端发行订阅比较器](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src/lib/workbenchFeeds.ts)，`1.0` 被拒，`01.2.3` 和 `1.0.0-01` 能参与“有新版”判断；[CLI 更新契约及其既有测试](../../crates/ylmcl-cli/src/update.rs)接受 1.0 与 1.0.0 等价、拒绝数字前导零。CLI 的这份契约不等于已上线的自动更新器。先写清自家产品版本是否保留两段兼容，再用共享测试向量或同一比较入口；**不要**把 SemVer 强加给 Minecraft 快照、Forge 构件和第三方 Mod 版本。[SemVer](https://semver.org/) · [Rust 实现](https://github.com/dtolnay/semver)

## 全模块对照与双端落点

| 组 | 现状与对照 | 下一步或保留理由 |
| --- | --- | --- |
| **K1 契约、Gateway** | Rust Serde 与 TS 视图、服主 PageContext/RPC 有人工同步部分。对照 [Tauri Specta](https://specta.dev/docs/tauri-specta) / [ts-rs](https://docs.rs/ts-rs/latest/ts_rs/)。 | **试点**一个玩家任务 DTO 和一个服主请求，不整库换桥。测试 tagged enum、null/缺省、64 位整数、错误与 Channel；生成类型不代替运行时边界。 |
| **K2 游戏规则与版本图** | [core](../../crates/ylmcl-core/src/install_plan.rs)有继承、平台规则、加载器和有序 classpath；[MultiMC 的组件补丁](https://github.com/MultiMC/Launcher/wiki/JSON-Patches)及 [Prism 版本组件](https://prismlauncher.org/wiki/help-pages/instance-version/)是独立参照。 | **保留内核，做差分样本**：原版、旧版、Forge、实例自定义分开。共享解析输出，不把玩家 Java/账号参数当服务端参数；没证据表明迁移整套 Prism 元数据服务会更快。 |
| **K3 版本目录、公共来源和浏览** | Maven 字符串切割有反例。Modrinth/CurseForge、游戏版本、封面和多来源列表另有鉴权、兼容判断、独立游标和来源失败状态。对照 [Prism 元数据生成流程](https://github.com/PrismLauncher/meta/blob/main/update.sh)。 | **先换协议解析，保留来源语义**。不要因一个镜像为空误报官方无版本；双端目录可复用解析和样本。自营元数据镜像有运维成本，不是换 XML 库的前提。 |
| **K4 实例、版本池与本地 Mod** | [目录扫描](../../crates/ylmcl-app/src/version_pools.rs)做目录排除和身份判定；[Mod 枚举](../../crates/ylmcl-app/src/mods.rs)读 JAR 元数据。SQLite 适合可重建读索引；[notify](https://github.com/notify-rs/notify)提供变更提示而非完整性证明。 | **已选增量索引**。玩家 Mod 与服主 Mod/插件从枚举事实中共用摘要和变更模型，权限与类型分开。测未变、单个替换、重新命名和监听丢事件；不要改用盲目全盘并行搜索。 |
| **K5 安装、原子发布与恢复** | [storage](../../crates/ylmcl-storage/src/install.rs)已有多文件提交、租约和恢复；Git [三方比较](https://git-scm.com/docs/git-merge-file)适合解释旧包、现状、新包的差异，不替代实际跨文件发布。 | **保留事务；补⑥**。参考 [SQLite 逐个 I/O 故障及崩溃测试](https://www.sqlite.org/testing.html)与 [TiKV fail-rs](https://github.com/tikv/fail-rs)组织故障矩阵。已有真实子进程退出测试应保留；对端验证维护/恢复，不把模拟错误叫作物理断电。 |
| **K6 安装器、原生库、导入导出** | [PackArchive](../../crates/ylmcl-orchestrator/src/zip/pack.rs)已用 zip 库，native ZIP 和基础 ZIP 导出部分仍手写；Forge 处理器有输入指纹。[Gradle 构建缓存](https://docs.gradle.org/current/userguide/build_cache.html)强调声明实际输入输出。互通上 [Prism 导出实现](https://github.com/PrismLauncher/PrismLauncher/blob/develop/launcher/modplatform/modrinth/ModrinthPackExportTask.cpp) 和 [packwiz 导出](https://github.com/packwiz/packwiz/blob/main/modrinth/export.go)不是自定义整包 ZIP。 | **两个不同目标**：本机离线副本保留；可分享配方可加 `.mrpack` 投影，不再发明公开格式。平台文件和依法可放入的 overrides 分开；保留历史包名编码、路径和总量限制。双端共同验证相同归档，不缓存未经解释的处理器副作用。 |
| **K7 下载、断点、缓存、借件与校验** | [下载引擎](../../crates/ylmcl-download/src/lib.rs)已组合 reqwest/Tokio、共享预算、断点、镜像和摘要缓存，并处理本地借件。对照 [HTTP Range 与条件请求](https://www.rfc-editor.org/rfc/rfc9110#section-14)；通用下载器不负责 YLMCL 的归属和发布。 | **保留**。先对两端测弱网续传、同源冷却、热缓存和写盘峰值。不要为“下载线程更多”换 aria2 或第二个守护进程；未识别的下载能力差异不算迁移理由。 |
| **K8 作业、进度、取消** | [任务表](../../crates/ylmcl-app/src/tasks.rs)已有终态、历史与 active subscription；Tauri Channel 负责展示，不是持久队列。历史查询仍归集排序后分页；服主建服任务有不同的控制动作。 | **有负载再优化**历史分页索引，先测真实历史量；保留按尝试编号的可恢复结果。借用 [Tauri Channel](https://v2.tauri.app/develop/calling-frontend/)而不引入消息中间件。两端分别验取消、终态与重连。 |
| **K9 Java 生命周期** | [Java 探针](../../crates/ylmcl-orchestrator/src/java_probe.rs)实际执行 JVM 并读属性、限制输出与超时；安装器 Java 有独立选择。[Prism 文档](https://prismlauncher.org/wiki/help-pages/java-settings/)及[用户与项目的自动探测讨论](https://github.com/orgs/PrismLauncher/discussions/3212)说明自动选择与手工路径是不同意图。 | **借交互和样本，不换一个“找最新 Java”的库**。对两端复测同机多 Java、玩家/服主显式路径、旧游戏及安装器要求不同。 |
| **K10 账号与凭据** | Microsoft 设备码、游戏身份链、本机凭据与 LittleSkin 各有边界。[设备授权标准](https://www.rfc-editor.org/rfc/rfc8628.html)与 [authlib-injector 上游](https://github.com/yushijinhun/authlib-injector)比“换通用登录 SDK”更好的参照。凭据外层另有[自写 Base64](../../crates/ylmcl-app/src/credentials.rs)。 | **保留登录归属；小型标准算法可收敛**到 [base64](https://docs.rs/base64/latest/base64/)，先核对既有带空白输入、输出格式和错误回执。不是凭据泄露结论；服主面板凭据不与玩家账号混用。 |
| **K11 进程、日志与诊断** | [runtime](../../crates/ylmcl-app/src/runtime.rs)区分持有子进程与历史 PID；启动准备、窗口、退出是不同事件。参考 [OpenTelemetry 的 span/trace](https://opentelemetry.io/docs/concepts/signals/traces/) 做尝试级归因。 | **采纳本地关联，不默认上云**。玩家启动与服主建服/开服共享证据字段，各自定义就绪。进程创建时间适合只读核对；不能据旧 PID 接管或停止游戏。 |
| **K12 试验、对单、世界读与基准** | [已有试验器](../../crates/ylmcl-app/src/player/experiments.rs)从独立副本验证；有日志候选，但不是自动依赖分组器。[Qendolin 的依赖感知排查](https://github.com/Qendolin/mod-bisect-tool)与 [NeoForge 支持指南](https://github.com/neoforged/NeoForge/blob/26.3.x/docs/SUPPORT.md)值得借。世界读取已用 [fastnbt](https://github.com/owengage/fastnbt)，指标读入已用 CSV 库。 | **借算法，不照搬停启方式**。先用 A+B 才失败、缺前置、嵌套 JAR、随机失败做题库。对单的本地诊断与便携配方分开，服务端要求不是由玩家多出的 Mod 倒推。保留原世界/副本隔离与真实观察。 |
| **K13 皮肤、截图及媒体** | 有自己的按需 WebGL 场景、raster 摘要协议与 IndexedDB 媒体库。对照 [skinview3d](https://github.com/bs-community/skinview3d) 和 [IndexedDB](https://developer.mozilla.org/en-US/docs/Web/API/IndexedDB_API)。时刻图却走 JSON 数组。 | **先修数据通道，不先换渲染器**。保留皮肤模型比例、跟随、空闲不绘制、上下文恢复和衣柜首开；若以后要披风等能力，再用相同画面比较 skinview3d 体积、帧时和空闲开销。 |
| **K14 玩家外壳、导航、设置和列表** | 已用 React、Zustand、原生 dialog 和部分 TanStack Virtual；上轮实测工作区懒加载失败会白屏、账号冷开出现两个模态、300 个原生版本行全挂载。[React lazy](https://react.dev/reference/react/lazy) · [TanStack Virtual](https://tanstack.com/virtual/latest/docs/introduction)。 | **复用已装的机制，不再添整套 UI 框架**。首页、实例、资源、Java、运行和设置保留导航；骨架只占内容，不重挂窗口。服主独立 React/旧 JS 同验失效边界、选区与滚动；音乐、背景、便签与设置迁移没有已证实的换库收益。 |
| **K15 桌面壳、IPC 与签名装载** | [宿主](https://github.com/swild1027/YLMCL/blob/0266786db7c78f15017b9932c882bb59e9a469e3/frontend/src-tauri/src/lib.rs)使用 Tauri、WebView2；签名包使用 Ed25519 和逐文件哈希，管理器有命名管道与对端检查。参考 [Windows Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects)、[Tauri 二进制 IPC](https://v2.tauri.app/develop/calling-rust/)。 | **保留进程与信任边界**。有二进制收益先改载荷，不替换成通用 HTTP 本地服务；Windows 窗口销毁/重建、已签旧包和新包分别验。联网自动更新与本地离线插件安装不是一个授权动作。 |
| **K16 CLI 与产品版本** | CLI 有多组手写参数解析、usage、JSON 输出和专门退出码；前端与 CLI 产品版本规则有上文差异。对照 [clap](https://github.com/clap-rs/clap) 与[社区参数解析器对比](https://github.com/rosetta-rs/argparse-rosetta-rs)。 | **优先统一发行版本合同，再试一个 CLI 子命令**。clap 的收益是帮助与定义不漂移、补全和少维护，不是 Rust 后端一定变快。保留 stdout/stderr、脚本退出码与 JSON 终态；服主管理器两命令入口不必强行上 clap。 |
| **K17 建服与扩展维护** | [创建任务](../../crates/ylmcl-server-suite/src/build_task.rs)、服主扩展草稿/发布与玩家 Mod 安装职责不同。对照 [Paper 官方操作与故障流程](https://docs.papermc.io/paper/basic-troubleshooting/)和 packwiz 的 client/server 元数据。 | **共用来源、文件身份、下载与差异，不共用写权限**。外部项目能列出插件不能证明热替换可用；分别验建新服、草案取消、版本兼容、维护窗口和重开实际结果。 |
| **K18 服主运行、日志、诊断、配置与交班** | [性能观察](../../crates/ylmcl-server-suite/src/performance.rs)从已识别的 TPS 输出取样，不是采样分析器。[Paper 推荐 spark](https://docs.papermc.io/paper/profiling/)；[xterm.js](https://xtermjs.org/)是终端模拟器，不等于稳定的日志阅读器。YAML 编辑已用[文档节点与 range](https://eemeli.org/yaml/)，properties 另有读写语义。 | **TPS 告警保留，想回答“哪段最慢”时按需接 spark**，不要默认采集/上传。读日志先保护选区、代次和延迟；配置编辑保留注释、换行与未知字段，用 [Java Properties](https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/util/Properties.html)做差分。交班记录不是通用日志索引。 |
| **K19 备份、在线回退点、权限与游戏适配器** | [回退点](../../crates/ylmcl-server-suite/src/worldpoints.rs)已经用 rustic_core；[restic 设计](https://github.com/restic/restic/blob/master/doc/design.rst)及 [rustic](https://github.com/rustic-rs/rustic)是存储比较对象，不负责取得同一 tick 的世界状态。[权限桥](../../server-permissions/PermissionReader.java)使用服务端权限能力，[LuckPerms API](https://luckperms.net/wiki/Developer-API-Usage)是权威来源。 | **不再造备份引擎或权限解析器**。继续独立验证在线捕获、停止副本复原、Forge/JVM 适配、世界/插件上下文和缺失能力。不能以文件去重率证明世界一致，也不能以玩家清单判断服务器授权。 |
| **K20 远程面板** | 连接池有实证差距。当前分别实现 Pterodactyl/MCSManager 状态、动作、备份；[Pterodactyl Client API](https://docs.pterodactyl.io/v1/api/client-server/get-console-details)和 [MCSManager](https://github.com/MCSManager/MCSManager)是对照，不是同一协议。 | **先复用 Client，再谈 WebSocket**。只在真实面板支持且确有实时控制台需求时试事件流；断线重取状态，不盲目重放电源或备份命令。玩家网络层同步核对复用，不把用户面板密钥放在通用客户端默认头中。 |
| **K21 测试、工程工具、CI 与交付** | 有 Playwright、真实 Windows 窗口、Rust 事务/下载/夹具测试、打包和工件指纹。[默认 CI](../../.github/workflows/check.yml)跑前端测试构建和 Tauri 测试，但没有调用独立 browser scope。[Playwright CI](https://playwright.dev/docs/ci-intro) / [失败 trace](https://playwright.dev/docs/trace-viewer)可直接参考。 | **价值比换测试框架更确定**：先给 PR 加能覆盖玩家冷开和服主列表刷新的浏览器检查，失败产出 trace；手动真窗与签名包联验仍保留。cargo-nextest 只按兼容性/实际耗时试点，不能拿重试掩盖抖动。PGO 按双端留出负载做 A/B。[Tauri Updater](https://v2.tauri.app/plugin/updater/)只作为未来正式分发参照，不动现有信任链。 |

**关于⑤的具体取舍：** Prism 社区确有“只想分享清单、不想发一个重型实例”的[原始讨论](https://github.com/PrismLauncher/PrismLauncher/issues/4896)；[packwiz](https://packwiz.infra.link/tutorials/hosting/modrinth/)和 [Modrinth 格式规范](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack)已区分来源文件、覆盖物及客户端/服务端条件。YLMCL 已能读 mrpack，本地导出则是基础 ZIP。互通部分应尽量用行业格式，自家失败证据、世界试验和服务端必需项留为额外诊断信息，不逼其他启动器理解 YLMCL 私有字段。

## 文件范围索引

下列按功能组列出实际纳入文件；同一文件只记一个主组，跨端消费者见上表。口径为 Git 跟踪及未忽略的本地新增文件：各 crate 的 src/tests/benches/examples、frontend 的 src/src-tauri/src/tests/scripts、三套 server 入口、scripts 和 CI 工作流内的 rs、js/mjs、ts/tsx、css、html、java、py、ps1、cs、yaml/yml；另含前端 index.html、Vite 配置、Tauri build.rs 与图标生成器。构建产物、依赖目录和历史资料不入表。每个文件名都映射到一组对照；没有单列反例的文件只作模块级判定。


<details><summary>K1 · 运行时契约与 Rust/TS 接口（28 个文件）</summary>

- `crates/ylmcl-contract/src/`：`acquisition.rs`、`appearance.rs`、`checklist.rs`、`commands.rs`、`instances.rs`、`java.rs`、`lib.rs`、`mods.rs`、`player.rs`、`server_creation.rs`、`settings.rs`、`tasks.rs`、`versions.rs`。
- `frontend/src/lib/`：`acquisition.ts`、`gateway.ts`、`nativeAccountsGateway.ts`、`nativeAcquisitionGateway.ts`、`nativeAppearanceGateway.ts`、`nativeCatalogGateway.ts`、`nativeInstancesGateway.ts`、`nativeJavaGateway.ts`、`nativeLocalModsGateway.ts`、`nativeResourceGateway.ts`、`nativeVersionsGateway.ts`、`runtimeGateway.ts`、`tauriGateway.ts`、`types.ts`。
- `frontend/src/suite/`：`contract.ts`。

</details>

<details><summary>K2 · 版本继承、加载器、classpath、参数、隔离（12 个文件）</summary>

- `crates/ylmcl-app/src/`：`launch_settings.rs`、`version_service.rs`、`version_settings.rs`。
- `crates/ylmcl-core/src/`：`arguments.rs`、`context.rs`、`error.rs`、`install_plan.rs`、`isolation.rs`、`launch.rs`、`lib.rs`、`libraries.rs`、`values.rs`。

</details>

<details><summary>K3 · 游戏/加载器目录、镜像与社区资源（18 个文件）</summary>

- `crates/ylmcl-app/src/`：`catalog.rs`、`curseforge.rs`、`metadata.rs`、`resource_names.rs`、`resource_source.rs`、`source.rs`。
- `crates/ylmcl-app/src/curseforge/`：`pack.rs`。
- `frontend/src/components/`：`ResourceItem.tsx`。
- `frontend/src/lib/`：`resourcePresentation.ts`、`useCatalogFeed.ts`。
- `frontend/src/pages/`：`NativeGameCatalog.tsx`、`NativeResourceSearch.tsx`、`ResourceDetail.tsx`、`ResourceDownloadDialog.tsx`、`ResourceProjectSummary.tsx`、`ResourceResults.tsx`、`ResourceTools.tsx`、`Resources.tsx`。

</details>

<details><summary>K4 · 实例发现、Mod 清单和增量索引（11 个文件）</summary>

- `crates/ylmcl-app/src/`：`instance_service.rs`、`instances.rs`、`mods.rs`、`version_pools.rs`。
- `frontend/src/components/`：`NativeInstanceEditor.tsx`、`NativeVersionMods.tsx`、`NativeVersionOverrides.tsx`、`VersionPoolPicker.tsx`。
- `frontend/src/lib/`：`nativeInstanceStore.ts`、`useNativeVersionScan.ts`。
- `frontend/src/pages/`：`NativeVersionLibrary.tsx`。

</details>

<details><summary>K5 · 安装事务、文件归属与崩溃恢复（18 个文件）</summary>

- `crates/ylmcl-app/src/`：`install.rs`、`install_request.rs`、`resource_install.rs`。
- `crates/ylmcl-orchestrator/src/`：`lib.rs`、`lock.rs`、`revision.rs`。
- `crates/ylmcl-storage/src/`：`atomic.rs`、`error.rs`、`install.rs`、`install_crash_tests.rs`、`json.rs`、`lease.rs`、`lib.rs`、`revision.rs`。
- `frontend/src/components/`：`FileReceipt.tsx`、`MaterialOrigin.tsx`、`PackRepair.tsx`、`PackUpdate.tsx`。

</details>

<details><summary>K6 · 安装器处理、原生库、ZIP 与包导入导出（23 个文件）</summary>

- `crates/ylmcl-app/src/`：`export.rs`、`installer.rs`、`installer_fingerprint.rs`、`modpack.rs`。
- `crates/ylmcl-app/src/modpack/`：`atlauncher.rs`、`client.rs`、`ftb.rs`、`hmcl.rs`、`packwiz.rs`、`prism.rs`、`reserve.rs`、`solder.rs`。
- `crates/ylmcl-core/src/`：`modrinth.rs`。
- `crates/ylmcl-orchestrator/src/`：`installer.rs`、`installer_java.rs`、`installer_package.rs`、`installer_run.rs`、`natives.rs`、`zip.rs`。
- `crates/ylmcl-orchestrator/src/zip/`：`pack.rs`。
- `frontend/src/components/`：`NativeVersionExport.tsx`、`PackDownloadEstimate.tsx`。
- `frontend/src/lib/`：`nativeModpackDrop.ts`。

</details>

<details><summary>K7 · HTTP 传输、校验、并发、缓存和借件（27 个文件）</summary>

- `crates/ylmcl-app/src/`：`url_download.rs`。
- `crates/ylmcl-app/src/player/`：`cost.rs`。
- `crates/ylmcl-core/src/`：`material_map.rs`。
- `crates/ylmcl-download/examples/`：`mojang_smoke.rs`。
- `crates/ylmcl-download/src/`：`adaptive.rs`、`admission.rs`、`asset_writer.rs`、`cache.rs`、`error.rs`、`gc.rs`、`health.rs`、`lib.rs`、`link.rs`、`lock.rs`、`manager.rs`、`materials.rs`、`mirror.rs`、`rate.rs`。
- `crates/ylmcl-download/src/materials/`：`zip_spans.rs`。
- `crates/ylmcl-download/tests/`：`download.rs`、`io_audit.rs`、`materials.rs`、`pause_resume.rs`。
- `crates/ylmcl-download/tests/common/`：`mod.rs`。
- `crates/ylmcl-orchestrator/src/`：`prefetch.rs`。
- `crates/ylmcl-storage/src/`：`checksum.rs`、`file_hash.rs`。

</details>

<details><summary>K8 · 任务状态、进度、队列和取消（16 个文件）</summary>

- `crates/ylmcl-app/src/`：`install_events.rs`、`job.rs`、`tasks.rs`。
- `frontend/src-tauri/src/`：`downloads.rs`、`service.rs`、`subscriptions.rs`。
- `frontend/src/components/`：`DownloadLinkDialog.tsx`、`NativeConnection.tsx`、`NativeDownloadActivity.tsx`、`TaskResultActions.tsx`。
- `frontend/src/lib/`：`launchProgress.ts`、`nativeDownloadTasks.ts`、`nativeTransferActivity.ts`、`statusRefresh.ts`。
- `frontend/src/pages/`：`DownloadCenter.tsx`、`Downloads.tsx`。

</details>

<details><summary>K9 · Java 探测、安装和选用（12 个文件）</summary>

- `crates/ylmcl-app/src/`：`java.rs`、`java_catalog.rs`、`java_install.rs`、`java_probe.rs`、`java_process.rs`、`java_remove.rs`、`java_settings.rs`、`java_tests.rs`、`java_windows.rs`。
- `frontend/src-tauri/src/`：`java.rs`。
- `frontend/src/components/`：`JavaPathField.tsx`。
- `frontend/src/pages/`：`NativeJava.tsx`。

</details>

<details><summary>K10 · 账号、认证和凭据（13 个文件）</summary>

- `crates/ylmcl-app/src/`：`accounts.rs`、`auth.rs`、`auth_service.rs`、`credentials.rs`、`littleskin.rs`。
- `crates/ylmcl-storage/src/`：`user_secret.rs`。
- `frontend/src-tauri/src/`：`accounts.rs`。
- `frontend/src/components/`：`AccountDialog.tsx`、`NativeAccountControls.tsx`、`NativeAccountDialog.tsx`。
- `frontend/src/lib/`：`authAttemptObserver.ts`、`authStartController.ts`、`nativeAccountStore.ts`。

</details>

<details><summary>K11 · 启动会话、日志和故障证据（13 个文件）</summary>

- `crates/ylmcl-app/src/`：`launch.rs`、`launch_attempt.rs`、`runtime.rs`、`session_log.rs`。
- `frontend/src-tauri/src/`：`launch_entry.rs`。
- `frontend/src/components/`：`LaunchDialog.tsx`、`LaunchProgressPanel.tsx`、`LaunchRecord.tsx`、`NativeRuntime.tsx`、`WorkbenchRuntime.tsx`。
- `frontend/src/lib/`：`launchHints.ts`、`playerJourney.ts`。
- `frontend/src/pages/`：`Runtime.tsx`。

</details>

<details><summary>K12 · 对单、独立试验、世界与个人基准（9 个文件）</summary>

- `crates/ylmcl-app/src/`：`checklist.rs`。
- `crates/ylmcl-app/src/player/`：`experiments.rs`、`metrics.rs`、`mod.rs`、`worlds.rs`。
- `crates/ylmcl-core/src/`：`world.rs`。
- `frontend/src-tauri/src/`：`checklist.rs`、`player.rs`。
- `frontend/src/components/`：`PlayChecklist.tsx`。

</details>

<details><summary>K13 · 截图、外观、皮肤、图像协议、素材（27 个文件）</summary>

- `crates/ylmcl-app/src/`：`appearance.rs`、`raster.rs`。
- `crates/ylmcl-app/src/player/`：`records.rs`。
- `frontend/src-tauri/src/`：`appearance.rs`。
- `frontend/src/components/`：`AppearanceSettings.tsx`、`InstanceMoments.tsx`、`NativePlayer.tsx`、`NativePlayerPreview.tsx`、`Personalization.tsx`、`PlayerModel.tsx`、`PlayerPreviewDialog.tsx`、`SkinAvatar.tsx`、`SkinChangePanel.tsx`、`Terrain.tsx`、`VersionArtwork.tsx`。
- `frontend/src/lib/`：`mediaLibrary.ts`、`nativeAppearanceStore.ts`、`skinNavigation.ts`、`skins.ts`。
- `frontend/src/lib/vanilla26/`：`followPointer.ts`、`font.ts`、`geometry.ts`、`gl.ts`、`inventory.ts`、`math.ts`、`profile.ts`、`scene.ts`。

</details>

<details><summary>K14 · 玩家外壳、设置、浏览和通用 UI（87 个文件）</summary>

- `crates/ylmcl-app/src/`：`bookmarks.rs`、`lib.rs`。
- `frontend/`：`index.html`。
- `frontend/src/`：`App.tsx`、`PlayerWorkspace.tsx`、`env.d.ts`、`launcher-theme.css`、`main.tsx`、`styles.css`、`window.ts`。
- `frontend/src/components/`：`BiomePicker.tsx`、`CreateDialog.tsx`、`Dialog.tsx`、`ErrorBoundary.tsx`、`ExtensionDrawer.tsx`、`FixedMemoryField.tsx`、`GameDefaultsPage.tsx`、`HomeLandscape.tsx`、`InstanceDialog.tsx`、`LaunchPreferenceFields.tsx`、`LaunchWorkspace.tsx`、`NativeAcquireForm.tsx`、`NativeCreateDialog.tsx`、`NativeLocalDeleteDialog.tsx`、`NativeUnavailable.tsx`、`NativeWorkspace.tsx`、`NumericSlider.tsx`、`PathField.tsx`、`PlayerNote.tsx`、`PolicyGroup.tsx`、`QuickNavigate.tsx`、`Reveal.tsx`、`RowActions.tsx`、`SceneFraming.tsx`、`ServerConsoleHost.tsx`、`VersionFacts.tsx`、`VirtualGrid.tsx`、`VirtualList.tsx`、`WorkbenchGroup.tsx`、`WorkbenchMaintenance.tsx`、`WorkspaceNav.tsx`、`account-native.css`、`action-hints.css`、`client-controls.css`、`extension-drawer.css`、`instance-policies.css`、`launch-preferences.css`、`launch-workspace.css`、`mod-workshop.css`、`player-journey.css`、`player-model.css`、`row-actions.css`、`server-console-host.css`、`skin-preview.css`、`version-artwork.css`、`workbench.css`、`workspace-nav.css`。
- `frontend/src/lib/`：`actionHints.ts`、`coverImages.ts`、`data.ts`、`downloadCenter.ts`、`downloadStages.ts`、`eventTail.ts`、`instanceDisplay.ts`、`jobEventText.ts`、`launchDefaults.ts`、`launchWindowPreference.ts`、`launcherAppearance.ts`、`personalWorkspace.ts`、`preferenceTransfer.ts`、`startupProbe.ts`、`store.ts`、`useExtensions.ts`、`workbenchFeeds.ts`。
- `frontend/src/pages/`：`AcquisitionSample.tsx`、`Home.tsx`、`Instances.tsx`、`NativeInstances.tsx`、`NativeMaintenance.tsx`、`NativeSettings.tsx`、`Settings.tsx`、`Tools.tsx`、`download-center.css`、`local-versions.css`、`native-product.css`、`secondary.css`、`tools.css`。

</details>

<details><summary>K15 · 桌面宿主、模式、资源入口、套件信任与进程间通信（18 个文件）</summary>

- `crates/ylmcl-server-suite/src/`：`transport.rs`。
- `crates/ylmcl-suite-ipc/src/`：`creation.rs`、`lib.rs`。
- `frontend/src-tauri/`：`build.rs`。
- `frontend/src-tauri/src/`：`host_compatibility.rs`、`instances.rs`、`lib.rs`、`local_mods.rs`、`main.rs`、`pack_repair.rs`、`startup.rs`、`suite.rs`、`suite_creation.rs`、`suite_install.rs`、`suite_resources.rs`、`versions.rs`、`window_memory.rs`、`workbench.rs`。

</details>

<details><summary>K16 · CLI、更新契约和机器可读输出（19 个文件）</summary>

- `crates/ylmcl-cli/src/`：`catalog.rs`、`config.rs`、`create_install.rs`、`instance.rs`、`java.rs`、`lib.rs`、`main.rs`、`mods.rs`、`resources.rs`、`tasks.rs`、`update.rs`、`version.rs`、`versions.rs`。
- `crates/ylmcl-cli/tests/`：`catalog_cli.rs`、`cli_args.rs`、`create_install_cli.rs`、`instance_cli.rs`、`resources_cli.rs`、`terminal_line.rs`。

</details>

<details><summary>K17 · 建服、服务器登记、版本安装与扩展维护（26 个文件）</summary>

- `crates/ylmcl-app/src/`：`server_creation.rs`。
- `crates/ylmcl-server-suite/src/`：`build_task.rs`、`creation.rs`、`extension_inventory.rs`、`inspect.rs`、`inventory.rs`、`main.rs`、`maintenance.rs`、`mod_draft.rs`、`modpacks.rs`、`plugins.rs`、`registry.rs`、`service.rs`。
- `frontend/src/suite/`：`CreationTasks.tsx`、`InstalledExtensions.tsx`。
- `frontend/src/suite/catalog/`：`DownloadCenter.tsx`、`DownloadShelf.tsx`、`FeedEnd.tsx`、`ProjectResults.tsx`、`ReleaseFiles.tsx`、`TransferProgress.tsx`、`scrollRoom.ts`、`shared.tsx`。
- `server-suite-ui/`：`catalog.css`、`maintenance-page.js`、`react-pages.css`。

</details>

<details><summary>K18 · 服主 JVM、性能、日志、交班与控制台 UI（23 个文件）</summary>

- `crates/ylmcl-server-suite/src/`：`duty.rs`、`jvm.rs`、`notebook.rs`、`performance.rs`、`player_checks.rs`、`preferences.rs`、`properties.rs`、`runtime.rs`。
- `frontend/src/suite/`：`Startup.tsx`、`entry.tsx`、`jvmArguments.ts`。
- `server-suite-ui/`：`config-editor.js`、`console.css`、`console.js`、`dashboard.js`、`duty.css`、`duty.js`、`index.html`、`panels.js`、`terminal.js`、`virtual-list.js`、`workspace.css`、`workspace.js`。

</details>

<details><summary>K19 · 备份、在线取点、回滚和游戏侧适配器（24 个文件）</summary>

- `crates/ylmcl-server-suite/src/`：`backup.rs`、`rollback.rs`、`snapshot_files.rs`、`worldpoints.rs`。
- `crates/ylmcl-server-suite/src/worldpoints/`：`activity.rs`、`assets.rs`、`forge_preview.rs`、`online.rs`。
- `frontend/src/suite/`：`PointConfirmation.tsx`、`WorldPoints.tsx`、`pointPresentation.ts`。
- `server-adapters/forge-1.20.1/`：`FrozenWorld.java`、`WorldCapture.java`、`build.py`、`preview.mjs`。
- `server-adapters/jvm/`：`Agent.java`、`AssetCapture.java`、`Bindings.java`、`FrozenView.java`、`build.py`。
- `server-permissions/`：`PermissionReader.java`、`plugin.yml`。
- `server-suite-ui/`：`backup-timeline.js`、`worldpoints.js`。

</details>

<details><summary>K20 · 远程面板：Pterodactyl 与 MCSManager（3 个文件）</summary>

- `crates/ylmcl-server-suite/src/`：`panel.rs`。
- `crates/ylmcl-server-suite/src/panel/`：`backups.rs`、`pterodactyl.rs`。

</details>

<details><summary>K21 · 工程验证、构建、打包与分发（141 个文件）</summary>

- `.github/workflows/`：`check.yml`。
- `crates/ylmcl-app/tests/`：`app_service.rs`、`auth_flow.rs`、`catalog_source.rs`、`create_install_durability.rs`、`local_version_target.rs`、`play_checklist.rs`、`player_backend.rs`、`resource_install.rs`、`resource_source.rs`、`transfer_control.rs`、`url_download.rs`。
- `crates/ylmcl-core/tests/`：`classpath.rs`、`install_plan_parity.rs`、`instance_document.rs`、`launch_plan.rs`、`m3_samples.rs`、`m4_samples.rs`。
- `crates/ylmcl-orchestrator/tests/`：`install_orchestrator.rs`、`installer_profile.rs`。
- `crates/ylmcl-storage/tests/`：`atomic_file.rs`、`commit_receipt.rs`、`install_transaction.rs`、`json_transaction.rs`、`lease_process.rs`。
- `frontend/`：`vite.config.ts`。
- `frontend/scripts/`：`cache-native-deps.py`、`candidate-fingerprint.mjs`、`extract-vanilla26.py`、`measure-native.mjs`、`native-metrics.mjs`、`record-native-cpu.ps1`。
- `frontend/src-tauri/icons/`：`generate.mjs`。
- `frontend/src-tauri/tests/`：`account_verification.rs`。
- `frontend/tests/`：`acquisition.browser.mjs`、`acquisition.test.ts`、`authAttemptObserver.test.ts`、`authStartController.test.ts`、`browser.mjs`、`browserSetup.test.ts`、`desktopGateway.test.ts`、`downloadCenter.test.ts`、`gateway.test.ts`、`instanceDisplay.test.ts`、`inventory.test.ts`、`jobEventText.test.ts`、`native-acquisition.browser.mjs`、`native-catalog-error.browser.mjs`、`native-catalog.browser.mjs`、`native-create.browser.mjs`、`native-extensions.browser.mjs`、`native-java.browser.mjs`、`native-operator-catalog.browser.mjs`、`native-pointer.browser.mjs`、`native-resource.browser.mjs`、`native-resource.test.ts`、`native-versions.browser.mjs`、`native-workspace-mode.browser.mjs`、`nativeAccountStore.test.ts`、`nativeAccountsGateway.test.ts`、`nativeAppearanceStore.test.ts`、`nativeCatalogGateway.test.ts`、`nativeDownloadTasks.test.ts`、`nativeInstanceStore.test.ts`、`nativeInstancesGateway.test.ts`、`nativeMetrics.test.ts`、`nativeModpackDrop.test.ts`、`nativeRuntimeAccounts.test.ts`、`nativeTransport.test.ts`、`player-follow.browser.mjs`、`playerJourney.test.ts`、`react-compiler-performance.mjs`、`skins.test.ts`、`statusRefresh.test.ts`、`subscription.test.ts`、`vanilla26.html`、`vanilla26.test.ts`、`verifyLaunchDefaults.mjs`、`verifyModJourney.mjs`、`verifyWorkbench.mjs`、`virtualizers.html`、`window.test.ts`、`workbench.test.ts`。
- `scripts/`：`brief.mjs`、`brief.test.mjs`、`build-permission-bridge.mjs`、`check-context.mjs`、`check-context.test.mjs`、`check.mjs`、`check.test.mjs`、`game-window-reclaim.mjs`、`git-doctor.mjs`、`git-doctor.test.mjs`、`pack-server-suite.mjs`、`player-journeys-live.mjs`、`repair-journey-window.mjs`、`server-asset-parts-window.mjs`、`server-catalog-navigation.mjs`、`server-config-backup-window.mjs`、`server-creation-task-window.mjs`、`server-duty-window.mjs`、`server-extension-download-window.mjs`、`server-extension-manager-window.mjs`、`server-online-points-window.mjs`、`server-panel-window.mjs`、`server-suite-assets.mjs`、`server-suite-smoke.mjs`、`server-suite-window-smoke.mjs`、`server-terminal-window.mjs`、`server-worldpoints-probe.mjs`、`stage-native.ps1`、`stage-native.test.ps1`、`startup-defaults-window.mjs`、`windows-integrity.cs`、`windows-repository-size.ps1`、`workbench-window.mjs`、`workspace-hygiene.mjs`、`workspace-hygiene.test.mjs`。
- `scripts/download-engine/`：`build-cross-review-validation.ps1`、`cache-read-audit.rs`、`compare-engine-acceptance.mjs`、`compare-install-throughput.mjs`、`cross-review-queue-probe.rs`、`cross-review-validation.rs`、`full-refactor-ab.rs`、`install-throughput-audit.rs`、`native-task-smoke.mjs`、`run-cache-read-audit.ps1`、`run-cross-review-validation.ps1`、`run-install-throughput-audit.ps1`。
- `scripts/hot-backup-lab/`：`AssetProbe.java`、`HotProbe.java`、`compare.mjs`、`fabric.mjs`、`forge.mjs`、`mod-assets.mjs`、`plugin.yml`、`portable.mjs`、`stop-server.mjs`、`vss-client.mjs`、`vss-probe.ps1`。

</details>
