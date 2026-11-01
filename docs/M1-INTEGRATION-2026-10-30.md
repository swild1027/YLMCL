# M1 集成、架构收口与实机记录

审查/实施：gpt-reviewer；日期：2026-10-30；提交基线：26309df1d17888cdb4a9450c61867018958ac789 + 本轮工作树。保留 ds-executor/gpt-executor 的实例与壳交付，在 R22 独立审查基础上修复和接合。本轮由总体审查者按用户授权实施；以下验证不是修复后的独立复核。

## 当前裁定

M1 的工程实现与本机离线功能闭环已经跑通：Windows x64、原版 1.20.1、已有 Java 17。新建真实实例 → 安装提交 → 标题 → 创建测试单人世界 → 保存并正常退出（0）→ 重开保留身份/目录/设置 → 无重装再次到标题。仍是离线内部 Alpha。

另一台目标机/干净 Windows 的运行认证、本轮新修复的独立质量复核未完成；受控启动耗时和完整 WebView 资源基准未完成。本机独立数据/WebView profile 不等于干净操作系统。M1-5 保留这些交付门，不升级为可对外发布认证。

## 架构结论与已处理问题

现有分层可继续演进，没有必要推翻内核或引入全功能插件框架。主要结构性风险来自跨模块的提交顺序、状态与资源所有权，已处理：

