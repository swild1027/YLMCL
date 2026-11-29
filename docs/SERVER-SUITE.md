# 服务端套件设计边界

当前工程范围与开工次序见[服务端套件总工程计划书](SERVER-ROADMAP.md)。2026-11-23 的[服主控制台实施计划](SERVER-SUITE-PLAN.md)和下述 11 月 19 日记录，提供分发、进程和世界数据边界的历史依据。

## 2026-11-19 契约审查与交付建议

建议服务端套件同仓开发、单独构建、独立运行和按需分发。第一版客户端可以直接交付。第一版套件可独立启动，先跑通一个 vanilla 实例的安装、启停、停服备份和恢复，再用这个真实消费者验证启动器的可选入口。未安装套件的客户端应保持原有依赖图、包内容与启动行为。下文第 17 轮的能力盘点、阶段编号和接口草案属于历史基线。以下为本轮建议，尚无服务端可执行产物。

| 方案 | 对玩家和开发的影响 |
| --- | --- |
| 首版随客户端内置 | 入口最早可用，所有玩家承担服务端分发成本，发版需要同时验证两套进程生命周期。 |
| 独立套件先交付，客户端稍后按需接入 | 客户端可以先发，服主能独立使用套件。两端仅在发现、打开、握手和展示状态上耦合。 |
| 永久独立的第二个产品 | 适合面向专职服主单独维护。若玩家需要从当前实例开服，仍要解决实例选择、启动入口和数据归属。 |

**实现前需要修订的契约**

1. **发布与验签。** 第 6 节把完整包的哈希放在包内清单，写入摘要或签名本身就会改变包字节。改为包外签名的发布描述，绑定套件 ID、版本、平台、协议范围和最终包的字节数及 SHA-256。包内文件清单只列有效载荷。宿主先验证发布描述与整个包，再校验展开内容，最后切换当前版本指针。验收包括替换描述、篡改内容、平台不符和切换指针前中断。
2. **进程归属。** 客户端连接断开表示一次 UI 会话结束。管理进程拥有服务器 JVM、日志与备份任务；重开 UI 后以身份校验重新握手、读取当前状态。管理进程本身崩溃才进入其崩溃恢复流程。协议需要规定命令 ID、任务 ID、可重试与重复提交语义，验收要分别覆盖关 UI、重连和管理进程异常退出。
3. **世界数据。** 安装、启动、备份和恢复必须遵循同一实例的写入互斥。停服后保持排他访问，直至备份提交或恢复结束，避免另一个入口在复制途中开服。恢复的两次改名之间需要持久化阶段和重开对账；保留原世界直至新世界验证成功。首版以停服备份和中断恢复演练作为验收。

**当前可复用的部分。** [存储哈希](../crates/ylmcl-storage/src/file_hash.rs)和[下载回归](../crates/ylmcl-download/tests/download.rs)已有流式 SHA-256 及断点续传后的校验。[Java 应用服务](../crates/ylmcl-app/src/java.rs)已提供运行时发现；套件实现时再提取双方需要的发现与版本选择逻辑。客户端安装计划和事务收据仍有自己的语义。[更新清单解析](../crates/ylmcl-cli/src/update.rs)读取签名字段，扩展分发仍需实现真正的签名验证和信任密钥管理。

## 第 17 轮设计基线

状态：第 17 轮设计文档（只读产出，未改代码）。基线 HEAD `f7af8f4`（第 16 轮 `6f02969`）。
依据：`docs/ROADMAP.md:14-58`、`docs/archive/REVIEW-2026-10-29.md`、`docs/DEVELOPMENT.md`、`docs/archive/ENGINEERING.md` 与各 crate 源码。下文行号、依赖缺口及实施顺序均对应上述设计基线。现行优先级见[产品路线](ROADMAP.md)。

一句话结论：服务端套件是**可选扩展**；主程序只做扩展宿主与受控桥接；服务端拥有独立安装计划、运行状态与备份策略；首版只做停服备份，在线备份后置；SHA-256 与真实验签必须在扩展通道先补齐。

## 1. 主程序只是薄扩展宿主

