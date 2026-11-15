# DOWNLOAD-ENGINE 验证

## 2026-11-12 系统重构前后简测

用户要求简测；OMP DS high 负责方案、HTTP服务器草稿与数据文本复核，leader修正跨版API/计数并代理终端执行。OMP没有终端能力，不算独立跑测。对照为系统重构前产品`3ac8e9570d7dd998ce94c4406f233066ec553cc5` → 当前候选`566e6fc9bf5304d7531f5b8d66cf710c0066137a`（产品`7fcf43a`），不是98bf8d2起的最后增量。

每场景3对、AB/BA/AB串行交错，共18次，全部退出0。相同harness、同机Windows、Rust/Cargo1.99.1，release opt-level3、Tokio4线程；公共registry包版本一致，新版真实新增httpdate1.0.3。旧源码由git archive精确导出，未改生产。两版固定最大128、禁用自适应；保留各自默认预取（旧无、新8）。HTTP/1.1 keep-alive回环，新进程/新临时目录/空内容缓存，无预热；已有目标组在计时前直接预种，属于暖页面缓存。时间从install调用至事务提交完成后返回，包含清单、校验、落盘与提交；构建、填充、事后逐文件核对不计时。日常Windows后台负载未受控。

| 场景 | 旧/新各自耗时中位数 | 配对耗时缩短中位数（范围） |
| --- | --- | --- |
| 512×8KiB首次安装；每请求150ms异步等待 | 6.241 / 5.454 s | 10.86%（10.57–12.61%），约1.12倍 |
| 17件安装，其中16件Maven sidecar各150ms等待 | 2.750 / 0.516 s | 81.19%（80.57–81.29%），约5.32倍 |
| 1028已有目标、46,112,768字节完整复验 | 1.499 / 1.465 s | 2.13%（0.66–5.97%），小幅且波动明显 |

缩短率按每对`1 - T_new/T_old`再取中位数，不能用两臂各自中位数相除来复算该列。三个场景各三对方向一致，但n=3不提供P95、统计显著性或长期回归保证。第二组是sidecar/预取/调度/提交的合成结果，不能归因成某个函数单独5倍；第三组先行smoke曾出现新版略慢（1444.457/1472.204ms），不宣称稳定大幅提升。前述98→最终20对约13%属于不同基线和测量轮，不能当本次结果。

全部逐文件字节一致、提交marker存在、transaction_dirs为空、请求许可回128、未知HTTP路径0、请求数/响应体字节正确。冷下载两臂各512请求/4,194,304字节，服务端实计活跃峰128；sidecar两臂均33请求/139,904字节（16个40字节校验响应），已有目标两臂0请求/0字节。首次试跑因沙箱回环/默认TEMP权限失败，不计入正式数据；指定专属TEMP并在获准的本机回环环境运行后通过。未更改生产。

**结论范围：** 证明固定128下这三条受控安装路径的重构前后变化；不能声称整个引擎普遍5倍、Guarded默认提高多少、公网带宽压满、真实整合包整体提速或Rust对其他语言的倍率。本轮未测TLS/H2、公网、单大文件、跨源公平、冷物理盘和长时恢复。OMP算术复核通过；已有目标差异小于本组自身波动，未证明稳定提速。专属Cargo缓存已清480,497,698字节，当前C盘可用约58.26GiB；产物/源码/原始证据保留。

完整18行、二进制与源码SHA256在[简测数据](../fixtures/download-engine/full-refactor-ab.json)；同一源文件[full-refactor-ab.rs](../scripts/download-engine/full-refactor-ab.rs)可分别在独立crate中以path链接两版core/storage/download/orchestrator，依赖tokio1(full)/tempfile3/serde_json1，复制相同锁文件后host-filter metadata再`cargo build --release --locked --offline`，逐进程传`cold`、`sidecars`、`inventory`；每场景旧新、新旧、旧新。原始日志、精确Cargo.toml/锁和旧源码快照保留target/full-ab-*，专属编译缓存另行清理，不删除测量证据。


## 2026-11-11 OPT2 生产优化最终验收

**生产优化为 `7fcf43a11a55d45e4f2115549ccbba56b9cc91be`，受测后端行为与性能验收通过。** 主实现 `3d1ec5338161e4d1a4c9b647bd6becdde40b617a`，后续修正低信号试探、实际预算限幅并删除无用计数。基线源码 `18d8060` 的产品实现为 `98bf8d2`；共享main仍为 `a885ce6`，其他身份的未提交记录保留，本轮不更新脏main、不推送、不Release。以下旧章节继续绑定各自输入。

### 实际接入及必要清理

- Sidecar在原解析段按首现URL去重，最多8路调用同一resolver/下载运行时；连续完成前缀按声明顺序发事实。错误、取消和任务panic的所有出口先abort并join解析任务，原预取owner继续负责其汇合；全部解析成功后才开启唯一事务。
- 自动/守护仍从16起步，受更小的真实来源/全局上限约束。默认1秒窗口、有积压才试探更大预算；明显增益可单窗确认，其他情况累计两窗，低信号不再阻止在途试探结束。无收益恢复已验证预算并递增冷却，轻微重试打断试探，严重压力仍减半/冷却。实际字节限速等待以共享累计计数供各来源独立观察，不用限速前收到的字节判断是否还有余量。
- 已有目标的路径、元数据与SHA-1校验收进一个blocking批次，沿原顺序/判据执行；逐候选检查取消，等待批次后才清理事务。计划和sidecar表移入后返回给natives/标记流程，避免整份额外克隆。没有增加4/8线程，没有删校验、同步、原子发布或恢复。
- 删除被替换的EMA升档逻辑、仅测试报告使用的生产窗口计数及重复报告函数；旧“稳定吞吐保持16”的缺陷回放退出当前复跑入口，历史实现/数据保留在 `18d8060`。队列重写仍未接入，当前成本不支持优先做。

### 同程序、同依赖的生产路径对照

[完整样本和来源指纹](../fixtures/download-engine/opt2-acceptance.json)包含92次串行子进程运行、168条测量记录；AB/BA交错，每个参与者使用相同诊断程序、独立构建缓存、根锁内相同registry版本。各自的真实生产函数未被harness修改，计时结束于install返回，两臂均在计时后汇合缓存维护再开始下一次；每次使用生成的隔离目录，核对完整内容及事务清理。20次组用nearest-rank P50/P95，3次组只报中位/范围。Windows日常后台程序不受控，正式样本期间未运行本轮构建、其他测试或测试游戏。

Sidecar和已有目标样本绑定 `3d1ec53`。到最终 `7fcf43a`，这两组固定预算且 `adaptive=None` 的策略路径未变，库存仅排版变化，因此按组合验收规则复用；网络策略修改后已单独重做全部正反例。最终完整回归重新绑定 `7fcf43a`。

| 生产流程，每臂20次 | 基线 P50/P95 ms | 候选 P50/P95 ms | 口径 |
| --- | ---: | ---: | --- |
| 1个sidecar，预取8 | 421.023 / 433.832 | 421.726 / 443.469 | 未证明该小场景提速或零开销 |
| 16个sidecar，预取8 | 2,898.303 / 2,935.570 | 719.918 / 747.916 | P50减少75.16%，P95减少74.52% |
| 1028件已存在目标的完整复核安装 | 1,599.083 / 1,651.908 | 1,391.884 / 1,482.278 | P50减少12.96%，P95减少10.27% |
| 上述流程的Downloading→Planned阶段 | 973.159 / 1,032.512 | 794.546 / 853.568 | 含路径/元数据/去重/哈希，不能称纯SHA时间 |

