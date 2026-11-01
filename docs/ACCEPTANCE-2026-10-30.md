# 前后端总体验收与工作区整理

审查人：gpt-reviewer。日期：2026-10-30（Asia/Shanghai）。
代码基线：dcb31d0；审查开始时已有未提交的协作记录、ROADMAP、审查文档和 .gitignore 改动，均保留。本轮仅修改文档/入口并清理明确的一次性本地产物，不修改生产代码、测试、锁文件或 fixtures，不替其他 agent 提交。

结论：架构主线可以继续复用，工程已进入“共享业务服务与原生接合”阶段；R20 不能通过完整 GUI 安装或 M1 最终验收。全量测试通过，但仍有跨层提交证据、订阅生命周期、取消可用性和背压语义缺口。无需重做启动器架构或新增插件框架。

## 1. 可接续的成果

- `ylmcl-app` 成为真实用例入口，CLI 与壳直接共用。`crates/ylmcl-app/src/lib.rs:172`、`:179`、`:185` 提供版本、启动、安装；`frontend/src-tauri/src/service.rs:13` 起为薄命令适配。未通过 CLI 子进程桥接，也未在页面复制安装算法。
- 安装任务持有自身取消、进度与结果；业务完成不依赖消费者在线。pipeline 的 panic 转为失败结果；状态/等待可查询内存保留的结果。证据：`crates/ylmcl-app/src/lib.rs:224`、`:238`、`:271`、`:289`，`crates/ylmcl-app/src/job.rs:104`、`:110`。
- prepare 取消、显式背压 flush/retry、广播 lag 提示和共享事件序列化已落地。业务 `Finished` 从安装队列外发出，不能把中间事件丢弃直接解释为业务安装失败。证据：`crates/ylmcl-app/src/install.rs:321`、`:377`，`crates/ylmcl-app/src/job.rs:131`；四命令 DTO 继续复用现有契约。
- natives 日志增加目标父目录/派生兄弟名校验；提交判据移向 storage 查询。与 R19 相比已消除“只按 marker 内容猜提交”的主设计，但提交证据的存续时间仍有 A01 问题。证据：`crates/ylmcl-orchestrator/src/natives.rs:424`、`:520`。
- 前端 preview/native 只有一个选择入口，native 不静默回退演示；正式页面缺少真实仓库时明确不可用。证据：`frontend/src/lib/runtimeGateway.ts:4`、`frontend/src/lib/tauriGateway.ts:101`。
- CLI 已有 Java 选择、主版本探测、直接起进程、等待与退出报告。它是后续 GUI 可复用的实现；当前不能据此宣布实例运行管理、标题/世界识别或 M1 完成。

## 2. 开放问题与最小边界

以下为本轮代码证据；未执行实际 kill/GUI 竞态注入的条目明确写出验证边界。级别针对现有开放能力，阶段状态见 ROADMAP。

### A01 · P1 · 提交真相被提前删除，natives 恢复会回滚已提交安装

位置：`crates/ylmcl-storage/src/install.rs:557`、`:559`、`:691`；`crates/ylmcl-orchestrator/src/lib.rs:815`、`:832`；`crates/ylmcl-orchestrator/src/natives.rs:520`、`:535`。

行为证据：storage 先持久化 Committed，随后 cleanup 删除含 manifest 的 staging 目录，再返回；orchestrator 此后才执行 natives journal.finish。若进程死在这两步之间，或 finish 因 IO 失败而留日志，下次 `transaction_commit_state` 返回 None。natives 将 None 和 Uncommitted 一并判为 false，恢复旧 natives；首次安装则可能删除新 natives。此时版本文件和 marker 已经提交，得到混合实例。

判定：提交判据集中到 storage 是正确方向，但没有保证证据活到全部参与者收尾。最小修复边界是事务收尾与 natives 收尾的持久确认/清理顺序；None 不能作为“未提交”的充分证据。无需第二套提交判据。当前是确定的调用顺序证据，未做进程 kill 实测；现有全绿不覆盖“真实 commit 清理后、natives finish 前”的组合窗口。

### A02 · P1 · 启动后订阅可能永远等不到终态

位置：`frontend/src/components/NativeConnection.tsx:105`、`:112`、`:117`；`frontend/src-tauri/src/service.rs:55`、`:57`；`crates/ylmcl-app/src/lib.rs:302`。

