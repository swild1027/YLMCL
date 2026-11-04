# 启动器全局架构核查 · 2026-10-29

审查人：gpt-reviewer。

本次核查目的：确定最短的真实启动交付路径、模块边界和四 agent 协作方式；不重复上一份逐条代码审查，也不代替在途修复的验收。本文是带时间边界的证据快照，后续工作顺序以 ROADMAP.md 为准。

## 1. 核查基线与可信度

- 核查开始时已提交 HEAD 为 `f7af8f4`；第 16 轮业务提交为 `6f02969`。
- 工作树正在变化：storage 事务、download 缓存锁、orchestrator、contract、CLI、测试均出现未提交修改。核查中还出现 `contract/src/commands.rs`、`docs/SERVER-SUITE.md` 等新文件。
- 核查结束前已形成新提交：安全实现 `4e0e92c`、契约实现 `08c55cc`、交付说明 `78e98d0`。因此“在途”描述保留为核查过程事实，最终计划状态改为“后端已实现、待独立复审”；本轮测试快照仍是明确隔离的 f7af8f4，不混用新提交结果。
- 这些内容属于在途交付，本次没有覆盖、撤销、提交或宣称修复通过。本文注明“已提交基线”的位置，对应 `f7af8f4`；注明“工作树观察”的内容不构成稳定版本承诺。
- 用户已明确：先完成离线内部闭环，再接微软登录。离线内部里程碑不代表线上认证或完整产品发布完成。
- 用户进一步明确：架构需要职责分层和复用，必要功能不需要可拆卸化。新版计划据此将 Java/安装/账号/运行等保留为内建职责，只有服务端套件等独立发行需求采用扩展生命周期。
- 审查范围：根 workspace、六 crate 依赖与公开入口、安装/计划/契约/CLI 路径、React Gateway/store、Tauri 壳与权限配置、四 agent 记录、前端说明及服务端设计草案。

## 2. 实际验证

核查没有在正在修改的后端工作树运行全套测试，以避免将变化中的源码当作稳定验收对象。

1. 当前工作树 `cargo metadata --no-deps --offline --format-version 1` 成功，列出六个业务 crate；没有应用服务 crate。
2. `git archive f7af8f4` 导出到 `target/architecture-audit-f7af8f4/`；该快照与在途修复隔离。
3. 独立 target 目录运行快照全量离线测试，exit 101：`ring v0.17.14` 的 MSVC C 编译阶段出现 D8050，涉及 `c1.dll` 和调试记录；关闭 dev/test debug 信息后重试仍 exit 101。没有进入全量 Rust 测试验收。原因及可移植环境修复尚未确认，不能据此判断 Rust 实现测试失败。
4. 同一快照只测试 core/storage，exit 0：共 **67 passed / 0 failed / 0 ignored**，包含 10 个非空测试 target；两个文档测试 target 为 0 项。
5. 当前前端工作树 `pnpm test`，exit 0：**36 passed / 0 failed / 0 skipped**。这是 UI/mock/工具函数测试，不证明 Tauri 原生构建或真实 JVM 启动。
6. 历史 W-015/W-018 的后端 **224 passed / 0 failed / 1 ignored** 仍属于其交付基线，本次未以当前工作树重新认证。
   新 HEAD README §3.5 自报第 17 轮 **256 passed / 0 failed / 1 ignored**；这是执行者交付证据，本次未独立重跑。两份数字分别绑定其提交，不能用 256 替换本次快照的 67 项子集结果。
7. 本次未运行 Minecraft、微软认证、原生 UI、真实下载性能或服务端备份验收。

辅助日志：`target/architecture-audit-f7af8f4-test.log`、`target/architecture-audit-f7af8f4-test-nodebug.log`、`target/architecture-audit-f7af8f4-core-storage-test.log`、`target/architecture-audit-frontend-test.log`。target 为本地辅助产物，不作为唯一持久证据。

## 3. 全局判断

### G01 · 最高优先级缺口是“能启动”，不只是“能安装”

证据（已提交基线）：`crates/ylmcl-cli/src/lib.rs:75` 的 usage 只有 install；`crates/ylmcl-core/src/launch.rs:156` 提供 LaunchPlan 解析，但没有实际 Java 进程监督服务。生产源中检索 `Command::new`、`tokio::process` 未发现游戏启动实现。

证据（前端观察）：`frontend/src/lib/gateway.ts:489` 的 launchInstance 只校验实例存在；`frontend/src/components/LaunchDialog.tsx:67` 明确展示“模拟启动成功，未执行 JVM”。