- durable CommittedInstall 收据活到 natives 收尾，finish 失败保留恢复证据；缺证据时保留两棵树并明确拒绝猜测，未解决 journal 前不清事务。收尾窗口与缺证据回归分别覆盖。[crates/ylmcl-storage/src/install.rs:492](../crates/ylmcl-storage/src/install.rs#L492)；[crates/ylmcl-orchestrator/src/natives.rs:526](../crates/ylmcl-orchestrator/src/natives.rs#L526)。
- 缓存租约使用内核文件锁，去掉每 blob 心跳线程和按时间抢锁。安装共享使用租约、GC 独占使用租约与逐文件锁持有到删除完成，关闭验证/暂存/删除间竞争。独立子进程持锁与被结束后的释放已实测。[crates/ylmcl-storage/src/lease.rs:13](../crates/ylmcl-storage/src/lease.rs#L13)；[crates/ylmcl-download/src/gc.rs:90](../crates/ylmcl-download/src/gc.rs#L90)。
- 暂存复制重新校验实际内容，检测同大小缓存变更；持久发布前同步数据。成功结果不能掩盖暂存损坏。
- 权威业务事实通过窄 FactSink 先记录，再进入有界、有损 UI 队列；最终失败清单从业务结果对账，成功重试不残留失败。终态与进度投递共用同步门，panic 后排空尾队列也不能越过终态。[crates/ylmcl-orchestrator/src/lib.rs:467](../crates/ylmcl-orchestrator/src/lib.rs#L467)。
- CLI 信号、GUI 与关闭使用同一取消阶段门；提交开始后拒绝新取消，关闭等待安装取消/提交终态。网络/重试/冷却/缓存等待可响应取消。[crates/ylmcl-app/src/job.rs:150](../crates/ylmcl-app/src/job.rs#L150)；[crates/ylmcl-app/src/lib.rs:397](../crates/ylmcl-app/src/lib.rs#L397)。
- canonical game_dir 的实例与旧路径入口共用锁、账本、日志目录；快速退出读取最新账本，监督者持有 Child 到退出。缺父版本明确失败。[crates/ylmcl-app/src/runtime.rs:81](../crates/ylmcl-app/src/runtime.rs#L81)。
- instance_service 从主门面拆出组合用例；instances 只管持久文件、launch 准备命令、runtime 管资源。壳没有第二套安装、实例或会话状态。[crates/ylmcl-app/src/instance_service.rs:10](../crates/ylmcl-app/src/instance_service.rs#L10)。
- Java 探测不阻塞 async 执行线程，显式选择不探测其他候选；3 秒进程探测、16 KiB 输出、主版本/架构核对；隐藏 Windows Java 控制台。缺 classpath 在 spawn 前拒绝；可选空参数按整对移除；占位符一次展开。[crates/ylmcl-app/src/launch.rs:382](../crates/ylmcl-app/src/launch.rs#L382)。
- 元数据响应上限 16 MiB，版本文档核对目录提供的 SHA-1；资产索引只由 orchestrator 获取/校验，不重复 GET。
- native 构建由 hook 强制选择真实模式，release 保留 unwind 以兑现 panic 终态。UI 已接真实实例、编辑、安装、启动、会话、日志；修复新建表单初始化时序和单实例列表大空白。[frontend/vite.config.ts:6](../frontend/vite.config.ts#L6)。

## 验证与边界

工具链：rustc 1.99.1 / Node 24.22.1 / pnpm 11.25.0；锁文件保留。当前结果：

- 根 cargo test --workspace --offline --locked -- --test-threads=1：368 passed / 0 failed / 1 ignored，24 个非空 target；忽略项原本要求 Mojang 网络。没有改 golden 或跳过失败。
- 根 cargo clippy --workspace --all-targets --offline --locked -- -D warnings、两个 workspace 的 fmt 检查通过。
- 前端 pnpm test：52 passed / 0 failed / 0 skipped；native Vite 构建通过。最后格式化前后 native dist 内容散列相同。
- 独立 Tauri cargo test --manifest-path frontend/src-tauri/Cargo.toml --offline --locked --lib：3 passed / 0 failed；pnpm native:build（锁依赖、真实模式、release）通过。
- 协作协议 node --test agents/coord.test.mjs：10 passed / 0 failed / 0 skipped；coord check 四身份登记有效。
- 早期沙箱回环 HTTP、系统临时目录的 Windows rename 限制导致测试失败；在仓库临时目录和合适权限下重跑通过，未为此削弱断言。测试日志是本地辅助产物，不纳入源码。

关键回归覆盖：终态唯一/取消/panic/晚订阅/断连恢复/饱和消费者、事务收据/natives 收尾、未知提交证据拒绝、同大小损坏、缓存并发与进程死亡、配置持久化、中文/空格路径、父版本错误、参数展开。

兼容证据沿现有 fixtures：标准 1.20.1、legacy 1.8.9 规则、较新字段/未知字段、Forge/Fabric/NeoForge/整合包继承与参数 golden。它们是解析/规划/参数层证据；本轮实际下载安装管理启动的 GUI 全链组合只有 1.20.1 + Java 17 + Windows x64。R21 其他真实样本仍按其原报告级别，不扩大宣称加载器实际支持。

## 真实操作证据

数据：target/m1-evidence/中文 空格/data；本机已有 Java 来自 target/r21-evidence/jre17。复用已有内容缓存，仍执行真实元数据/计划/校验/事务/实例写盘，不是 mock，也不算全冷网络下载压测。

- GUI 实例 i-18e34ddbb988f9f8-0，离线玩家 M1Player，UUID 0c06dcc3-ee1f-3103-b9f3-b2c06c5b21cf；显示名 M1 中文验证。
- GUI 任务 job-1793362717954-0：3665/3665，committed，观察流自然结束。
- 测试世界 YLMCL M1 Acceptance 实际进入、HUD/地形可见、保存返回标题并点击 Quit Game；首会话 PID 69776，natural_exit，exit_code 0。重开后身份/Java/目录/退出码保留，同实例直接再次到标题。
- 维修：修改 client.jar 的单字节后经 CLI 的同一 AppService 修复。files_installed=1，files_skipped=3664，bytes_downloaded=0；原客户端 SHA-256 恢复，世界 level.dat 与自建用户哨兵保持原值。
- 缺 Java 路径、真实 Java 8 启动要求 Java 17 的同实例游戏目录：均 exit 2，明确诊断，未伪造启动。
- 部分窗口由用户手动关闭，按人工操作记录，不作为产品崩溃。GUI 取消/快速失败/掉线注入的完整实机矩阵未全部重做，相应语义有回归；不要将这些测试写成全部 GUI 注入已取证。
- 主进程一次 5 秒空闲采样：工作集约 77.1 MiB，CPU 约 0.318% 整机（32 逻辑处理器）。未采到 WebView 子进程；不能把该数字当作整个应用占用或稳定性能基准。

本地截图：target/m1-evidence/screenshots/01-install-committed.png、02-title.png、03-world.png、04-exit.png、05-second-title.png。会话 JSON、维修前后 hash、日志、产物指纹在同一 evidence 目录；真实实例/Java/缓存/完整日志均忽略，不上传 GitHub。

首次 GUI 闭环产物 SHA-256：72a8227121d0bb79328cdc115b4f07ec740bf6c10f554aa2898f05969e276b98。
二次启动产物 SHA-256：3b9a603cfdf38640b4e136c7c9e062e6ee0c889446f47a442bf917e3efb60203。
终版修复产物 target/m1-evidence/ylmcl-m1-final.exe：63b841b194d4e244ec5cd11c71de39c20e0e4badd3580b47892b81a1b76f7806。终版补缺证据恢复拒绝/等待取消、控制台隐藏与panic尾队列投递门；这些最后变化已回归并构建，完整世界链证据绑定前两个产物，不能说每个中间产物都全链重测。

## 留下的维护边界

源码已加 ARCH(...) 注释：读侧旧 schema 迁移、原始库与有效 classpath 合并视图、缺 javaVersion 的 legacy 回退、历史 PID 身份、启动器退出后日志失去监督、较大的事务编排体。具体约束见 [ARCHITECTURE](ARCHITECTURE.md)。这些是后续导入/加载器/重接/日志能力的实施前置，不继续向壳或 UI 复制规则。

监督中的会话 stdout/stderr 每秒检查 8 MiB 上限；正常终态记录保留 8 份；坏记录/未知 schema/旧账本保留以诊断。启动器退出后游戏继续写继承文件不受该监督上限约束；未引入常驻服务或无界管道。未来全时日志上限必须先明确独立进程 owner。

## GitHub 整理

增加架构入口、贡献说明、换行规则及 Windows CI（Rust/前端/独立壳）；移除冗余 preview .env；本地 env、构建、WebView、测试实例均隔离。历史设计/审查和 fixture 来源仍有参考价值，保留并标成快照；没有把未跟踪交付当垃圾删掉。

源码启发式扫描未发现令牌/私钥样式或大于 10 MiB 的待发布文件；不是密钥扫描器的完全保证。未提交、推送、创建远端或替用户选择许可证。CI 已写入但未在 GitHub 运行；正式公开前由所有者确定许可证/素材再分发范围，并补目标环境和独立复核。

实现依据：[Rust File.try_lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock)、[Java 设置探测](https://docs.oracle.com/en/java/javase/17/docs/specs/man/java.html)、[checkout](https://github.com/actions/checkout)、[setup-node](https://github.com/actions/setup-node)。