**决定**
- 主程序（Tauri 壳 + 其背后的应用服务）只实现：扩展发现、清单/签名/兼容校验、原子安装与升级恢复、禁用/卸载、启动管理进程、受控命令桥接、事件转发。
- 服务端 UI 资产随套件分发，宿主不内置服务端页面；未安装或未启用套件时，不显示入口、不启动进程、不调度备份、不扫描磁盘。
- 本轮不新建 crate：实现阶段先在 `ylmcl-contract` 扩协议 DTO、在应用服务层做生命周期（`docs/ROADMAP.md:43` 后续一），接口稳定后再决定是否独立 crate。

**理由**
- `docs/ROADMAP.md:29-30` 已定：主程序只有薄扩展宿主，服务端业务由可选 Rust 管理进程拥有、界面资产随套件分发。
- 客户端默认包不得携带服务端执行文件/Java/依赖（`docs/ROADMAP.md:18`）；宿主内联服务端页面会让默认包体积与攻击面回归。
- 套件独立升级，避免把套件节奏绑到主程序版本。

**未决项**
- 宿主进程最终形态：当前成功 outcome 的序列化仍在 CLI（`crates/ylmcl-cli/src/lib.rs:257-284`），需先按后续一迁入应用服务，再决定 Tauri 直连还是 CLI 旁路。
- 扩展 UI 打开方式：同窗口内嵌还是独立 WebView 窗口。
- 扩展能力授权首版范围：文件/进程/网络是“套件声明 + 宿主白名单”还是逐次询问。

## 2. 首个扩展只做官方服务端套件（vanilla/Paper）

**决定**
- 扩展 id 固定为 `ylmcl.server-suite`，`kind = "server-suite"`；来源仅官方 HTTPS 发布域名；bundle 同时含管理进程二进制、服务端 UI、vanilla/Paper 适配器。
- 支持矩阵首版：vanilla（Mojang `downloads.server`，只有 sha1+size）、Paper（Paper 构建 API，jar 带 sha256）。其余类型只进列表并标“未实现”，不给可点击的安装按钮。
- 不开放第三方上传、不加载任意动态代码、不允许套件自带任意 shell 命令执行。

**理由**
- `docs/archive/2026-11-15-workspace/candidate/docs/ROADMAP.md:33`：首个扩展限定官方套件，不提前建设任意第三方代码平台。
- 第三方平台需要审核、沙箱、撤回、计费与法务边界，收益与风险不成比例。
- vanilla+Paper 覆盖绝大多数开服需求；模组服务端（Fabric/Forge/NeoForge）放到后续阶段。

**未决项**
- 套件版本号独立 semver 还是跟主程序同版本（推荐独立 + 兼容区间，见第 6 节）。
- 套件更新是否复用主程序更新清单（当前 `update.json` 未接线，`crates/ylmcl-cli/src/update.rs:17-26`）。

## 3. 同仓复用下载、存储与适用的解析源码

**决定**：能力级复用见文末“复用清单”表。直接复用的关键点：
- 下载：`crates/ylmcl-download/src/manager.rs:101-109,202-270`（多源、重试/退避、断点续传、host 冷却、最终哈希门禁）与 `crates/ylmcl-download/src/mirror.rs:11-19,56-109`（镜像模式与映射）。
- 原子替换：`crates/ylmcl-storage/src/atomic.rs:17,133,202`。
- 原子写 JSON：`crates/ylmcl-storage/src/json.rs:24,73,97`（扩展 `current.json`、备份索引）。
- 安装事务/恢复/锁：`crates/ylmcl-storage/src/install.rs:129,140,177` 与 `crates/ylmcl-orchestrator/src/lock.rs:9-15`（只用于“文件集合发布”，不用于世界备份）。
- ZIP 安全解压：`crates/ylmcl-orchestrator/src/zip.rs:13`（拒绝路径逃逸、限制解压炸弹）。
- 版本 JSON 继承/规则合并：`crates/ylmcl-core/src/install_plan.rs:833-862`（服务端只用 `downloads.server`/`javaVersion` 子集，见第 4 节）。

**理由**：同仓共享源码是既定方向（`docs/ROADMAP.md:31`），避免第二套下载器/原子写导致校验、重试、锁行为分叉；但源码复用不承诺两个二进制的零重复体积。

**未决项**：复用方式（crate 依赖 vs 复制源码）；若服务端计划放 `ylmcl-core`，core 必须保持“不联网、不落盘安装”的职责边界（`docs/DEVELOPMENT.md` 的工程边界）。

## 4. 服务端拥有独立安装计划、运行状态与备份策略