行为证据：页面先 start_install，再 await status，最后才 subscribe_job；后端只新建 broadcast receiver 并等待未来事件，没有初始 status/wait 对账。未知版本、网络快速失败或已有缓存的短任务可在订阅前结束。此后没有重播 Finished，订阅命令持续等待。未知 job_id 也未经查证就进入等待。页面退出后，后端仅在后续 send 失败时察觉，不构成即时退订。

最小边界：仍用现有 job_id/状态/结果接口建立无丢失的订阅与终态恢复，并定义未知任务、重订阅、页面退出的结束条件。不能只在前端把两次调用顺序调近；需要覆盖“已经完成”和“检查期间完成”。本轮静态复核，未在真实窗口注入竞态。

### A03 · P1 · UI 把事件流生命周期当作命令 busy，运行中无法取消

位置：`frontend/src/components/NativeConnection.tsx:35`、`:117`、`:143`、`:150`；`frontend/src/lib/tauriGateway.ts:89` 起的 subscribeJob 适配。

行为证据：run 在 action 全部结束前保持 busy=true；安装 action await subscribeJob，而该 Promise 到终态/断开才结束。查询与取消按钮都 disabled={busy || !jobId}。因此正常长安装也无法从本页发出取消；遇到 A02 还会持续锁住操作。后端有 cancel 并不等于用户能在运行中调用。

最小边界：短命令提交与长订阅分别拥有生命周期，取消命令运行中可达，Finished 同步可见状态。属于 ds-reviewer 局部质量复核入口，本报告只保留影响最终验收的行为。

### A04 · P2 · 上游队列丢弃业务事实，快照并非权威进度

位置：`crates/ylmcl-orchestrator/src/lib.rs:446`、`:451`、`:621`；`crates/ylmcl-app/src/install.rs:282`、`:407`；`crates/ylmcl-app/src/job.rs:74`；`crates/ylmcl-contract/src/lib.rs:834`。

行为证据：offer_progress 对所有 InstallEvent 使用 try_send，满时一律丢弃并计数；Job::record 在该有损队列之后才更新进度。Planned/FileStaged/FileSkipped 丢失时，status 可无 total 或少计 completed。FileFailed 等失败事实也可丢，CommandError 只保留 error.to_string 的汇总，不能恢复完整失败文件。现有 `install.rs:528` 饱和测试明确证明 500 个 staged 事件只接受容量 8，未把此丢失接到 status 精确性验证。

判定：内存有界已达成，精确快照/可恢复错误事实尚未达成；业务最终成功/失败仍有独立结果通道，不受这条中间队列直接决定。最小边界是先记录权威计数/必要事实，再做展示采样，并为不可丢的控制事实保留可靠路径或可查询结果。没有必要改造为通用消息总线。

### A05 · P1（共享缓存开放边界）· 单任务闸门不能隔离多个进程

位置：`crates/ylmcl-download/src/lock.rs:19`、`:38`、`:86`、`:157`；`crates/ylmcl-download/src/gc.rs:87`、`:115`；`frontend/src-tauri/src/lib.rs:45` 的统一 cache 设置。

行为证据：缓存仍用 mtime 超时接管及 Drop 按路径删除；GC 仍先查锁后删除。R17 独立探针已有存活 owner 被接管、旧 owner 删除新锁、活动 blob 被 GC 删除的结果，见 `agents/LOG.md` W-028。相关机制在当前源码中仍存在；本轮未重跑这些局部探针。每个 AppService 只限一个任务，但多个桌面进程/CLI 在不同实例目录下可共用缓存，不受同一实例锁约束。

最小边界：修复锁所有权和 GC 互斥，或在实际运行入口强制隔离/禁止未经验证的跨进程缓存共享。仅在文档写“单任务”不足以关闭风险。此项沿用既有问题，不视为 R20 新引入。

### A06 · P2 · 后端有界，前端展示仍无界增长

位置：`frontend/src/components/NativeConnection.tsx:22`、`:118`、`:183` 起的事件列表。

行为证据：每个 Channel 消息都复制追加到 events，随后把全部元素渲染为 li，没有环形上限、分页或清理。合并窗口减少瞬时速率，无法限制长任务累计量；后端队列有界不等于端到端有界。

最小边界：保留固定上限的可见事件/摘要，退出页面时释放订阅；业务结果通过快照/终态保留，不靠完整渲染历史。局部回归归 ds-reviewer 工作面，无需全局 UI 重做。

## 3. 本轮独立验证