结论：当前是可安装的 CLI 加可交互预览，不是可真实启动的桌面启动器。上一版路线图没有把本地 Java 验证、真实进程、实例持久化与重新启动列成可验收的主里程碑，存在功能横向增长而主线缺失的方向风险。

### G02 · 原生构建风险发现得过晚

证据：`frontend/src-tauri/Cargo.toml:8` 是独立 workspace；`:26` 起只有 tauri/fs/opener 依赖；`frontend/src-tauri/tauri.conf.json:37` 起 bundle.active 为 false。W-023 记录 Tauri 依赖未获取完成，原生构建及资源路径未验收。本次干净后端快照又遇到 ring/MSVC 构建失败。

结论：页面数量、浏览器预览、格式检查不能替代一个真实原生窗口和干净构建。环境闭环与最小原生启动属于第一道交付门禁，不能留到所有功能写完再处理。

### G03 · CLI 拥有应用流程，共享服务入口缺位

证据（已提交基线）：`crates/ylmcl-cli/src/main.rs:93` 起建立 HTTP 客户端，`:108`、`:119` 获取 manifest/version，`:149` 获取并解析 asset index，随后组装 plan、下载器和 orchestrator。`crates/ylmcl-orchestrator/src/lib.rs` 又负责 asset index hydration。

结论：Tauri 若照搬 CLI，将复制元数据获取、配置、取消和结果分支；若启动 CLI 子进程旁路，会增加第二种生命周期与错误协议。一个小型应用服务层能复用当前机制并给 CLI/Tauri 提供同一入口，无需重写下载和事务。

### G04 · 功能模型和真实协议尚未闭合

证据（基线）：`crates/ylmcl-contract/src/lib.rs:490` 有四命令枚举，但没有实际实例仓库、Java 验证和 launch 服务；`:318` 的队列仅包装 InstallEvent。

证据（工作树）：`contract/src/commands.rs` 正在增加请求/响应与状态快照，contract 已出现 outcome/JobTerminal 等改动，不能继续引用“完全不存在”作为现况。

证据（前端观察）：`frontend/src/lib/types.ts:86` 的 mode 只有 preview，`:90` 的 Gateway 包含 pause/resume、账号和资源操作；`frontend/src-tauri/src/lib.rs:3` 只注册系统插件，没有业务 invoke handler。

结论：以小范围能力协商连接已实现用例，保留展示模型到 DTO 的适配；不把全部 mock 方法一次性变成业务承诺。真正状态由 Rust 应用服务持有，UI 不再自行宣布任务成功。

### G05 · 文件安全风险是交付门禁，不是无限架构重做的理由

证据：基线 F01–F05 涉及事务恢复、路径、natives、硬链接与缓存；本轮 storage/install.rs、download/lock.rs 与 orchestrator 均在修改。代码变化只能证明实现正在进行，不能证明故障恢复、GC 并发和跨卷行为已经安全。

结论：这些风险在真实写盘/发布前有明确门禁；与此同时，DTO、原生壳、实例展示和进程模块可以在约定接口后推进。共享缓存与并发安装未通过时，可显式限制能力，不必把所有高级并发功能都作为离线最小版的前置条件。限制本身需要测试，不能掩盖默认路径的数据破坏问题。

新提交的两项集成前复核点（静态观察，尚未重新运行对抗探针）：
- P1，F03 未足以关闭：`4e0e92c` 的 orchestrator/lib.rs 在 stage_json 前调用 publish_natives；该函数成功后立即删除 previous 目录（当前约 :2017 起）。随后的 marker/commit 失败没有相同恢复句柄。整目录替换比边解压边覆盖更好，但不能代替整个安装的失败回滚。
- P1，共享模式的 F05 未足以关闭：`download/src/lock.rs:39–45,85–92,130–137,157–160` 依据 mtime 判过期、删除锁并在 Drop 按路径删除，没有证明旧 owner 已退出或确认仍持有同一锁实例。长任务/休眠超过阈值时需验证接管及旧 owner Drop 对新锁的影响；GC 的检查与删除也需互斥证据。未验收前可限制跨进程共享缓存能力。

### G06 · 状态所有权和游戏进程生命周期缺失

证据：`frontend/src/lib/gateway.ts:280` 起以 localStorage 实现预览持久化；`frontend/src/lib/store.ts:53` 明确依赖 mock Gateway。`crates/ylmcl-download/src/manager.rs:38` 的 CancelToken 只有原子标志；基线 orchestrator 在安装入口 reset 共享 AbortHandle。