**决定**
- 新增 `ServerInstallPlan`（建议 `ylmcl-core` 新模块，如 `server_plan.rs`），至少字段：
  - `identity`：`id`、`server_type`(vanilla|paper)、`mc_version`、`build`（Paper build 号）；
  - `java`：`major`（来源 `crates/ylmcl-core/src/values.rs:58` 的 `javaVersion.major`）；
  - `layout`：`server_dir`、`eula_file`、`properties_file`、`logs_dir`、`backups_dir`、`cache_dir`；
  - `server_jar`：`PlannedFile`（新 `FileRole::ServerJar`，带 `ChecksumRef`，允许 Sha1 或 Sha256）；
  - `plugins`：`Vec<PlannedFile>`（Paper，首版可为空）；
  - `config`：`server.properties` 模板与“已存在则不覆盖”标记；`eula.txt` 在用户显式确认后生成；
  - `world`：从 properties 读 `level-name`（默认 `world`），记录世界目录集合；
  - `runtime`：内存参数模板、`--nogui`、端口、期望退出码；`warnings`。
- 不复用客户端 `InstallPlan`（`crates/ylmcl-core/src/install_plan.rs:205-219`）。它是客户端形状：`client/libraries/natives/asset_index/assets/logging/classpath/jvm_args/game_args`；`PlanIdentity` 要 `main_class/jar_id/assets_index/loader`（`:156-164`），`PlanLayout` 要 `libraries_dir/assets_dir/cache_dir/natives_dir`（`:172-180`），规划器 `build_plan`（`:1085-1200`）与 `parse_client`（`:1421-1436`，只读 `downloads.client`）都按客户端构造。资产/库/natives 不能以空字段伪造。
- 服务端运行状态独立：`runtime.json`（原子替换）记录 `instance_id`、`pid`、进程创建时间、命令行哈希、启动时间、端口、期望/观测状态、最后退出码；由管理进程写，与安装计划分开。
- 备份状态独立：`backups/index.json`（JSON 事务），记录备份 id、trigger、consistency、scope、归档 sha256、文件数、字节数、状态；不复用安装事务提交日志（`docs/ROADMAP.md:54` 明确两者不混用）。

**理由**
- `docs/ROADMAP.md:32`：服务端安装计划独立于客户端 `InstallPlan`，不以空 assets/natives 伪造。
- 客户端计划字段由客户端启动语义驱动（classpath、main_class、assets index）；服务端没有这些概念，却有 eula/properties/world/backup 等客户端没有的概念。
- 运行状态与安装计划混在一起会让“安装成功”被进程状态污染，回滚/恢复语义不清。

**未决项**
- `ServerInstallPlan` 放 `ylmcl-core`（共享解析）还是套件私有 crate（避免客户端产物依赖服务端业务代码）。
- vanilla `downloads.server` 的校验：Mojang 元数据只给 sha1，是否接受 sha1（推荐接受并标 `integrity: "sha1"`）；Paper 用 sha256。
- 运行状态是否允许“发现未托管进程”（推荐只读展示，见第 7 节）。

## 5. 默认客户端产物不依赖服务端业务 crate

**决定**
- 当前依赖方向（各 `crates/*/Cargo.toml`）：`storage ← download ← orchestrator ← contract ← cli`；`core` 独立，`contract` 不依赖 Tauri（`docs/DEVELOPMENT.md` 的工程边界）。
- 客户端默认发布物（CLI/应用服务/Tauri 前端）= 上述 crate 的闭包；服务端业务（进程管理、服务端安装计划执行、备份调度）只允许进入套件管理进程，客户端发布脚本按包名显式选择，不把服务端 crate 编进默认产物。
- 协议 DTO 放 `contract`，但服务端扩展事件必须是独立类型，不塞进客户端 `InstallEvent`（`crates/ylmcl-orchestrator/src/lib.rs:516-589`），避免客户端壳被迫理解服务端字段。
- workspace 现状（根 `Cargo.toml:1-10`，6 crate）本轮不改；实现服务端时新增 crate 需证明“未安装扩展时客户端依赖缺席”。

**理由**：`docs/ROADMAP.md:31` 要求客户端默认发布产物不依赖服务端业务 crate；依赖图是比 feature flag 更难误开启的“缺席证明”。

**未决项**：服务端 crate 是 workspace member 还是独立 workspace；共享 crate 的版本是否与客户端同批发布。

## 6. 扩展清单、兼容握手、验签与原子安装