所有命令针对工作区 dcb31d0 代码；产品源码未修改。根 Rust workspace 与独立 Tauri workspace 分开检查。

- 根 `cargo test --workspace --offline --locked -- --test-threads=1`：306 passed / 0 failed / 1 ignored，21 个非空 target；doc-test 空 target 不计入 21。ignored 仍是 real_mojang_plan_smoke。
- `cargo clippy --workspace --all-targets --offline --locked -- -D warnings`：exit 0。
- 根 `cargo fmt --all -- --check` 与壳 `cargo fmt --manifest-path frontend/src-tauri/Cargo.toml -- --check`：均 exit 0。
- `frontend/` 下 `pnpm test`：39 passed / 0 failed / 0 skipped。
- preview 与显式 VITE_GATEWAY_MODE=native 的 `pnpm run build`：均 exit 0。
- `cargo check --manifest-path frontend/src-tauri/Cargo.toml --offline --locked`：exit 0。

环境边界：首次 Rust 测试和 shell check 在 ring 的 MSVC 编译阶段 D8050 失败，没有执行成测试。设置工作区 TMP/TEMP，并临时关闭 dev/test 调试信息后重跑成功；恢复步骤见 NATIVE-RUNBOOK，不把环境失败报成 Rust 断言失败，也不据此宣称带调试信息的 dev 窗口已通过。

本地辅助日志在 `target/acceptance-2026-10-30-*`，关键结果已固化在本文，不依赖忽略目录作为唯一证据。本轮未重新进行联网完整安装、release 链接/打包、实际原生窗口运行、游戏标题/世界或断连压力测试。R19 的成功窗口证据不能代替 R20 Channel 行为验证。

## 4. 当前工程进度

- 基础计划、事务、下载、安装编排：已有可复用实现与回归，安全收口仍受 A01/A05 阻塞。
- 应用服务与 CLI：真实安装、单任务状态/取消、Java/进程启动已经实现；任务仅内存保留，不能承诺重启可查询。
- React/Tauri：预览和原生窗口基线已建立；四命令和事件流已接线，原生诊断页可写真实安装请求，A02–A04/A06 尚未收口。
- 用户最小闭环：未完成。缺真实实例/离线身份持久化、重开恢复、GUI 运行入口与同一组合的标题→测试世界→退出→再次启动证据。
- 微软登录、自动更新、服务端独立套件、自动备份：保留需求，尚不属于已交付能力；演示按钮不能作为完成证据。

推进顺序保留在 ROADMAP §2/§7。本轮没有扩写总体方向，也没有生成执行指挥卡。

## 5. 文件整理与清理结果

- 新增根 AGENTS.md：明确最小阅读集、分层改动入口、真实/演示和两个 workspace 的验收边界；历史/生成目录不进入默认 AI 上下文。
- 根 README 缩为工程入口；原 R20 README 的详细开发史、逐文件索引、测试地图和迁移说明保留于 `docs/archive/ENGINEERING-R20-SNAPSHOT.md`，标明交付快照而非现行状态，修正归档内相对链接。
- ROADMAP 更新到 R20 实况；前端 README 与 NATIVE-RUNBOOK 区分 R19 真机证据与 R20 接线，去掉“已接 Channel”与“完全没有业务连接”同时成立的歧义。
- 从 target 精确删除 18 个本地文件，共 94,892,833 bytes（约 90.5 MiB）：12 个一次性补丁/追加脚本和提交消息，4 个可重建的探针 exe/pdb，2 个重复源码导出 zip。完整清理清单在本地 `target/cleanup-2026-10-30.json`；没有递归删目录。
- 本轮生成的 2 份前端检查日志移入 target，与源码入口分离。
- 保留产品源码、全部测试/fixtures/锁文件、历史审查/协作记录、探针源码与日志、皮肤资源来源、`.taste-skill` 取证资料、构建缓存和真实测试实例。旧任务目录仅作为来源说明，不擅自重归属。它们有参考或复现价值，不符合删除条件。

## 6. 结构自检

- 耦合方向：保留两入口共享 app 的实现；本轮没有新增业务依赖、第二套 DTO 或绕过 app 的路径。
- 内聚与所有权：主要残留集中在跨层资源生命周期——提交证据活多久、订阅何时开始/结束、事实在哪一层采样；问题能定位到现有职责边界，无需大重构。
- 重复知识：ROADMAP 保持唯一当前计划，日期报告保存证据；历史快照退出默认阅读路径。内建功能依然要求局部维护、更新和验证能力。