结论：多任务实例身份、任务终态和 Java 进程身份需要分开建模。安装 committed 不等于游戏 running；进程 spawn 成功不等于进入游戏；重开启动器不能从旧 JSON 假装恢复了一个活跃任务。

### G07 · 现有分层值得保留，模块化不等于立刻增加 crate/守护进程

证据：Cargo metadata 确认 core 基本独立，storage 不依赖 HTTP/UI，download 依赖 storage，orchestrator 依赖 core/download/storage，contract 与 CLI 位于上层。

边界瑕疵：`core/src/launch.rs:308` 起直接读 legacy 文件；`core/src/arguments.rs:140,288` 自建规则环境；`launch.rs:111` 过滤 classpath 后未更新已展开 JVM 参数。它们需要在实际启动路径解决或明确限制，不需要为此先重写全部迁移代码。

结论：先增加一个承载实际用例的 ylmcl-app；Java、实例、进程作为其内聚模块。真实第二个消费者出现后，再抽出独立 runtime 模块/crate。模块接口与数据所有权比文件夹数量更重要。

用户补充后的约束：这里的“模块”指代码职责组织，不等于插件。单一实现可直接调用具体类型，不为内建核心引入注册中心、动态加载或逐功能 IPC；实际能够共用的原语优先直接复用。

### G08 · 服务端草案需服从当前主线与默认包隔离

证据：`core/src/install_plan.rs:205` 的客户端 InstallPlan 绑定 client/assets/natives。新出现的 `docs/SERVER-SUITE.md` 是设计草案，其中同时存在“vanilla/Paper 首版”和分阶段先 vanilla 的口径，以及把 ServerInstallPlan 放 core 或套件私有的未决项。

结论：保留已有草案，不重复另写一套服务端设计。路线图冻结顺序为客户端离线闭环 → 微软认证 → 官方服务端套件；服务端私有计划留在套件，基础原语按需共享。不存在默认客户端依赖服务端业务的隐式路径。完整扩展平台、在线备份和任意热插拔不作为客户端 MVP 前置。

### G09 · 协作记录丰富，但缺少唯一的当前交付状态

证据：共享日志包含历史撞号、测试计数更正与过时未决列表；agents README §4 仍指向早期未决项，不能作为最新关闭状态。新增 `agents/server-designer/` 属于补充设计产物，并不自动改变四个主 agent 的决策责任。

结论：路线图作为唯一当前计划，审查报告作为快照，LOG/NOTES 保留历史；每个交付切片标注 owner、reviewer、输入接口、验收与提交。四个固定代号按切片明确职责，不固定为永久角色；不要求每个小改动四人重复审批，也不允许两名实施者同时写同一接口文件。核查结束时 agents/README.md 已新增 H-010，本计划已同步该边界。

## 4. 本轮结论与调整

1. 最小成功重新定义为 Windows x64 的一个原版离线真实启动闭环；候选验收版本固定 1.20.1，Java 17 由用户选择现有本地路径，作为计划默认值，尚未真机认证。
2. 关键路径变为可复现构建/安全默认路径 → 应用服务与单一状态 → 原生真实安装 → Java/进程启动 → 重开与失败恢复；微软认证随后交付。
3. 旧第 17 轮卡中与安全/契约有关的验收继续有效，在途实现先完成并复审；新计划调整后续依赖和里程碑，不撤销在途代码、不要求重做。
4. 皮肤精度、主题扩展、极限下载并发、通用插件平台保留需求；在最小闭环完成前不再占用关键路径。
5. 本次只修改架构核查与计划记录，没有修复业务实现；67 项快照测试和 36 项前端测试不能替代原生全链路验收。

## 5. 技术依据

- Tauri 的命令与 Channel 是宿主适配机制；选定方案为 Rust 应用服务直接接壳，见 [Tauri 调用 Rust 文档](https://v2.tauri.app/develop/calling-rust/)。
- 窗口权限与后端资源范围分别约束，不能仅依靠前端隐藏按钮，见 [Tauri capabilities 文档](https://v2.tauri.app/security/capabilities/)。
- 子进程句柄 drop 与取消不是同一回事，运行生命周期需要明确拥有者，见 [Tokio process 文档](https://docs.rs/tokio/latest/tokio/process/index.html)。

以上为本轮查阅的官方资料；落地时以实际锁定依赖版本验证行为。