**决定**（逐项定义输入/输出/失败语义）
- 清单 `manifest.json`（bundle 内 + 宿主缓存副本）：`schema`、`id`、`version`、`kind`、`host{min,max,contract}`、`platform{os,arch}`、`bin`、`ui.entry`、`files[]{path,sha256,size}`、`bundle{sha256,size}`、`signature{alg,key_id,value}`、`capabilities[]`、`server_types[]`。
- 安装输入：bundle 文件 + 来源元数据。输出：`extensions/<id>/<version>/` 目录与 `current.json` 指针。失败：指针不变、staging 清理、返回错误码（`InvalidSignature`/`UnsupportedSchema`/`IncompatibleHost`/`CorruptBundle`/`TooLarge`）。
- 验签：Ed25519 对 canonical manifest 字节（去掉 `signature`）验签；`key_id` 支持轮换；先验签、后逐文件比对 `files[].sha256+size`，最后校验 `bundle.sha256`。现有 `update.json` 只做形状校验（`crates/ylmcl-cli/src/update.rs:137-139` 校验 sha256 长度/hex，`:140-143` 只保存 signature 字符串；`docs/archive/ENGINEERING.md:149` 记“只保留字符串不验签”）——扩展路径不得沿用。
- 原子安装：bundle 落临时文件 → sha256/验签 → 解压到同卷 `.staging-<version>/` → 逐文件校验 → 复制 manifest → `rename` 为版本目录 → `JsonTransaction` 提交 `current.json`（`crates/ylmcl-storage/src/json.rs:73`）→ 旧版本保留 2 份用于回滚。
- 升级失败恢复：`current.json` 仍指向旧版本；启动发现指针目录缺失/校验失败 → 回退到最近完整版本并告警（只读降级，不自动重装）。
- 握手：管理进程启动后经 IPC 发 `hello{protocol:1, ext_id, ext_version, nonce, host_pid}`，宿主 5s 内回 `ready`；版本/协议不匹配即停进程并标记 `incompatible`；运行期心跳超时按崩溃处理。
- 禁用：不启动进程、不调度备份、入口隐藏；正在运行则要求先停服（或强制停止并提示数据风险）。
- 卸载：默认只删扩展目录与指针，保留服务端实例目录、世界、备份、日志；“同时删除套件数据”需二次确认；卸载前校验无运行中实例。

**理由**：`docs/ROADMAP.md:34-35` 要求清单/握手/可信来源/真实签名与内容校验/原子发布/失败恢复/卸载保留数据，并明确“哈希形状校验不等于信任验证”；原子发布沿用 `crates/ylmcl-storage/src/atomic.rs:17,202` 与 JSON 事务是仓库既有机制。

**未决项**
- 签名密钥托管与轮换（CI 密钥/硬件密钥，不能进仓库）。
- canonical manifest 的规范化规则（JSON key 排序、UTF-8、禁止浮点数字）。
- 是否加防回滚（发布序号/时间戳）与最大解压体积上限。

## 7. 关闭启动器后：服务端与备份是否继续

**决定**：目标形态采用独立管理进程；MVP 用同一 exe 的 `--daemon` 模式，不装 Windows 服务。
- 选项 A（不推荐）：UI 进程直接 spawn 服务端。简单，但关 UI 即停服，无法自动备份，且服务端进程被 UI 崩溃牵连。
- 选项 B（推荐）：独立管理进程 `ylmcl-server-suite.exe` 拥有服务端进程与备份调度；UI 通过命名管道连接，token 文件（当前用户 ACL）鉴权；UI 关闭不影响；无运行中服务端且无待执行备份时自动退出。
- 选项 C（后续）：Windows 服务/计划任务，满足开机自启，需提权、安装器、崩溃恢复设计，首版不做。
- 进程所有权：`runtime.json` 记录 pid + 进程创建时间 + 命令行哈希 + instance_id，重启后管理进程据此重连；不通过单个 PID 自动接管外部启动的服务端（`docs/ROADMAP.md:36`），只展示“发现未托管进程”。
- 崩溃语义：服务端子进程放 Windows Job Object（KILL_ON_JOB_CLOSE）；管理进程崩溃 → 服务端随之结束，下次启动标记 unclean shutdown；备份任务 running→failed，不无限重试。

**理由**：`docs/ROADMAP.md:36-37` 规定管理进程拥有生命周期与备份调度、未托管进程不靠单 PID 接管；`docs/ROADMAP.md:57` 规定关闭启动器后的后台行为由用户设置决定。