Sidecar组使用实际orchestrator/resolver/共享manager，固定全局/来源16，**默认预取8已开启**；另加入8件已知工件，与元信息各注入150 ms等待，覆盖预算竞争。16件元信息对应总25件安装，服务端元信息并发峰8，客户端总活动采样不超过16；采样不单独证明瞬时预算，状态机及门控行为测试另验其不变量。请求集合/次数相同，所有产物字节/散列、提交标记及无事务遗留通过。没有把原型准备工作移出计时。最终源码另补Guarded全局/来源上限128、预取8的真实组合smoke，基线/候选均成功；它是功能检查，不是新的统计提速结论。

已有目标组为暖页缓存，1024件4/16/64 KiB混合加4件4 MiB，总46,112,768 B；`verify_existing=true`。两臂均installed=0、skipped=1028、network=0，目标SHA再次核对，仍执行真实事务及提交标记。最终工具另显式断言提交标记存在。这里是完整安装返回延迟的改善，不能套用先前194→85 ms的独立哈希内核倍率，也没有冷物理盘/HDD结论。

### 自动并发及两种限制反证

1024个不同8 KiB文件、全局/来源上限128、调用方128任务；回环HTTP/1.1关闭连接，每请求注入150 ms等待。实际下载、校验及原子发布全部通过，8,388,608 B且每件恰好一次请求。

| 每臂3次 | 基线中位 ms（范围） | 最终候选中位 ms（范围） |
| --- | ---: | ---: |
| Guarded | 9,569.133（9,556.108–9,602.654） | 4,132.711（4,125.441–4,201.497） |
| 固定16控制组 | 10,848.186（10,813.601–10,947.487） | 10,843.457（10,816.101–10,880.403） |
| 固定32控制组 | 5,480.599（5,468.329–5,563.121） | 5,492.597（5,487.250–5,533.434） |
| 固定64控制组 | 2,774.868（2,702.907–3,238.850） | 2,729.704（2,723.642–2,767.790） |

Guarded中位耗时减少56.81%，固定预算控制组没有同等级变化，支持收益来自更早利用请求并发。最终候选三次均16→32→64，其中两次继续试探128；实际活动采样峰64/128/105。基线本组三次也因输入波动在后段16→32，不能称其必然永久停16。固定64在此短任务仍更快，说明自适应起步有成本，不能据此选它为通用默认。

反例均为64件8 KiB、总512 KiB，各3组交错。应用总限速65,536 B/s时，Guarded完成中位基线8,006.817/候选8,008.506 ms，候选全部0次Ramp；受控服务端按同一总速率串行发送响应体（另含计时/等待开销）时，中位9,068.172/9,085.858 ms，候选三次均试16→32后退回16，没有继续探至64。driver将“不升应用限速档”和“远端无收益必须完成试探并回退”设为硬断言，而非只看总时长。

初版 `3d1ec53` 在远端限速下曾出现升32后不结束评估：单窗常为7件/56 KiB，低于启动信号门槛。该网络结果被否决，没有算给最终策略；确定性回归与最终三组实际HTTP均确认修复。真正的共享限速会保守抑制各来源试探，多来源下的机会成本仍未定量；150 ms组也不覆盖很慢TTFB、TLS或HTTP/2。

### 检查与复跑

- 最终根workspace：821通过、6忽略、0失败；忽略的公网/显式基准不算通过。完整Clippy全目标 `-D warnings` 与Rust格式通过。
- 真实异步门控回归覆盖8路上限、URL去重、首现事件顺序、失败/取消后active=0且无第9个请求、事务未开启。控制器回归覆盖清空队列仍保留有效试探、噪声窗口合并、低信号试探结束、轻微压力退回、共享限速各来源可见、实际2许可预算不虚假升档且压力立即2→1。
- 当前复跑工具对基线/最终源码的release构建、诊断Clippy及smoke通过；CLI release构建通过并保留确切产物。独立Tauri release/custom-protocol测试7通过、native模式前端构建与原生release构建通过；CLI/native二进制SHA-256登记于fixture，未启动新的窗口或游戏。
- 前端业务代码和contract JSON字段未改。此前窗口/世界/公网实装证据保持原SHA，本轮不把代码检查和受控HTTP当作重新进入世界、公网整体提速、物理带宽饱和或长时稳定性证明。

在两个不存在的scratch目录构建；当前脚本从根锁保留解析，初始化后正式build/clippy都使用locked/offline，两个SourceTree使用独立BuildTarget。基线只读检出在根workspaces下，结束后退休；示例路径为可替换的短构建目录：

```powershell
& scripts/download-engine/build-cross-review-validation.ps1 -SourceTree <baseline-tree> -NewScratch target/opt2-base-new -BuildTarget C:/short-target/opt2-base-new
& scripts/download-engine/build-cross-review-validation.ps1 -SourceTree <candidate-tree> -NewScratch target/opt2-candidate-new -BuildTarget C:/short-target/opt2-candidate-new
node scripts/download-engine/compare-engine-acceptance.mjs target/opt2-base-new/audit.exe target/opt2-candidate-new/audit.exe target/opt2-results-new.json
```

加 `--network-only` 只补网络正反例；`audit.exe sidecars-default 1` 可补Guarded默认预算组合。输出文件及临时目录不得已存在，失败保留已完成记录；原始日志和二进制副本在本树target，公开fixture不含本机个人路径。三位OMP max做设计和实际diff/数据的文本反证，leader执行并裁定，不算三份独立跑测；不采纳“零文件替换等于没有事务提交”或“元信息峰值都是客户端采样”等错误表述。

用户追加的磁盘清理另完成：确认无活动编译后，按15个已识别Cargo profile仅清deps/build/incremental/.fingerprint，保留当前缓存、顶层可执行文件、源码、锁、日志、实例和世界；当时实际释放约50.75 GiB，可用空间约0.7→51.46 GiB。一个指纹目录未删净并保留。本轮验收结束已另清4个专属缓存（约16.04 GiB），退休干净只读基线树；产物/证据另存，最终可用约65.09 GiB。

## 2026-11-11 交叉审查定向实测

**自动并发的探测缺口、sidecar 串行等待及已有文件校验的局部优化机会得到实测支持；队列广播有放大成本，但当前绝对成本不足以优先重写。** 本轮仅新增诊断脚本、原型和证据，没有把原型接入生产。源码输入 `d885b4c8ca54f9f2ee3237029c4fe469421e1746`，产品实现仍为 `98bf8d2f67e9fa140be7b4fa46078e9be4342258`；main 仍为 `a885ce6`。本节验证审查意见，不替换下一节既有功能验收。

[完整原始样本与统计](../fixtures/download-engine/cross-review-validation.json)保留 251 条测量记录（队列记录各含20个样本）、源文件/锁/实测二进制 SHA-256、环境与排除项。release、Windows、Tokio 4 worker，诊断依赖从根锁保留解析，全部 registry 包版本均存在于根锁；各组串行运行，期间不运行本轮构建、其他测试或测试游戏，日常 Windows 后台程序不受控。20次组的 P50/P95 用 nearest-rank，3次组仅给中位与范围。三位 OMP DeepSeek-V4.1-Flash / max 分别复核实验设计与结果，均为对所提供源码/数据的文本审查，无独立跑测能力。

### 自动并发：存在可利用的请求并发，却没有主动探测

直接导入实际 `AdaptiveController`：Guarded 与 Auto 在40个有效4秒窗口（每窗4 MB、64次完成、无重试压力）中均保持16、0次决策；下一窗吞吐增加6%后升到32，正控通过。稳定输入不会触发升档；真实输入的波动仍可能触发，不能说永远锁死16。