**未决项（需拍板）**
- 默认行为：服务端运行中关 UI → 提示“继续后台运行/一并停止”（推荐默认继续）；无服务端时停管理进程。
- IPC 细节：Windows 命名管道 ACL + token 文件，是否需要跨用户隔离。
- 是否允许随系统登录自启（推荐默认否，首版不做）。

## 8. 自动备份与手动“立即备份”共用同一执行机制

**决定**
- 唯一入口 `BackupRunner::run(instance, BackupRequest{trigger: Manual|Scheduled|PreUpgrade, consistency: Offline|OnlineSaveOff})`；调度器只决定“何时入队”，不实现备份逻辑。
- 自动开关只控制调度器是否入队；手动备份永远可用，关闭自动备份不影响手动（`docs/ROADMAP.md:57`）。
- 同一实例同时最多一个备份任务；并发触发合并为一次运行（manual 优先），返回同一 job id / 同一事件流。
- 三类触发共用：目录结构、manifest、归档哈希、保留策略、事件类型（BackupStarted/Progress/Completed/Failed）、失败语义。
- 失败：自动失败只记录 + 状态提示、不弹模态；手动失败返回错误；失败不删除上一次有效备份。

**理由**：`docs/ROADMAP.md:52` 要求一个机制处理一类故障、策略与 IO 搬运分离；两套实现会让“手动能备份、自动不能”的故障无法复现。

**未决项**：保留策略默认值（推荐最近 7 份或 7 天 + 3 份周备份）；自动备份是否允许在玩家在线时执行（依赖第 10 节）；备份与安装/更新并发的资源上限。

## 9. 停服备份先做可靠闭环

**决定**：首版只保证停服备份，步骤固定、每步可回滚：
1. 取实例备份锁：独立 `backup.lock`（复用 `crates/ylmcl-orchestrator/src/lock.rs:9-15` 的跨进程锁模式，锁内记录 pid/启动时间/心跳，超时判定 stale）。
2. 停服：控制台 `stop`（或 RCON）→ 等待退出（超时 60s 后 kill 并标记 `forced`）→ 确认进程退出、安装锁/运行锁已释放。
3. 冻结：确认无写者；对世界目录与 `server.properties`/`eula.txt`/插件列表生成文件清单。
4. 快照：在备份目录同卷创建 `.staging-<id>/`，复制世界目录（不跟随 junction/符号链接，路径检查见 F02，`docs/archive/REVIEW-2026-10-29.md:38`）。
5. 校验：逐文件 `sha256+size` 写 manifest；打包后计算归档 `sha256`；fsync 文件与目录项。
6. 提交：`.staging-<id>/` 原子 `rename` 为 `backups/<utc>-<trigger>/`，再用 JSON 事务提交 `index.json`（新条目 + 保留决策）。
7. 保留：提交后按策略删旧备份；先删索引再删目录，失败留孤儿，下次启动 GC。
8. 失败回滚：删 staging、状态 `failed`、旧索引与旧备份不动；已 rename 但索引未提交 → 启动时识别孤儿目录（通过校验则纳入，否则删除）。
9. 恢复：停服 → 解压到 `.restore-<id>/` → 校验 → 现有世界目录改名 `.pre-restore-<utc>/` → 恢复目录改名到位；失败反向改名回滚。

**理由**：`docs/ROADMAP.md:37` 要求停服备份先提供完整性基线；F01/F02（`docs/archive/REVIEW-2026-10-29.md:28,38`）说明恢复顺序与路径边界必须先定义。

**未决项**：`session.lock`/`logs/` 是否进备份（推荐 session.lock 进、logs 可选）；备份格式目录副本 vs zip；是否允许服务端未运行时离线备份（推荐允许，标 `consistency=offline_no_server`）。

## 10. 在线备份的保障范围单独说明

**决定**
- 仅当适配器声明支持时开放；vanilla/Paper：`save-off` → `save-all flush` → 等待完成 → 复制世界 → **必须**恢复 `save-on`（失败也恢复并中止备份）。
- manifest 记录 `consistency: "offline" | "online_save_off"`、`scope`（覆盖目录/文件）、`excluded`、`adapter`、`warnings`。
- 保障范围：只覆盖服务端自身写世界的区域文件在 flush 时刻的一致；**不覆盖**插件异步写的数据（插件数据目录、外部 MySQL/Redis、经济/领地/任务插件状态）、日志与外部服务。
- `save-all` 不等于全部数据一致（`docs/ROADMAP.md:37`）；在线备份标“非基线”，恢复只允许在服务端停止状态下执行，UI 明确提示插件数据可能回退。
- MVP 不提供在线备份（见第 12 节阶段 3），先把停服闭环做稳。

**理由**：承诺“在线也完整一致”会直接导致玩家数据事故；插件/数据库不在服务端控制范围内，必须按适配器能力显式声明。

**未决项**：`save-off` 失败时是否直接中止（推荐是）；RCON 不可用时回退控制台 stdin 的实现与权限；Paper 异步区块保存是否需要额外等待/重试窗口。

## 11. SHA-1 现状与 SHA-256 的适配缺口

**决定**
- 保留 SHA-1 客户端主路径（Minecraft 生态只发布 sha1），为服务端产物增加 SHA-256 能力；本轮不改代码，先定接口。
- `ylmcl-storage`：`Integrity` 现只有 `Sha1`（`crates/ylmcl-storage/src/checksum.rs:65-66`），新增 `Sha256` 变体与 `sha256_file`（可用 `ring`，`Cargo.lock:872-883` 已在依赖图中，但设为直接依赖需拍板；否则按 `sha1_file` 风格自写）。事务清单 `Entry.sha1`（`crates/ylmcl-storage/src/install.rs:62,86`）需加算法标记，同时兼容旧事务（旧条目视为 sha1）。
- `ylmcl-download`：`DownloadSpec.sha1: String`（`crates/ylmcl-download/src/manager.rs:101-109`）改为 `checksum: Checksum`；`mirror_allowed` 语义保持不变（无可信摘要不走镜像，`crates/ylmcl-download/src/mirror.rs:84`）。
- `ylmcl-orchestrator`：`Sha1Hex`（`crates/ylmcl-orchestrator/src/lib.rs:285-300`）与 `mirror_allowed` 只对 `ChecksumRef::Sha1` 放行（`:1984` 附近）；服务端安装不经过客户端计划，只要下载层支持 sha256 即可，暂不改 orchestrator 客户端路径。
- 扩展包/Paper jar 的校验必须走真实内容比对 + 验签，不能沿用 `update.json` 的形状校验（`crates/ylmcl-cli/src/update.rs:137-139`）。
- 镜像限制：`mirror_url` 只映射六类 host（`crates/ylmcl-download/src/mirror.rs:56-80`），Paper 构建 API 不在其中，服务端下载默认 `Official`。

**理由**：`crates/ylmcl-storage/src/checksum.rs:12` 注释写明 SHA-1 是 Minecraft 生态现状；Paper 构建产物是 sha256；`docs/ROADMAP.md:57` 要求服务端适配前完成适用校验算法扩展。

**未决项（需拍板）**：用 `ring` 还是新增 `sha2` 依赖；事务/清单格式加算法标记还是升 schema（推荐加标记、向后兼容）；是否同步迁移客户端路径（不迁移）。

## 12. 推进顺序

**决定**
- 阶段 0（本轮）：只交付本文档与接口边界；不建 crate、不写代码。
- 阶段 1（后续二）：扩展宿主最小闭环——清单校验/验签/原子安装/卸载/禁用/握手/重启发现；用“无操作管理进程”验收宿主，不接服务端安装。
- 阶段 2（后续三）：vanilla 服务端 MVP——有限根扫描/已有目录导入、安装（`downloads.server`）、Java 运行时发现（当前 crates 内 0 命中，需新写）、启动/停止/日志/stdin、EULA 显式确认、停服备份与恢复；验收含断电/杀进程模拟与恢复演练。
- 阶段 3（后续四）：自动备份调度与后台生命周期、在线备份（vanilla/Paper）、Paper 类型适配（构建 API、插件目录）；随后模组服务端（Fabric/Forge/NeoForge）。
- 阶段 4（另立范围）：Bedrock、远程部署、云备份。
- 门禁：先完成第 17 轮 A（F01-F05 共享内核收口）与 B（契约补齐）；阶段 1 依赖真实签名与 IPC 契约；阶段 2 依赖 SHA-256 与 Java 发现。

**理由**：`docs/ROADMAP.md:43-48` 定下顺序；服务端依赖的签名、Java 发现、SHA-256 目前都不存在，必须按依赖排。