实际 `DownloadManager` 对1024个不同8 KiB文件执行下载、校验与原子发布。全局上限128、调用方最多128个任务；回环 HTTP/1.1、每请求关闭连接、服务端异步等待150 ms。每件只请求一次、8,388,608 B总量及最终字节/SHA-1均通过；服务端实际并发峰与客户端观察一致。

| 每臂3次轮换 | 中位 ms | 范围 ms | 实际并发与决策 |
| --- | ---: | ---: | --- |
| Guarded，来源上限128 | 10,849.791 | 9,552.169–10,880.711 | 两次16/无决策，一次16→32 |
| 固定来源16 | 10,876.253 | 10,804.959–10,884.083 | 16 |
| 固定来源64 | 2,747.669 | 2,712.912–2,765.228 | 64 |

固定64约为Guarded中位耗时的四分之一，证明此请求等待主导场景存在未利用的并发空间。负控改为64件、总512 KiB、聚合限速65,536 B/s，固定16/64各3次，完成中位分别8,016.205/8,007.624 ms，均约8秒。并发不能突破已生效的总速率约束。此实验没有TLS、HTTP/2、真实公网或物理链路饱和测量；没有选出通用最优档位，也不支持直接把默认改为64。下一步候选应结合积压需求、短任务启动和已有限速约束验证主动探测，并保留压力退让。

### Sidecar：有界并发的成功路径收益成立

实际 `InstallOrchestrator`、`HttpSidecarResolver` 与同一 `DownloadManager`，全局/来源16、预取0。每个不同sidecar注入150 ms响应等待；原型在安装前有界8路解析，再由原编排消费结果。**总计时从预解析之前开始**，没有移出准备成本。每URL一次元信息请求、相同payload请求集合、完整产物字节/散列、提交标记和无事务遗留均通过。

| 每臂20次交错 | 生产串行 P50/P95 ms | 有界8路原型 P50/P95 ms |
| --- | ---: | ---: |
| 1个sidecar | 218.748 / 236.024 | 218.770 / 228.606 |
| 16个sidecar | 2,715.521 / 2,737.160 | 538.839 / 562.484 |

16件时元信息就绪的整体P50为2,508.856→332.074 ms，服务端元信息并发峰1→8。将来源预算限制为1、8件各3次，元信息跨度中位1,246.019/1,246.636 ms，并发峰均1，增益消失，未绕过共享预算。生产默认预取最多8件，本实验关闭预取以隔离成本；原型尚未完成失败、取消、超时、事件顺序及默认预取重叠验收，不能当作生产整装提速5倍或公网节省2.18秒。真实FO既有安装日志含11条 `sidecar_resolved`，不能按Fabric名称排除此路径。

下一步最小落点是在原有解析段内去重并有界调用同一resolver，保留事务开启位置；错误/取消须停止并汇合其余请求。原型的prepared-map适配器只用于测量，不需要引入第二套生产解析架构。

### 已有目标：哈希内核可优化，完整清单成本仍需分解

1028件已存在目标，1024件4/16/64 KiB混合加4件4 MiB，总46,112,768 B；新写入后为暖页缓存。显式 `verify_existing=true`（产品默认如此，原始 `OrchestratorConfig::default` 则为false）、预取0。生产安装20次均 installed=0、skipped=1028、network=0；整体P50/P95为1,602.941/1,658.295 ms。Downloading状态至Planned事件的P50/P95为955.715/1,032.801 ms，含entry构造、路径/存在检查和哈希，**不是纯哈希时间**。

随后对同一文件集合预热各文件I/O实现一次，20次轮换执行独立哈希内核，每个散列均核对一致；内存臂只作CPU参考：

| 内核 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 生产 `sha1_file`，Tokio逐件串行 | 194.404 | 256.294 |
| 每件一次blocking任务，串行 | 184.637 | 211.768 |
| 一个blocking任务内串行批次 | 114.130 | 127.912 |
| 有界4路blocking | 84.549 | 109.809 |
| 有界8路blocking | 96.609 | 130.807 |
| 内存SHA-1参考，无文件I/O | 17.526 | 18.986 |

批次能减少逐件派发/唤醒，4路进一步缩短本机墙钟时间；8路反而更慢且进程CPU更多，不能指定其原因一定是磁盘、杀毒、核数或内存带宽。Tokio文件读也会逐次派发blocking工作，不能描述成每件仅一次；批次与并发收益不能全部归为某一个操作。进程CPU时间观察到15.625 ms量化，只作辅助。

194→85 ms是内核结果，没有替换整个 `build_inventory`，不能写成安装快2.3倍；955 ms混合阶段和194 ms内核之间的差异反而要求继续分解外围成本。没有冷物理盘/HDD或完整清单替换A/B，不据此选定生产并发度，也不删除完整性校验。

### 队列：放大趋势存在，优先级低于上面两项

直接导入实际 `Admission`，保持16个许可占用、来源上限16，手动调用一次真实 `sample()`；等待每个被唤醒future完成poll，计时包含各自扫描。adaptive=None，关闭自动ticker；每组20次，最后取消并汇合全部等待者，断言队列空、许可全归还。这里测的是一次采样广播，不是整个授予/释放路径或默认Guarded安装成本。

| 等待者W | 全局满 P50/P95 ms | 来源满、全局有空位 P50/P95 ms |
| --- | ---: | ---: |
| 16 | 0.023 / 0.040 | 0.027 / 0.087 |
| 64 | 0.029 / 0.055 | 0.208 / 0.264 |
| 112 | 0.044 / 0.050 | 0.599 / 0.765 |
| 256 | 0.092 / 0.140 | 2.661 / 2.867 |

来源饱和而全局空闲时广播后反复扫描的增长明显；全局满会提前返回，不能把所有状态都称为W²。本次常见112等待者的单轮约0.6 ms，尚不能认定它是首要吞吐瓶颈。Tokio当前版本保证预先创建的Notified能接收notify_waiters通知，本轮没有发现失唤醒证据。定向唤醒可作后续候选，先用真实请求完成/释放路径量化收益，再决定是否值得改变公平性与取消逻辑。

### 复跑与验收边界

在拥有上述输入的树中使用两个不存在的目录；BuildTarget应为短的独立构建缓存。构建先从根锁适配诊断图（offline metadata仅是初始化），正式build/clippy使用locked/offline。runner仅访问自建127.0.0.1 HTTP，并将生成数据放在输出目录的临时子目录；需要环境允许回环连接。

```powershell
& scripts/download-engine/build-cross-review-validation.ps1 -NewScratch target/review-harness-new -BuildTarget C:/short-target/review-new
& scripts/download-engine/run-cross-review-validation.ps1 -HarnessPath target/review-harness-new/audit.exe -NewOutputDirectory target/review-results-new -Rounds 20
```

Rounds控制queue、sidecars和inventory；network固定每臂3次，adaptive为40窗口回放及正控。原始正式日志保留于本树 `target/cross-review-final-*.jsonl`，公开fixture去除本机路径。沙箱拒绝回环（10013）、系统TEMP权限错误，以及两次修正夹具配置/计时事件的smoke均排除在正式样本外；正式五套退出码均0。诊断release构建、locked/offline Clippy `-D warnings`、Rust格式及PowerShell语法检查通过；没有生产改动，未重跑全仓813测试，也不借本轮扩张兼容、游戏世界或长时稳定性声明。

## 2026-11-11 性能与架构修整终验

当前产品为 `98bf8d2f67e9fa140be7b4fa46078e9be4342258`，主修整提交为 `75748e11d5e4c9f438465a66c5ac125aa70ec368`；基线 `a48e042593bf4e3d84c49f3fe9d5baa11d6b204d` 已含小文件一次写入。main 仍为 `a885ce6`。本节是当前结果，后文 D1–D7 保留各自原输入的历史事实。