**未决项**：宿主（阶段 1）是否与应用服务（后续一）合并交付；Paper 是否提前到阶段 2（取决于第 11 节适配进度）。

## 复用清单

| 能力 | 现有代码 | 复用级别 |
|---|---|---|
| 多源下载/重试/退避/续传/冷却 | `crates/ylmcl-download/src/manager.rs:101-109,202-270` | 可直接复用（摘要类型需适配，见 11） |
| 镜像映射与源模式 | `crates/ylmcl-download/src/mirror.rs:11-19,56-109` | 可直接复用（Paper 无映射，默认官方） |
| 原子文件替换 | `crates/ylmcl-storage/src/atomic.rs:17,133,202` | 可直接复用 |
| JSON 原子事务 | `crates/ylmcl-storage/src/json.rs:24,73,97` | 可直接复用（扩展指针/备份索引） |
| 安装事务/恢复 | `crates/ylmcl-storage/src/install.rs:129,140,177` | 需适配（用于文件集合发布，不用于世界备份） |
| 跨进程锁 | `crates/ylmcl-orchestrator/src/lock.rs:9-15` | 需适配（备份锁/守护进程单实例） |
| 安全 ZIP 解压 | `crates/ylmcl-orchestrator/src/zip.rs:13` | 需适配（增加遍历/逐文件校验 API） |
| 版本 JSON 继承/规则 | `crates/ylmcl-core/src/install_plan.rs:833-862` | 需适配（只取 `downloads.server`/`javaVersion`） |
| Java major 要求 | `crates/ylmcl-core/src/values.rs:58`、`crates/ylmcl-core/src/launch.rs:433` | 判定可复用，运行时发现需新写 |
| SHA-1 校验门禁 | `crates/ylmcl-storage/src/checksum.rs:65-101` | 需扩展 SHA-256（见 11） |
| 事件/合并/终态 | `crates/ylmcl-contract/src/lib.rs:28,204,318-381` | 需适配（独立事件类型，不复用 `InstallEvent`） |
| 数据目录选择 | `crates/ylmcl-contract/src/lib.rs:532-572` | 可直接复用（实例/扩展目录位置另定） |
| 进程启动/停止/日志/stdin | 无 | 要新写（Windows Job Object + 命名管道） |
| 服务端安装计划 | 无（客户端计划见第 4 节） | 要新写 |
| 世界备份/校验/保留/恢复 | 无（`install.rs:22-23` 的 `backup` 只是事务回滚备份） | 要新写 |
| 真实签名验签 | 无（仅形状，`crates/ylmcl-cli/src/update.rs:137-143`） | 要新写（Ed25519，密钥托管另定） |

## 不做什么

1. 不新增空壳 crate、假后台进程、不可用按钮（`docs/ROADMAP.md:58`）。
2. 不建设任意第三方代码/扩展平台；首个扩展只有官方服务端套件。
3. 不做 Bedrock、远程部署、云备份；不在首版做模组服务端。
4. 不安装 Windows 服务、不默认开机自启、不把管理进程做成系统常驻。
5. 不通过单个 PID 自动接管外部启动的服务端。
6. 不把 `save-all` 当全部数据一致；不承诺在线备份包含插件/外部数据库。
7. 不用活跃世界普通硬链接替代独立快照；不以备份事务提交日志承载备份状态。
8. 不以空 `assets`/`natives` 字段伪造服务端安装计划。
9. 不接自动更新；不自动接受 EULA；EULA 未确认不生成/不启动。
10. 未安装或禁用扩展时不做磁盘扫描、不起进程、不调度备份。
11. 失败/取消不删除最后一份有效备份，不损坏旧安装。
12. 不在仓库内保存签名私钥；不把哈希形状校验当作验签。

## 实现前必须拍板的 3 个未决项

1. **摘要与验签依赖**：`ring` 还是 `sha2`（`Cargo.lock:872-883` 已有 ring）；事务/清单格式加算法标记还是升 schema。它阻塞服务端 jar 校验、扩展包签名与 Paper 接入（第 6、11 节）。
2. **关闭 UI 后的默认行为与管理进程形态**：同一 exe `--daemon`、闲置退出条件、IPC 鉴权、是否允许自启。它决定第 7 节与备份调度的验收口径。
3. **签名密钥与 canonical manifest 规范**：密钥托管/轮换、JSON 规范化、防回滚，决定扩展安装能否被验收（第 6 节）。