**本轮优化切片与受测主流程验收通过。** 代码、两种壳、原版冷装、公开包三组交错实装及原版/FO 进世界保存退出均有证据。未证明公网整体提速，不宣称已覆盖真实授权、所有包格式与长时运行。共享 main 树仍有其他身份的未提交协作记录，遵守只在干净主树更新 main 的规则，本轮保留已提交候选，不覆盖或代提交这些改动。

### 接收范围与结构变化

本轮完成审查中可证实的冗余与成功边界修整：发布后清理失败仅告警；小文件复用写入时的 SHA-1；非 SHA-1 冷缓存同目录改名，去除第二次复制、同步和重复整件读取；只保留内核缓存锁及固定租约文件；获取完成件后先补槽再串行暂存；任务记录按独立保存锁排序，磁盘操作移出状态锁；GC 由共享 runtime 持有一个后台任务，退出汇合，安装结果删除 `gc` 字段；在途成功只解除本地故障推断，服务器 Retry-After 截止独立保留。接口细节见 [INTERFACES](DOWNLOAD-ENGINE-INTERFACES.md#性能与架构修整75748e198bf8d2)。

仍保留来源摘要、长度/上限、整件验证、最终同步、原子发布、实例独立副本和单事务 owner。暂存复制沿 D6 实测较好的系统复制路径；生产 Range 分片未启用。广播唤醒/就绪队列的复杂度仍是待 profiling 的机会，本轮没有证明其为真实瓶颈，因此没有新增调度状态机。

### 正确性、壳和真实控制

- 最终 `98bf8d2` 根 workspace：锁定依赖、offline、串行 **813 通过、6 忽略、0 失败**；独立 Tauri lib **7 通过**。测试数下降来自 5 个旧诊断锁/时间测试收拢为 1 个真实租约行为测试，另增发布后清理失败及本地冷却恢复两项回归；未削弱校验/事务断言。缓存最终切片另有 download **88 通过、1 忽略**及全目标 Clippy 通过。
- `75748e1` 根及独立 Tauri 全目标 Clippy（`-D warnings`）、格式、实际桌面程序编译通过。随后唯一生产变更是 `98bf8d2` 删除缓存改名之前的重复读取；该 crate Clippy 与最终全仓/Tauri 测试、release CLI 编译通过。前端无源码变化，**116 测试、TS/native 构建通过**。
- 实际 Tauri/WebView、真实 HTTP 和写入：立即接受、暂停后写入静止、继续、取消、页面重载、关闭重开、显式继续与实例复用、链接保存和 HTML 拒绝全部通过。20 次按钮响应 **P50 17.4 ms / P95 28.8 ms**，writer 静止另验。实际窗口二进制绑定 `75748e1`，最后缓存切片不改变这些测试使用的 SHA-1 路径。
- 三来源定向 release 回归：A 返回 Retry-After:60 时，全局 1 许可下 B/C 合计 **12.298 ms** 完成校验发布；A 没有提前重试，取消后许可归还。服务器期限与本地推断分别有行为回归。
- OMP 原后端、前端、审查三个会话完成方案和文本交叉复核；本机跑测由 leader 执行。没有把文本意见计为独立终端验收。

### 公网原版与公开整合包

- 最终策略代码（`75748e1`）从空缓存 Auto/4 安装 Minecraft 1.20.1：**346.575 s，3,644 个文件、3,600 资源对象、738,280,445 B，真实提交成功**。Java17 实际进入单人世界，日志记录加入、保存所有维度并以 **0** 退出，`level.dat` 存在；世界操作由用户现场协助。此前未加最后冷却修整的冷装另为 423.028 s，不作为单臂速度 A/B。`98bf8d2` 仅改非 SHA-1 缓存提升，该原版 SHA-1 路径不受影响。
- [Fabulously Optimized 5.4.1](https://modrinth.com/modpack/fabulously-optimized/version/2ZbcYfCj)：容器 **58,960 B**，SHA-1 `3be3b9159e8d5fc1d4fc48530d20758a3600087d`。每个独立样本重新下载容器及 **51 个成员 / 27,853,847 B**，导入 **27 个覆盖文件**；安装提交 **3,655 个游戏文件**（新增依赖各下载 3,559,660 B）。安装前等量复制本轮原版的 3,644 个已验证缓存 blob，故为 **包内容冷、原版依赖热**，不是整机完全冷装。六份包成员均按清单逐项复核大小和 SHA-512 通过。
- 同机 Auto/固定16、三组串行交错 A/B，基线/候选顺序为 AB / BA / AB；容器保存→导入→游戏安装均计入总耗时，缓存种子复制在计时外。**六次全部成功**。基线总耗时中位 **124.315 s**、范围 **76.067–155.442 s**；候选中位 **125.933 s**、范围 **82.138–143.872 s**。没有公网整体提速结论，也不由三次样本计算可靠 P95。包成员传输完成跨度为 12–82 s，外部响应波动显著，不能单独归因于本地代码。原始步骤、大小验证与输入界限见 [公开包样本](../fixtures/download-engine/opt-public-pack-pairs.json)。
- 固定4的预跑在外部停止时已完成31件，现场保留为低并发观察；首次脚本错误地给 import 传安装专用参数，被 CLI 明确拒绝，改正脚本后才开始正式样本。这两项均不算产品失败或正式性能样本。正式公网系列期间部分存在后台构建/受控诊断，因此只用于功能可重复性和报告实际耗时。

### 本地端到端对照及运行验收接点

独立 target 构建基线和候选，使用同一依赖锁（SHA-256 `973e96fee1b663f1ef251b3b03155ba904b7ed162a0d3d821d0762b94b299b19`），避免跨工作树复用编译指纹。每臂20次、轮换顺序，512个互不相同的4/16/64 KiB SHA-1工件，总14,643,200 B；空缓存、回环HTTP、全局/来源/准备16、无预取，真实事务提交后逐字节核对所有产物和事务清理。计时是安装返回；候选后台GC在计时后由runtime汇合，不能把移动维护工作写成消除了工作。

带后台安装的预跑保留于 [background-load](../fixtures/download-engine/opt-small-files-install-background-load.json)，中位略快而P95波动，不用于稳定收益声明。正式测量前已结束本轮全部构建、自动测试和公网安装，未运行测试游戏；前端测试 dev server 已停止。日常 Windows 后台程序仍存在，未宣称物理磁盘/CPU 完全无其他负载。

| 每臂20次，nearest-rank 分位数 | 基线 a48e042 | 最终 98bf8d2 |
| --- | ---: | ---: |
| P50 | 3,807.002 ms | 3,697.512 ms（减少2.88%） |
| P95 | 4,133.988 ms | 3,896.134 ms（减少5.75%） |
| 范围 | 3,722.853–4,640.287 ms | 3,543.012–3,919.137 ms |

20个配对中17个候选更快。该结果是上述固定小文件安装返回延迟的有限改善，不是 Rust 相对其他语言的倍率，不证明海量文件必然拉开差距，也不改变公网三组没有提速结论的事实。[最终原始对照](../fixtures/download-engine/opt-small-files-install-final.json)保留全部40个样本。复跑：在两个只读源码输入上分别调用 `scripts/download-engine/run-install-throughput-audit.ps1 -SourceTree <tree> -NewScratch <new-dir> -BuildTarget <separate-target>`，再运行 `node scripts/download-engine/compare-install-throughput.mjs <baseline-audit.exe> <candidate-audit.exe> <new-output.json> <baseline-sha> <candidate-sha>`。两个源码使用不同 BuildTarget，NewScratch/NewOutput 必须不存在；不要并发运行安装、构建或游戏。

FO 窗口由用户明确选择手动操作，主控从最终 `98bf8d2` CLI 启动并只读核对：Fabric 0.14.23 / Minecraft 1.20.1 / Java17、**149个模组条目（含内嵌模块）**，玩家实体登录、退出单人服务器、所有维度保存、`level.dat`（2,057 B）及进程 **exit 0 / 未超时**全部成立。该 CLI SHA-256 为 `29d6e98cdc5e4c80b538c62df1e5b7212684d977ed54535ef702637485e72e35`。汇总见 [终验记录](../fixtures/download-engine/opt-acceptance.json)。真实授权、公开 Solder 整包世界、长时间资源稳定性和干净机器仍沿既有未验边界，不借本轮源码和测试扩张支持声明。Prism 补丁的既有实装/主菜单证据保留；最终全仓复用 Solder MD5/有序组件及缺失 loader 回归，不把它称为公开 Solder 进世界。

## D1–D4 历史基线

2026-11-10；leader 独立候选树。D1–D4 产品提交 `8611b64c220ee1121656d590626dd6cc870815eb`，见 ROADMAP §9；main 仍为 `a885ce6`。

## 已交行为

- D1：下载运行时独占全局/来源请求准入、按来源调节与总字节限速。编排层不再运行第二个自适应控制器。独立定时窗口读取正在传输的字节；429/5xx、连接错误与超时压力仅降低相应 origin。旁路元信息与资产索引共用请求预算，关键索引优先但不饿死普通文件。
- D2：SHA-1/SHA-256/SHA-512/MD5/Murmur2 均通过同一缓存入口。来源声明校验后映射到内部 SHA-1 内容地址；MD5/Murmur2 的外部查找身份还约束来源配方。锁、使用租约与 GC 沿用现有机制。实例收到独立可写副本，失败和取消保留已验证缓存。容器、组件、安装器和普通资源均已接线。
- D2/D3：任务创建时先原子持久化配方与固定缓存根，再派发。正常退出停止并等待 writer，保存待继续状态；重开不会自动运行安装器。明确取消仍是已取消。任务记录由独占内核租约保护，第二窗口只能观察活跃执行。失败/中断后的显式重试保留 task_id、递增 attempt 并生成新 execution_id，上次结果留在历史中。
- D3：现有 Job 是执行与终态 owner，Rust contract 定义任务列表、阶段事实、能力与错误。整合包导入至游戏安装保留同一任务；CLI 的导入专用命令保留导入语义。React 删除临时业务 Map 和阶段完成推断，重载从 Rust 重读。对话框在任务接受后立即释放，后台结果不再触发迟到的选中或第二次安装。
- D4：在最终计划确定后，最多 8 个已知不可变工件可与 sidecar/资产索引解析重叠。主暂存流程消费同一批 future，不增加一次失败重试预算；预取只写缓存。处理器、客户端替换、解压和唯一实例事务仍按既有顺序。成功、错误或取消均先停止并汇合准备者，再提交或清理。

## 自动检查

- 根 workspace：`cargo test --workspace --locked --offline -- --test-threads=1`，809 通过、0 失败、3 忽略。忽略项为公网 Mojang smoke 与下面两个显式基准；两个基准另行执行通过。
- 根 workspace 全目标 Clippy（`-D warnings`）与 Rust 格式检查通过。
- 独立 Tauri：locked/offline 测试 11 通过；全目标 Clippy（`-D warnings`）、格式与原生编译通过。
- 前端：116 测试通过；TypeScript 与 native 模式构建通过。
- 所有 Rust 构建使用短的独立 target。默认长路径 target 曾触发 MSVC D8050，换短 target 后通过；未据此推断编译器根因。

新增和复用回归覆盖：真实 HTTP 来源隔离、跨任务熔断隔离、重定向归属、元信息优先与饥饿边界、暂停/Range、取消释放许可；五类外部散列共享缓存及损坏再取；任务退出恢复、旧执行不能覆盖重试、多窗口租约、持久化失败不派发；整包单任务完成并安装；已验证缓存跨配置变更重试；预取与索引重叠、慢预取不阻挡独立资产、坏索引停止并汇合所有准备者、事务回滚与 natives 恢复。

## 受控性能样本

以下两组初始样本使用未优化的 test profile，不能当作 release 性能或 Rust 语言收益证据。release 复测和测量口径修正见本文末尾性能自检。

原始样本不含本机路径或个人数据：

- `fixtures/download-engine/d1-budget-cold.json`：5 档各 20 次，正反顺序交替；每次独立冷缓存，65 个不同的 32 KiB 工件，每个响应体延迟 40 ms，禁用自适应和预取。每次实际网络字节均为 2,129,920，全部产物校验与事务结束检查通过。
- `fixtures/download-engine/d4-prefetch-cold.json`：预取开/关各 20 次，顺序交替；每次独立冷缓存，索引和 6 个 32 KiB 工件各延迟 150 ms。每次均为 7 个请求、196,622 个网络字节，产物校验一致，无额外获取。

| 固定请求预算 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 8 | 1007.7 | 1082.9 |
| 16 | 833.4 | 879.8 |
| 32 | 896.1 | 932.5 |
| 64 | 1013.9 | 1041.8 |
| 128 | 1007.5 | 1077.0 |

这组编排层样本同时改变全局请求、来源请求和文件准备窗口，显示联合预算 16 档更快，不能据此单独确定最优来源预算，也未量化磁盘/校验成本占比。自动/守护当前每来源暂从 16 开始；全局上限分别保留 Auto 256、Guarded 128，来源可依据有效吞吐与排队需求在范围内调整。Fixed 仍表达用户指定的全局上限。这不是所有 CDN/网络的最优值证明，D6 继续对 I/O 和大文件进行校准。

| 预取 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 关闭 | 481.5 | 501.6 |
| 开启 | 315.6 | 328.0 |

本夹具 P50 耗时减少 34.4%，P95 减少 34.6%；收益来自索引等待与已知文件获取重叠。不能把回环受控延迟换算为公网下载速度或全品类整合包收益。

复跑命令（PowerShell；`CARGO_TARGET_DIR` 选本机可用的短路径）：

```powershell
$evidenceDir = (New-Item -ItemType Directory -Force -Path target).FullName
$env:YLMCL_BUDGET_EVIDENCE = Join-Path $evidenceDir 'd1-budget-evidence.json'
cargo test -p ylmcl-orchestrator --test install_orchestrator controlled_request_budget_comparison --locked --offline -- --ignored --nocapture
$env:YLMCL_PREFETCH_EVIDENCE = Join-Path $evidenceDir 'd4-prefetch-evidence.json'
cargo test -p ylmcl-orchestrator --test install_orchestrator controlled_prefetch_cold_cache_comparison --locked --offline -- --ignored --nocapture
```

## 真实原生窗口

脚本 `scripts/download-engine/native-task-smoke.mjs` 启动实际 Tauri/WebView、真实回环 HTTP 和文件写入，使用新建的显式 scratch 数据及 profile。现有本机版本可能被默认扫描器只读发现；验证只检查该任务拥有的实例，不删除这些外部版本。

已验证：任务接受立即收窗；暂停后 part 大小不增长；页面重载保持同一个任务；继续后真实写入恢复；取消等待 writer 并只清理任务半成品；暂停期间原生关闭等待完成；再次启动显示“待继续”；显式继续保持 task_id、更换 execution_id、attempt=2 并复用原实例；随后取消无新实例残留。截图已人工查看，任务阶段与待继续动作可见，无重复任务卡。

本地过程证据：`target/d4-native-20261110-2/`（源码与 wire 行为验证）、`target/d4-native-final/`（最终产品输入复跑）；其中 `result.json`、`native.log` 和三个 PNG 不入 Git。

复跑时先在 frontend 启动 `pnpm dev:native`，再使用已编译 debug 产物：

```text
node scripts/download-engine/native-task-smoke.mjs <native-binary> <new-absolute-scratch-directory> [CDP-port]
```

OMP 三方提供过入口盘点、恢复/前端场景和有界预取文本审查；最终恢复/重试代码复审未留可确认缺陷。OMP 会话无本仓执行工具，以上运行结果均由 leader 执行，不能算作 OMP 独立跑测。

## 完成声明边界

D1–D4 核心实现与上述受控检查已完成。实际网络字节有来源；尚无完整总量或已验证字节事实时快照返回空值，前端不造百分比。暂停状态表达暂停请求已接受，最终停止/取消由 writer 汇合确认。

D4 当前预取覆盖最终游戏计划内的已知工件与 sidecar/资产索引重叠；没有并发执行会修改客户端、库或补丁输出的安装处理器，也未扩大为多实例安装事务并行。Forge/NeoForge/Prism 等完整真实安装、启动和进世界仍属 D7 组合验收，现有适配器回归不替代这些结果。

下文单列 D5 通用链接和 D6 已交切片的证据。D6 缓冲、增量哈希、其他检查点和有限分片，以及 D7 公网、长期稳定性和整包实装验收仍待完成。候选未接收进 main，未推送、未发布；旧 Release 不变。

## D4 性能自检（2026-11-10）

生产实现仍为 `8611b64`。本次新增定向实验、诊断程序与证据，不改下载、缓存或安装生产行为。结论为：**已有确定的局部流水线收益；公网冷下载和完整整合包总耗时未建立旧版/新版对照，Rust 的语言性能优势尚不能量化，更不能宣称已充分发挥。**

### release 复测与来源预算隔离

Rust 1.99.1、Windows、AMD Ryzen 9 9955HX3D（16 核/32 逻辑处理器）；优化构建。各档 20 次、顺序交替、每次工件缓存为空。工件校验、网络字节和事务完成检查通过。

| 同一版本的预取开关 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 关闭 | 440.4 | 460.8 |
| 开启 | 283.9 | 298.9 |

P50 减少 35.5%，P95 减少 35.1%。收益与重叠一段 150 ms 的注入等待相符；这是调度优化证据，不是语言对比，也不是公网吞吐或完整玩家流程测速。fixture 共约 192 KiB，不能用于确定大文件或 CPU 上限。

原五档联合预算的 release 复跑，16 / 128 档 P50 为 898.5 / 1127.4 ms；依然混合了请求与准备窗口的变化。新增隔离实验固定全局上限和文件准备窗口为 256，只改变来源上限：

| 每来源上限（全局/准备窗口均为 256） | P50 ms | P95 ms |
| --- | ---: | ---: |
| 16 | 1072.5 | 1163.9 |
| 128 | 1121.3 | 1156.8 |

只改来源后，P50 差异缩小到约 4.4%，P95 未改善；未测置信区间，不把这个差距定为稳健收益。原“已校准来源最优值”的解释过强，应收紧为“16 是当前保守初值”。五档联合预算实验不能证明该值在真实 Auto（全局/准备窗口 256）下最优。D6 需要分别控制网络和本地工作窗口，而不是以更多并发代替本地流水线优化。

原始数据分别为 `d4-prefetch-release-self-check.json`、`d1-budget-release-self-check.json`、`origin-budget-release-self-check.json`，均在 `fixtures/download-engine/`。

### 确认的额外工作与尚待 profiling 的热点

1. **可明确消除的重复校验：非 SHA-1 热缓存。** `download/src/cache.rs:214` 先通过 `verified` 调用 `hash_file(source_algorithm)`，再调用 `hash_file(Sha1)` 检查内部内容地址；而 `storage/src/file_hash.rs:158` 第一遍已同时计算来源散列和 SHA-1。两种身份可从同一 `FileHashes` 结果检查。单独诊断使用 16 MiB SHA-512 工件、温热的 OS 页缓存、两臂各 20 次；现有两次 hash 调用的 P50 为 49.14 ms，合并检查为 34.44 ms（该校验片段减少 29.9%）。逻辑文件读取从 32 MiB 降为 16 MiB；这不是物理盘读量测量，也不是安装整体提速。本次诊断没有把修法接入产品。
2. **下载与暂存仍有多遍 I/O。** `manager.rs:1361` 逐网络 chunk 写文件，结束后全件读回校验；普通游戏工件随后复制到事务 scratch，再校验私有副本。来源非 SHA-1 的冷缓存还会经过 incoming 到 canonical 的独立复制。独立副本和最终内容校验有必要，优化方向是把复制与验证合成同一次受控读取，并保证续传/损坏/取消回归，不是直接删除验证。
3. **同步点和本地工作队列尚未完整校准。** 下载首块、周期检查点和末尾同步之后，`verify_and_publish` 还会重新打开文件并尝试同步（错误被忽略）；需要区分检查点与发布职责后再消除重复同步。编排层获取可以并行，但普通 scratch 复制/校验在单个事务循环内顺序执行。本地工作窗口尚未独立于网络预算做完整吞吐/尾延迟测量。
4. **异步边界存在阻塞操作。** `Job::record/set_phase` 在重要阶段保存记录，`save_record` 使用 `write_atomic_blocking`，部分调用持有 delivery 锁。并非逐 chunk 或逐文件落盘，但同步写入可能阻塞 executor worker 和状态投递；实际占比、锁等待和尾延迟尚未测量。应保持持久化先后关系，以串行 owner/有界 blocking 入口承接，不并发覆盖旧执行。
5. **完整整合包尚有明确串行依赖。** app 先完成包文件/覆盖内容准备，再交接游戏安装；目前 D4 主要重叠最终游戏计划中的已知工件与 sidecar/索引。安全的不可变工件准备仍有扩展空间，不能把唯一实例事务和处理器顺序误改成多个实例 writer。

诊断源码为 `scripts/download-engine/cache-read-audit.rs`，原始数据为 `fixtures/download-engine/cache-alias-read-self-check.json`。该程序只对照现有哈希调用，不绕过来源或内部身份检查。

### Rust 优势的实际使用与验证缺口

现有数据路径已使用 Rust 内的异步请求与连接复用、有界任务、固定缓冲/流式文件处理；文件内容不经过 React/IPC 搬运。解析/解压沿现有 blocking 入口，缓存和事务保持独立所有权。这些为高效实现提供基础。

当前仍有重复工作和磁盘等待，Rust 不会自动消除这些成本。此次没有其他语言同功能基线，没有完整 AppService/Tauri/UI 冷/热缓存 A/B，也没有 CPU 时间、内存峰值、实际磁盘字节、fsync 次数和队列等待的归因。因此不能给 Rust 一个相对其他语言的倍率，也不能声称网络或 SSD 已跑满。

后续性能优先级：先合并热缓存重复身份校验；再对复制/哈希/同步点和独立本地准备窗口做 release A/B；最后补完整用户流程的冷下载、热缓存、失败重试、大文件和大整合包的分阶段证据。保留既有 D5–D7 功能与终验边界。

复跑：

```powershell
# 从仓库根目录运行；可将构建目录替换成自己的短路径。
$env:CARGO_TARGET_DIR = 'C:/yl-download-audit'
$evidenceDir = (New-Item -ItemType Directory -Force -Path target).FullName
$env:YLMCL_PREFETCH_EVIDENCE = Join-Path $evidenceDir 'self-check-prefetch-release.json'
$env:YLMCL_BUDGET_EVIDENCE = Join-Path $evidenceDir 'self-check-budget-release.json'
$env:YLMCL_ORIGIN_EVIDENCE = Join-Path $evidenceDir 'self-check-origin-release.json'
cargo test --release -p ylmcl-orchestrator --test install_orchestrator controlled_ --locked --offline -- --ignored --nocapture --test-threads=1
# 上述 release 构建已产生依赖；NewScratch 必须是尚未存在的目录。
./scripts/download-engine/run-cache-read-audit.ps1 -BuildTarget $env:CARGO_TARGET_DIR -NewScratch target/new-cache-read-audit
```

本次 3 个 release 性能用例、定向 Clippy（编排层全目标）与格式检查通过；独立哈希诊断程序优化编译与运行通过。原 809 项/前端/Tauri/真实窗口证据仍绑定原 D4 生产输入，未重新宣称本轮全仓或全路径性能验收。OMP 对测量口径与热路径作了只读交叉检查；I/O 结论以对应实现为准。

## D5 通用链接（22ec1e7）

入口：原生下载任务页 → 从链接下载；CLI `tasks save-url --url <URL> --directory <DIR> --data-dir <DIR> [--sha1 <DIGEST>] [--json]`。两个壳都发同一 DownloadRecipe、观察同一 Job。支持 HTTP(S) 重定向、未知长度、Content-Disposition（含 UTF-8 文件名）、浏览系统文件夹，以及选择具体 Modrinth 版本页或 CurseForge 文件页。平台从稳定页面标识重新解析，可信内容按现有缓存复用；文件保存后由用户选择现有导入入口。项目页不猜版本，HTML、401/403 给可执行恢复提示。

原生文件保存先写所选卷上的私有暂存，再通过提交门进行不覆盖发布；用户明确取消、正常关闭和等待任务结束沿原控制。无预期校验值的直链只报告本地 SHA-1 指纹，不拼接多次响应，暂停继续或重试从头获取。带查询参数的直链只供本次执行；恢复需要重新粘贴地址，任务记录不保存该查询或 CDN 签名。平台 API 使用现有来源配置，认证密钥不传给文件请求。登录挑战及依赖任意浏览器凭据/Referer 的网站仍需在来源处理。强制杀进程可能遗留选中目录内的私有临时目录；文件已经发布而任务尚未落账时，重试仍保护已有文件，需要人工确认保存结果。

- 根 workspace 813 通过、4 忽略、0 失败；最终入口提示/文件名和 CLI 小改后，定向 App/CLI 复跑通过；最终全目标 Clippy（-D warnings）与格式检查通过。
- App 真实回环 HTTP：4 项覆盖重定向、chunked 未知长度、UTF-8 文件名、同名保护、截断/HTML/403、预期摘要匹配与拒绝、暂停重新取完整响应、取消清理、临时查询不落盘、Modrinth 精确选择/歧义拒绝和热缓存复用。
- CLI 真实回环保存与进程重开读任务通过；前端 116 通过、原生前端构建通过；独立 Tauri lib 7 通过、实际桌面程序编译通过。
- 实际 Tauri/WebView：粘贴、连点只创建一个任务、完整文件保存和验证等级、HTML 恢复操作、本地整合包选择入口、页面重载保留身份。复跑 `node scripts/download-engine/native-task-smoke.mjs <binary> <new-scratch> <port> links`（先运行 native dev server），本地证据 `target/d5-link-native-final/result.json`。
- OMP 后端、前端、审查并行完成入口解析建议、UI 接线场景、验收矩阵和提交边界复核；测试/执行均由 leader。未做真实 CurseForge 授权链、完整线上整合包安装启动世界、公网吞吐或长期稳定性测试；平台 API 文档核对不作为真实文件验收。

## D6 热缓存与暂存 I/O

生产改动：热缓存 `238a8a5`，最终同步 `9e9ae24`。最终候选的 Download、Storage、Orchestrator、App 串行测试共 589 通过、5 忽略、0 失败；对应全目标 Clippy（`-D warnings`）和 workspace 格式通过。测试复用了受控断线续传、取消和直链验证场景；本轮原生证据仍绑定 D5。

- 非 SHA-1 的热缓存从同一个 `FileHashes` 检查来源摘要和内部 SHA-1，原大小、上限与租约约束保留。新增 SHA-512 回归：外部摘要正确、内部文件名与内容 SHA-1 不一致时仍视为未命中，重新请求并修复别名，随后复用正确缓存。D4 的 16 MiB 诊断显示该校验片段 P50 为 49.14 → 34.44 ms（-29.9%），逻辑读取从两遍变一遍；不代表完整安装耗时。
- 正常下载和恢复时直接发布完整 part 共用最后一次同步；正常路径复用正在写的句柄，恢复路径打开已有 part 的可写句柄并要求同步成功。恢复依赖应用暂存目录可写；若文件被设为只读或无法同步，则报 I/O 错误，不发布。两条路径均保留长度和整件摘要校验、原子发布。首块/周期同步、暂停和取消策略保持原样。新增同尺寸坏 part 拒绝和正确完整 part 零网络发布回归；本项未量化性能收益。
- 在同一 Windows 卷上用真实 `InstallTransaction` 比较现有系统复制后校验与候选流式复制同时校验。每臂每档 20 次，顺序交替，源在热页缓存中。仅计进入事务暂存的时间，首轮两臂另做真实提交并逐字节核对结果。

| 单文件 | 系统复制后校验 P50 / P95 | 流式复制同时校验 P50 / P95 |
| --- | ---: | ---: |
| 32 KiB | 3.68 / 4.69 ms | 2.80 / 3.60 ms |
| 16 MiB | 30.00 / 43.11 ms | 40.88 / 49.84 ms |

小文件有局部收益，16 MiB 的中位耗时增加约 36.3%，因此保留当前系统复制和私有副本校验。两臂使用各自已有的暂存实现，对照包含读、写和同步差异，不能单独归因于 SHA-1 或物理磁盘。未测公网或完整安装。

复跑：`cargo test --release -p ylmcl-orchestrator --test install_orchestrator audit_verified_stage_copy --locked --offline -- --ignored --nocapture --test-threads=1`。可用 `YLMCL_STAGE_COPY_EVIDENCE` 指定绝对输出路径。80 次原始样本见 [d6-stage-copy-release.json](../fixtures/download-engine/d6-stage-copy-release.json)。

### D6 第二轮：下载体与有限 Range（01c530d）

Windows 优化构建，8 MiB 固定内容、已知 SHA-1、隔离临时目录。每臂每档 20 次，轮换次序。所有样本下载相同字节，最终逐字节验证。计时从请求到校验、同步和原子发布完成；分片包含私有文件同步、顺序拼接与整件校验。

| 回环样本 | 单流 P50 / P95 | 候选 P50 / P95 |
| --- | ---: | ---: |
| 无限速，下载体 I/O | 46.49 / 92.39 ms | 64 KiB 缓冲 58.68 / 79.59 ms；流中 SHA-1 52.77 / 82.09 ms |
| 无限速，分片对照 | 59.58 / 68.21 ms | 2 片 48.47 / 67.21 ms；4 片 39.88 / 59.79 ms |
| 每连接独立限速 | 340.13 / 348.22 ms | 2 片 196.87 / 210.44 ms；4 片 117.03 / 123.13 ms |
| 来源共享限速 | 341.29 / 346.94 ms | 2 片 356.13 / 371.78 ms；4 片 351.55 / 366.03 ms |

共享限速的所有请求按同一固定时间表发块，避免把 Windows 定时器的累计唤醒延迟误当成分片加速。该夹具强制 HTTP/1.1，每片独立请求并通过共享许可；只对比简化原型，未接生产 DownloadManager，未测 HTTP/2、生产任务间预算、异步暂停和跨执行分片恢复。流中 SHA-1 只测一种算法，未验证增量校验覆盖其余外部格式与恢复边界。

**接收决定：保留生产单流、现有写入和校验。** 缓冲和流中校验在此样本的中位数回退，不能由 P95 单独推导净收益。分片在每连接限速样本中确有收益，但在来源总限速的中位和尾部都回退；尚无真实来源上的收益识别和恢复证据，因此不接默认路径或保留第二套生产引擎。D6 已接入的热缓存单遍检查、最终发布同步和现有暂存方式保持。生产仍是 `9e9ae24`。

复跑：`cargo test --release -p ylmcl-download --test io_audit --locked --offline -- --ignored --nocapture --test-threads=1`；`YLMCL_BODY_IO_EVIDENCE` 可指定绝对输出路径。240 次原始样本见 [d6-body-ranges-release.json](../fixtures/download-engine/d6-body-ranges-release.json)。

## D7 整包验收

**验收结论：暂不接收 main。** 产品树为 `9e9ae241a4b65c554a8aa71667c2d1c913f74b2c`（`codex/leader-pack-auth`）；本轮其后只增加诊断、回归及记录。实际 CLI 为 release，桌面为独立构建的真实 Tauri/WebView。main 仍为 `a885ce6`。

| 验收项 | 实际结果 |
| --- | --- |
| 工作区与壳 | 根 workspace 串行 `--locked --offline` 815 通过、6 忽略、0 失败；全目标 Clippy（`-D warnings`）和格式通过。前端 116 通过，TypeScript/native 构建通过。独立 Tauri lib 7 通过、全目标 Clippy、格式、原生 debug 编译通过。长构建目录的一次 MSVC `LNK1104` 用独立短 target 复跑通过，未定根因。 |
| 原生任务与链接 | 真实窗口验证立即接受、暂停后停止写入、继续、取消清理、页面重载、暂停时关闭、重开显示待继续；同一任务的新执行复用实例。通用链接验证提交去重、真实文件保存、HTML 拒绝与恢复操作。 |
| 原生交互延迟 | 暂停/继续各 10 次，从 WebView 点击到 Rust 接受且按钮变化，P50 **16.0 ms**、P95 **18.3 ms**，通过 200 ms 目标。停止写入另由控制场景验证；这组延迟只代表所用受控负载。 |
| 来源隔离与恢复 | A 返回 429 / Retry-After:60，在全局只有 1 个许可时，B、C 合计 **14.74 ms** 完成校验发布，A 仅请求一次，取消后许可归还。为单次 release 定向观察。持久重试沿原已验证缓存并创建新执行、暂停跨 HTTP 超时后从有效前缀继续均有本轮回归。 |
| 原版 1.20.1 热缓存、世界 | 使用复制自旧隔离测试且经候选重新验证的缓存，短目录安装 **40.517 s**、提交 3,644 个文件（3,600 资源对象），工件下载计数 **0 B**，另有元信息请求。Java 17 实际创建单人世界，玩家加入，保存、正常退出（0），存在 `level.dat`。这是热安装记录，未做冷/热速度倍率。 |
| 公网原版冷装 | 空缓存 Official/16：Mojang 两个文件来源出现首字节超时并冷却，4 分钟实验上限时外部停止，已有 25 个缓存工件，未提交。独立空缓存 Auto/4：到 240.027 s 停止时有 587 个已校验工件，未提交。两个实验的配置不同，不能视为优化 A/B。 |
| 公网 Modrinth | [Fabulously Optimized 5.4.1](https://modrinth.com/modpack/fabulously-optimized/version/2ZbcYfCj) 具体版本页保存通过：58,960 B，来源摘要验证，SHA-1 `3be3b9159e8d5fc1d4fc48530d20758a3600087d`，2.459 s。首次导入和两次重开继续均由实验上限停止（180 / 160 / 180 s）；最后一次另为后续游戏安装准备了已验证缓存。仍是原任务的第三次执行，新进程读到 `processing_files / requires_resume`；独立按包清单复核，51 个成员已有 34 个通过大小及 SHA-512 校验。包尚未导入完成或安装。 |
| Prism / Solder | Prism 补丁夹具实际导入、热安装（38.194 s）、保留覆盖文件和补丁，补丁 JVM 参数进入实际 Java 命令行，抵达主菜单并以 0 退出。替换配置和本地库有另外的 Rust 回归。Solder 有两份回环 ZIP 的 MD5、合并顺序、Forge 声明和缺失 loader 拒绝验证；未完成公开 Solder 整包的启动或世界。 |

**中断和重试证据。** 以旧测试缓存起步，Official/8 尚缺本次索引的工件，164.467 s 时失败且未提交。原实例 Auto/4 重试完成文件准备，但 Windows 移入新 natives 目录时返回 OS error 5；该次事务中止、未宣告成功。随后在短目录以及相同长目录和原实例各自用已验证缓存提交通过，长目录用时 56.114 s、工件下载计数 0 B。拒绝访问未能复现，无法归因于路径长度，未绕过事务或修改生产逻辑。

**仍未通过的接收条件。** 公网冷安装未完成；公开整合包完整导入、安装、启动和世界、至少 3 组交错公开包 A/B、真实授权以及长时间稳定性未验证。回环改善和缓存安装耗时不足以证明公网整体速度提升。单次 natives 发布失败保留为后续复现项。

复跑入口：运行原生 dev server 后用 `node scripts/download-engine/native-task-smoke.mjs <binary> <new-scratch> <port> <controls|links|latency>`。原生 20 次样本见 [d7-native-control-latency.json](../fixtures/download-engine/d7-native-control-latency.json)。三来源回归用 `cargo test --release -p ylmcl-download --test download retry_after_blocks_only_its_origin_and_cancel_stops_the_retry --locked --offline -- --exact --nocapture`。本机日志：`target/d7-native-{controls,links,latency}/result.json`、`target/d7-public-official/`、`target/d7-verified-cache/`；另有短路径隔离目录 `C:/yl-d1/d7-{short-vanilla,cold-auto,prism-patch}/`。真实证据由 leader 跑测，OMP 后端、前端和审查分别复核分片方法、原生观察项和接收矩阵。

公网复跑用独立的数据目录、缓存和 Java 17：`instance create --version 1.20.1` 后，从 CLI 调用 `instance install --data-dir <scratch> --id <id> --cache <empty-cache> --download-source official --concurrency 16 --json`；Auto/4 单独用另一个空缓存。只有拿到提交事件后才计为安装成功。热装用新实例和经校验的缓存，记录来源、配置、文件与网络字节。Modrinth 用 D5 入口保存具体版本页，再 `instance import`；中断重开用 `tasks list` 查看持久任务、`tasks continue --data-dir <scratch> --id <task-id> --json` 继续原任务。任何外部超时都注明由实验停止，和产品明确的失败终态区分。

## D7 后的小文件一次写入

候选 `dbbffba` 为 HTTP 200 的新下载启用内存接收。条件为 1 至 64 KiB 的已知长度、SHA-1/SHA-256/SHA-512 预期摘要和空闲缓冲槽。所有运行时共 128 个槽，累积响应缓冲上限 8 MiB。其余工件及已有前缀沿流式路径。

正常收齐后按摘要校验并用现有原子文件一次写入和最终同步。暂停和可处理的传输中断会按需保存已收到的前缀，继续走现有 Range。强制终止时未落盘的在途小文件可重下，已验证缓存照常复用。

锁定依赖的全工作区串行测试 815 通过、6 忽略、0 失败。下载器全目标 Clippy 与格式通过。回环 HTTP 覆盖暂停前无续传文件、暂停后从 8 KiB 继续、校验发布和缓存复用。大文件强制中断回归使用 128 KiB 工件，保留原 Range 偏移和完整内容断言。日志位于 `target/small-download-workspace-final.log`。当前统计为正确性验证，公网整包速度仍待实测。
