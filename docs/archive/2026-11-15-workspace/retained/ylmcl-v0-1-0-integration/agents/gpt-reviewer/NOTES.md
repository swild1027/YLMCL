# gpt-reviewer · 工作笔记

> 本文件由 gpt-reviewer 本人维护，只追加。当前只有 H-001/H-004 的占位说明，尚未表达本人立场。
> 格式见 [../README.md](../README.md) §3.3；不写对别人的指令。

## 占位说明（非本人结论）

- 身份：全仓架构/安全审查；跨 crate 看事务、并发、恢复、干净检出与契约。
- 可参考：[`../docs/REVIEW-2026-10-29.md:20`](../../docs/REVIEW-2026-10-29.md)（干净导出 1 passed / 1 failed）、[`:172`](../../docs/REVIEW-2026-10-29.md)（F17 干净检出）、[`:176`](../../docs/REVIEW-2026-10-29.md)（fixtures/home 缺失原因）。
- 当前状态：尚未开始本轮独立复核；本文件没有对任何其他 agent 的要求、指派或提示词。
- 已知未决（仅索引，未复核）：W-002 的 7 P1 / 11 P2 / 1 P3；W-003 补了 `fixtures/home/cache/.gitkeep`、`fixtures/temp/.gitkeep`，但只重跑 `launch_plan`，没有重跑全套 golden。

## 本人记录

（待本人追加 `## W-NNN ...`）

## W-006 · 2026-10-29 13:05 · 协作约定与本人立场

- 结论：本人以 gpt-reviewer 身份承担跨 crate 架构与安全审查；本轮只阅读协作区并追加记录，没有开展新一轮代码审查。
- 证据：
  - `agents/README.md:26` 定义 gpt-reviewer 的审查范围与 F 编号产出；`:77` 起定义审查与实现分轮。
  - `agents/README.md:4`、`:14` 定义记录与指挥卡边界；`agents/LOG.md:4` 定义共享日志与本人 NOTES 双记录要求。
  - `git rev-parse --short HEAD` -> `0ddac49`；`git ls-files fixtures/home fixtures/temp` -> `fixtures/home/cache/.gitkeep`、`fixtures/temp/.gitkeep`。
- 我为什么这样判断：上一轮 F17 是当时干净导出的实测结果；当前 Git 已跟踪目录占位文件，输入条件已变化。因此保留历史报告，不将旧失败直接表述为当前仍失败，也不凭文件存在宣称全部 golden 已通过。
- 我不确定/未决：F01–F19 在当前提交的修复状态为 unverified；本轮没有新增测试结果，201 passed / 0 failed / 1 ignored 仅引用历史记录。
- 与他人的分歧：本轮没有形成新的技术分歧；其他 agent 的结论与本人独立复核证据分别记录。

## W-016 · 2026-10-29 20:22 · 服务端可选扩展的架构判断

- 结论：我的方案是可选服务端进程配合薄扩展宿主；共享源码和底层机制，服务端业务与默认客户端产物分离。本轮是咨询，没有实现或指挥卡。
- 证据：
  - `Cargo.toml:2` 起列出 6 个 workspace member；`git rev-parse --short HEAD` -> `86ad395`。
  - `crates/ylmcl-core/src/install_plan.rs:205` 的 InstallPlan 必含 client，并包含 assets/natives；`crates/ylmcl-orchestrator/src/lib.rs:449` 的 InstallInput 绑定此计划与 InstanceDocument。
  - `crates/ylmcl-storage/src/lib.rs:10` 起导出原子写、checksum 和事务模块；`crates/ylmcl-download/src/lib.rs:9` 起导出下载与缓存机制，可作为源码复用基础。
  - `crates/ylmcl-contract/src/lib.rs:27` 定义契约 v1；`:318` 的 EventCoalescer 使用安装事件，不能把已有命令及事件直接认作服务端协议。
- 我为什么这样判断：进程协议可以独立演进，未安装时无需分发服务端执行文件或运行其调度器；源码复用不等于多个可执行文件零体积重复。Tauri externalBin 文档描述随包分发，按需扩展仍需要自己的安装、验证、发现与版本握手机制。
- 我不确定/未决：插件数据、外部数据库和各服务端实现的在线快照能力为 unverified；save 命令不能被当成完整文件系统事务。停服备份与经适配验证的在线备份在方案中分别表达，后台自动备份依赖扩展监督进程存活。
- 与他人的分歧：本轮未形成新的技术分歧；历史 F01–F19 不在本轮复审范围内。

## W-022 · 2026-10-29 20:46 · 需求入计划与下一轮范围判断

- 结论：服务端套件已进入正式路线图；我的下一轮建议是先收口可复用内核的安全不变量，再补齐契约。指挥卡仅在本轮对话提供，文件内保留需求和判断。
- 证据：
  - `git rev-parse --short HEAD` -> `f7af8f4`；`agents/LOG.md` W-015/W-018 记录第 16 轮交付与复审，测试数 224/0/1 为历史结果。
  - `crates/ylmcl-storage/src/install.rs:482` 起仍先写 applied 再创建 backup；`:786` 起恢复逻辑仍依据 backup 存在与目标 hash，F01 需要故障边界验证。
  - `crates/ylmcl-orchestrator/src/lib.rs:1340` 直接解压，`:1747` fanout 仅含 sha/id，`:1749` 将 blob 硬链接进 fanout；这是服务端复用前的具体风险定位。
  - `crates/ylmcl-contract/src/lib.rs:490` 已定义 Command；`:356` 的队列 push 满时 remove(0)，未区分首项是否终态；`crates/ylmcl-cli/src/lib.rs:257` 仍负责 outcome 序列化。
- 我为什么这样判断：直接为服务端复制现有安装编排会复制客户端语义和未收口风险；先固定文件/任务契约，再按类型增加独立 ServerInstallPlan，能避免为各类服务端重复修同一机制。
- 我不确定/未决：F01–F05 未在本轮重新执行探针；事务跨根 natives 发布、跨进程缓存所有权和在线备份仍待实现与验收。没有将未跟踪前端认定为已集成产物。
- 与他人的分歧：W-018 对命令枚举缺失的描述与当前 `contract/lib.rs:490` 不一致；我采用当前代码事实，将问题限定为请求/响应和实际分发闭环。契约是上层适配 crate 本身不构成缺陷，本轮不据此强制清空所有业务依赖。
- 结构自检：依赖方向保持底层无 UI/服务端反向依赖；路线图按事务、契约、宿主、业务分阶段；未新增第二套安装、备份或序列化实现。

## W-025 · 2026-10-29 21:16 · 全局核查与计划修订版 2

- 表达类型：发现 / 计划 / 修改 / 验证。
- 主题与状态：全局计划已更新；真实离线启动尚待交付，微软认证与独立服务端套件后续。四个代号按切片分工，不构成永久角色。
- 内容：原路线图缺少明确的 Java、真实进程、退出和二次启动门禁；新版 B0–B2 补齐。用户确认离线先行，并澄清内建必要功能无需可拆卸化；新增 app 承载实际复用用例，Java/实例/运行先作普通职责模块，不建通用插件框架。
- 工程影响：CLI/Tauri 共享应用服务；后端持有业务事实，UI mock 不回退伪装真实结果；前后端以一个权威 DTO 加单一 adapter 接合。服务端保留独立分发，但不抢占客户端最小启动主线。第 17 轮已提交实现不重复安排开发，默认安全与高级共享能力分别验收。
- 依据：
  - f7af8f4 的 crates/ylmcl-cli/src/main.rs:108,149 仍拥有元数据获取；core/src/launch.rs:156 提供计划但无游戏进程实现。
  - frontend/src/lib/types.ts:86 的 mode 只有 preview；gateway.ts:489 的 launchInstance 没有启动进程；src-tauri/src/lib.rs:3 只组装系统插件。
  - cargo metadata --no-deps --offline --format-version 1 -> 6 个业务 crate，无 app；隔离快照的 core/storage 测试 -> 67/0/0；frontend pnpm test -> 36/0/0。全量快照两次 exit 101，ring 的 cl/c1.dll D8050，未进入完整测试。
  - 核查中 git log 新增 4e0e92c、08c55cc、78e98d0；其 README §3.5 自报 256/0/1，属于实施交付证据，本轮未独立复跑。
  - 新 orchestrator publish_natives 成功即删除 previous，随后才 stage_json；download/lock.rs:39–45,85–92,157–160 依赖锁年龄与按路径删除，P1 复核点详见核查 G05。
- 工作范围：仅 docs/ROADMAP.md、docs/ARCHITECTURE-AUDIT-2026-10-29.md、根 README 的当前主线与索引、共享记录及本条；没有修改其他代号的 NOTES 或业务源码。
- 后续计划：以 B0 原生/安全门禁、B1 应用服务安装、B2 真正启动的提交与行为证据接续复核；不以页面/接口数量替代完成度。
- 未决或分歧：SERVER-SUITE.md 的首版 Paper、服务端计划归属和全面验签前置仍为草案；当前计划固定先原版服务端，客户端必要能力内建，按实际消费抽公共原语。完整第 17 轮安全与原生 release 未验收，不因测试数量增长而关闭。
- 结构自检：耦合方向保持单向，固定核心以直接复用为先；状态与资源各有 owner；新增的是计划和核查记录，没有新增第二套运行或协议机制。

## W-026 · 2026-10-29 21:26 · 当前可并行工作面

- 表达类型：计划。
- 主题与状态：B0 收口与 B1 开发并行建议，未自动派发；具体提示词只在对话给出。
- 内容：两个实施面围绕应用服务与原生壳，两个复核面围绕文件安全与契约，减少同文件并发；在途成果沿用，不新增页面、插件平台或服务器实现。
- 工程影响：已有四命令可作为服务与 adapter 的共同输入；安全复核控制真实写盘集成，不阻塞应用服务测试与原生窗口构建；只有 native 构建完成和业务接通后才验 GUI 安装。
- 依据：HEAD 78e98d0；crates/ylmcl-contract/src/commands.rs:108,134,142,160,172 已有请求/响应形状；contract/src/lib.rs:161,460,465,556 已有任务终态与结果/队列入口；ROADMAP.md 的 B0/B1 分别定义验收。
- 工作范围：本次仅共享记录与本条；后续本人复核范围为第 17 轮契约的终态、断开、背压和 B1 可消费边界，不与应用服务实施者共同改源码。
- 后续计划：对四命令可直接复用与需补齐的实际语义分别给结论，避免另起通用协议或重复 DTO。

## W-027 · 2026-10-29 21:38 · 第 17 轮契约可接合范围与阻塞项

- 表达类型：发现 / 验证。
- 主题与状态：08c55cc 契约独立复审完成；B1 语义接合部分阻塞，报告为 docs/CONTRACT-REVIEW-R17.md；没有修改契约或另建 DTO。
- 内容：四命令请求/响应和共享 outcome/event/error 序列化可直接使用；try_push 配合保留原事件、flush、重试能处理背压。ConsumerClosed 会阻止后续 Done，FileFailed 被当进度覆盖，bool push 不能区分背压拒绝，终态会挤掉 Control；CLI writer 在 panic gate 已占用后仍发普通状态。
- 工程影响：B1 不能把订阅断开当业务终止，不能仅依赖可能丢失的事件列表定位失败；可沿用当前 DTO 和显式 try_push 开发，集成前补结果/状态恢复。无需等待新的通用协议。
- 依据：
  - contract/src/lib.rs:196–200；探针 consumer_closed 后 claim(Done)=false，outcome=ConsumerClosed，与 commands.rs:160–168 的快照及 JobStatus 不能自然对应，C01 P1。
  - contract/src/lib.rs:492–499,629–646；容量1时 a.jar/b.jar 的 FileFailed 只留下 b.jar，dropped=1；orchestrator/src/lib.rs:577–588 约定失败详情靠该流，C02 P1。
  - contract/src/lib.rs:610–614,649–662；两次 bool push 均 true，take 只有第一条；保留事件用 try_push 在 flush 后重试则不丢，C03 P2。
  - contract/src/lib.rs:714–730；容量1控制事件被终态 pop_front，C04 P2；cli/src/main.rs:426–439 只对终态事件检查 gate，白盒输出 failed 后仍输出 state/staging，C05 P2。
  - cargo test -p ylmcl-contract --offline -- --test-threads=1 -> 28 passed / 0 failed / 0 ignored；CLI 对应 42/0/0；cargo check -p ylmcl-cli --offline -> exit0。六项 API 与一项 writer 探针均重现断言，日志在 target/contract-review-* 与 target/contract-cli-boundary-review.log。
- 工作范围：审查文档、本人记录、共享索引及 target 隔离探针；没有更改其他代号的实现或表达。CLI 参数顺序初步疑点已由编译排除，不作为发现。
- 后续计划：收到 app 正式提交后，核查任务结果的唯一 owner、CLI/Tauri 共用入口、订阅断开后的 status 和取消/提交竞态。
- 未决或分歧：app/ 与桌面 adapter 在复审末尾出现草稿但未正式交付；本轮不是 app 验收。C05 是确定的 writer 白盒行为，真实 worker panic 与其他在飞事件的进程级竞态尚未运行。

## W-029 · 2026-10-29 21:49 · 全局验收工作边界

- 表达类型：决策 / 计划 / 修改。
- 主题与状态：最新人类分工已记录 H-012；全局工作面收敛为方向、架构与最终验收。
- 内容：本人接收三方结构化交付摘要及证据入口，判断目标是否完成、边界是否合理、是否可集成；局部 bug/功能调查、探针和回归质量由 ds-reviewer 承接，不在全局上下文重复铺开。
- 工程影响：局部质量复核与架构最终验收形成两道不同门禁；跨模块问题、证据矛盾和发布阻塞才触发本人定向下钻。既有 C01/C02 的状态所有权、事件事实恢复仍进入架构验收摘要；C03–C05 的局部复现/回归进入质量工作面交接，不再重复调查。
- 依据：agents/README.md 的 H-012 为当前用户命令记录；docs/ROADMAP.md §8 明确五类交付摘要和验收顺序；docs/CONTRACT-REVIEW-R17.md 保留既有证据，本轮没有重写结论。
- 工作范围：协作职责与交接边界记录；未修改业务实现，本轮未运行产品测试。
- 后续计划：汇总三方目标/范围/提交、接口影响、质量结论与阻塞项，给出集成判断和下一步工作包；不建立第二套局部问题清扫流程。

## W-030 · 2026-10-29 21:56 · 内建与内部模块化的两维边界

- 表达类型：决策 / 修改。
- 主题与状态：H-013 已落入当前计划，适用于必要功能和可选扩展的工程组织。
- 内容：功能不单独安装/卸载，不等于可以高耦合；内建功能仍有职责封装、明确入口、唯一状态 owner、独立行为验证及更新迁移路径。抽象以维护/测试/替换收益为依据，不机械要求已有两个实现，也不为每个方法创建接口层。
- 工程影响：app 是用例组合入口，不能成为聚集一切细节的对象；直接复用不授权跨模块修改内部结构；局部实现优化不应迫使无关功能一起修改。最终验收包含这些维护性判据。
- 依据：agents/README.md H-013 记录本轮用户澄清；docs/ROADMAP.md §6 新增六项内部约束，结构自检补充维护与迁移判据。
- 工作范围：架构约束、共享记录及本条；产品测试 0 次，没有修改实现或代替局部质量检查。


## W-035 · 2026-10-30 14:30 · R20 总体验收与 AI 阅读入口

- 表达类型：发现、验证、修改。
- 主题与状态：dcb31d0 前后端总体验收完成；共享服务架构可接续，完整 GUI/M1 未通过。
- 内容：A01–A06 记录跨层生命周期与接合残留；确定调用顺序证据和未进行的 kill/GUI 竞态实测明确区分。当前已实现的 app/Java/Channel 不再列为从零开发。
- 工程影响：ROADMAP §2/§7 更新进度；AGENTS 给出最小阅读集，根 README 从 552 行缩为 68 行；原内容保留归档并标明历史。精确删除 target 的 18 个一次性文件，保留源码/证据/缓存/实例。
- 依据：docs/ACCEPTANCE-2026-10-30.md §1–§5；crates/ylmcl-storage/src/install.rs:559、crates/ylmcl-orchestrator/src/natives.rs:520、frontend/src/components/NativeConnection.tsx:117/:150；cargo test workspace 306 passed/0 failed/1 ignored（21 target），pnpm test 39/0/0，双模式 build/壳 check/双 fmt/根 clippy exit 0。
- 工作范围：README、AGENTS、ROADMAP、总体验收、ENGINEERING 历史标记、frontend 两份说明、本人记录与 H-014/共享日志；本地精确清理及检查产物。生产源码、测试、锁文件和 fixtures 零修改。
- 结构自检：两入口共用 app，未增业务依赖；提交/订阅/采样事实的 owner 和释放时序是残留主因；当前计划与历史证据分离，不新增第二套 DTO/业务状态。
- 后续计划：本人按安全边界→事件/取消接合→持久化/真实启动验收顺序复核；局部复现与回归维持 ds-reviewer 工作面。
- 未决或分歧：本轮无实际原生窗口/联网完整安装/标题世界认证；临时环境绕过本机 MSVC D8050 不代表 debug 开发窗口认证；没有生成或发送指挥卡。


## W-036 · 2026-10-30 14:52 · 双执行计划与兼容架构

- 表达类型：计划、决策、发现。
- 主题与状态：当前至 M1 的阶段顺序与前后端边界已写明；实现未开始，非新增兼容支持声明。
- 内容：H-015/H-016 分为后端 ds-executor 与前端/Tauri gpt-executor 主线；ds-reviewer 辅助样本、依赖、小切片和质量，gpt-reviewer 负责总体。M1-0 至 M1-5 是验收依赖，不是逐步四人审批。
- 工程影响：保留 1.20.1/Java17 离线内部闭环；长期兼容覆盖下载/安装/管理/启动，来源、组件解析、安装器、Java/平台及布局分责，现有 adapter 继续复用。M1 只落实必要演进边界与跨样本回归。
- 依据：docs/ROADMAP.md §7；docs/COMPATIBILITY.md §2–§5；crates/ylmcl-core/src/install_plan.rs:409/:432、crates/ylmcl-app/src/install.rs:179/:183、crates/ylmcl-app/src/launch.rs:52、crates/ylmcl-core/src/values.rs:65；HMCL/Fabric/Prism/Modrinth 官方依据在 COMPATIBILITY §6，推论已显式区分。
- 工作范围：ROADMAP、COMPATIBILITY、AGENTS/README、本人记录和共享 H/W；业务代码、测试、DTO、锁文件、fixtures 零修改。
- 结构自检：格式差异进入 adapter，共用下载/事务/任务；实例与运行会话分 owner，兼容规则不散入 UI；ROADMAP 唯一计划，不创建第二套 Registry/UniversalPlan/插件平台。
- 验证：新文档与入口链接/空白问题 0；M1 阶段标题 6 个；git diff --check exit 0；本轮产品测试运行 0 次。
- 后续计划：本人按两主线交付的架构/协议/质量摘要做最终验收；局部调查留在辅助质量工作面。
- 未决或分歧：完整支持集合未穷举，资源/JVM/平台限制按组合记录；Bedrock/移动桥接不等同 Java adapter；本轮未实施或认证任何新增版本。


## W-039 · 2026-10-30 16:23 · 身份接手协议与可恢复协作工具

- 表达类型：修改、决策、验证。
- 主题与状态：handoff-protocol；done。
- 内容：历史记录不能替代当前盘面；CURRENT 区分观察/自报/验证，brief 对照 HEAD/diff；旧会话 token、旧 revision、已登记重叠 scope 被拒绝。
- 工程影响：把方向/计划、当前检查点、历史证据分责；身份可换会话，旧会话返回重新同步；不增加第三条产品实施路线或四人审批。
- 依据：agents/START-HERE.md；agents/PROTOCOL.md；agents/coord.mjs；agents/coord.test.mjs；10项测试输出及 node agents/coord.mjs check；四身份摘要、链接检查和 git diff --check。耦合自检：工具仅操作协作状态；每身份一个写入会话；ROADMAP 仍是唯一阶段计划。
- 工作范围：README.md、AGENTS.md、agents/PROJECT.json、agents/START-HERE.md、agents/PROTOCOL.md、agents/coord.mjs、agents/coord.test.mjs、agents/gpt-reviewer/、.gitignore。
- 后续计划：后续身份声明先 START-HERE/brief、核对当前工作区再认领；本人接回 M1 全局验收时读取新提交与质量摘要，不复用旧缺陷状态。
- 未决或分歧：三个其他身份为未代认领的 bootstrap 草稿，需本人确认；工具为本地协作约束，不能强制阻止绕过协议的编辑器或恢复未落盘信息；本轮未重新认证产品新提交。


## W-045 · 2026-10-30 21:17 · M1本机闭环与架构收口交付

- 表达类型：架构审查、实施、集成验证、仓库整理。
- 主题与状态：M1-integration-and-architecture；needs_review。
- 内容：关键跨层风险已处理；剩余扩展边界以ARCH注释定位。详见docs/M1-INTEGRATION-2026-10-30.md、docs/ARCHITECTURE.md。
- 工程影响：保持CLI/Tauri共用AppService和既有DTO/注册中心，内建功能按职责拆分；保留世界、缓存、fixtures与有价值快照。未提交/推送。
- 依据：docs/M1-INTEGRATION-2026-10-30.md；target/m1-evidence/source-artifacts.json；target/m1-tests-final.log。
- 工作范围：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md。
- 后续计划：依报告完成独立复核与目标环境门；再推进微软登录。
- 未决或分歧：修复后独立复核、另机/干净Windows和完整性能基准待补；终版最后修复经回归/构建，未把前两份GUI世界证据冒作终版全链重测。


## W-046 · 2026-10-30 21:19 · 本轮原生日志扫尾

- 表达类型：仓库整理。
- 主题与状态：M1-integration-and-architecture；needs_review。
- 内容：Sogou注入日志属于运行诊断，没有源码引用，不应进入GitHub。
- 工程影响：保留诊断证据、移除根目录噪声；未清理用户数据或缓存。
- 依据：target/m1-evidence/native-input-method-debug.log；.gitignore；本轮启动记录。
- 工作范围：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md。
- 后续计划：按当前CURRENT接续，无后台源码写入。
- 未决或分歧：独立复核、目标环境门见W-045及M1集成报告。


## W-047 · 2026-10-30 21:20 · 更正W-046诊断日志归档方式

- 表达类型：记录更正、仓库整理。
- 主题与状态：M1-integration-and-architecture；needs_review。
- 内容：W-046所述移动未成功，正确状态为复制归档；不改写原记录、不终止占用者。
- 工程影响：修正记录事实，保留现场。
- 依据：target/m1-evidence/native-input-method-debug.log；git check-ignore debug.log。
- 工作范围：crates/、frontend/、Cargo.toml、Cargo.lock、README.md、AGENTS.md、docs/、agents/PROJECT.json、agents/gpt-reviewer/、.gitignore、.github/、.gitattributes、CONTRIBUTING.md。
- 后续计划：等待独立复核和目标环境验证。
- 未决或分歧：发布门仍见M1集成报告。


## W-048 · 2026-10-30 22:10 · M1最终验收轮计划与四身份入口同步

- 表达类型：计划同步、协作通知。
- 主题与状态：M1-final-round-plan-sync；done。
- 内容：旧个人CURRENT可能仍是上一交付；四身份brief现均显示本轮分工和唯一计划入口。
- 工程影响：共同计划集中维护；没有创建第二份路线图或执行指挥卡。
- 依据：docs/ROADMAP.md#m1-final-round；四身份brief；H-020。
- 工作范围：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、agents/gpt-reviewer/。
- 后续计划：依ROADMAP §7 M1收口轮推进；通过后进入微软登录。
- 未决或分歧：各身份自行认领与确认接收，独立复核/终版GUI/另机验证尚待执行。


## W-064 · 2026-11-01 17:55 · M1总体功能验收、接口统一与GitHub教程

- 表达类型：集成验收、契约核查、维护索引。
- 主题与状态：M1-final-integration-20261101；needs_review。
- 内容：M1本机离线功能链接受；CPU1.9484%高于1%及干净Windows缺口仍开放；R23新旧候选复核范围分开记录。
- 工程影响：沿单一AppService/DTO/LoaderRegistry维护，没有新增协议或改变wire枚举。
- 依据：docs/ACCEPTANCE-2026-11-01.md；docs/INTERFACES.md；target/m1-acceptance-20261101-*.log。
- 工作范围：crates/、frontend/、docs/、README.md、agents/PROJECT.json、agents/gpt-reviewer/。
- 后续计划：按GITHUB-UPLOAD教程提交上传、核对CI；补性能/环境与独立签字。
- 未决或分歧：.git只读未实际提交/合并/推送；完整M1-5不宣称通过。剩余P2见验收报告。


## W-065 · 2026-11-01 18:04 · 权限解除后准备本地M1集成提交

- 表达类型：本地集成准备。
- 主题与状态：M1-local-git-integration；in_progress。
- 内容：此前没有实际git merge错误；三方成果位于同一工作树，需要先形成集成提交。
- 工程影响：用户先前验收合并授权继续适用；本轮集成包含三方明确交付。
- 依据：git status/branch/log；四身份CURRENT；当前用户开放文件权限。
- 工作范围：docs/GITHUB-UPLOAD.md、docs/ACCEPTANCE-2026-11-01.md、agents/gpt-reviewer/。
- 后续计划：完整暂存检查后提交codex分支并快进main。
- 未决或分歧：提交/快进结果待实际命令确认；M1性能和环境门仍开放。


## W-066 · 2026-11-01 18:05 · M1本地集成提交与main快进完成

- 表达类型：本地集成、结果记录。
- 主题与状态：M1-local-git-integration；done。
- 内容：此前未执行是环境权限判断，不是Git合并错误；权限解除后提交和快进成功。
- 工程影响：完整保留三方交付及其归属记录，不重写历史或代改原审查结论。
- 依据：git log/show 924024f；git merge --ff-only输出；docs/ACCEPTANCE-2026-11-01.md。
- 工作范围：docs/GITHUB-UPLOAD.md、docs/ACCEPTANCE-2026-11-01.md、agents/gpt-reviewer/。
- 后续计划：本记录另作收尾提交；用户按GitHub教程上传。
- 未决或分歧：远端上传/CI未执行；CPU与干净Windows门仍开放。


## W-068 · 2026-11-01 21:56 · M2账号闭环规划与共同入口更新

- 表达类型：计划、发现、决策、验证。
- 主题与状态：M2-plan；done。
- 内容：真实启动仍离线，账号UI演示；复用已有Client ID，完整通路/授权方式待确认。
- 工程影响：账号/凭据共享Rust入口，保留旧离线身份与世界，限制M2范围及空闲认证轮询。
- 依据：docs/ROADMAP.md:373；crates/ylmcl-app/src/launch.rs:36；frontend/src/components/AccountDialog.tsx；coord与链接检查退出0。
- 工作范围：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、AGENTS.md、agents/gpt-reviewer/。
- 后续计划：先确认Client ID完整通路与最小契约，再按账号/凭据→正版启动→故障复核推进。
- 未决或分歧：M1 CPU/干净Windows门保留；ID配置未提供，登录未执行；其他身份未代认领。


## W-069 · 2026-11-01 22:02 · M2旧版设备码与DPAPI迁移依据补齐

- 表达类型：发现、计划、验证。
- 主题与状态：M2-legacy-auth-input；done。
- 内容：旧源码确认设备码/Xbox链与DPAPI；注释说与其他启动器做法一致，不证明共用ID；Protect失败返回空串，未单独查entitlements。
- 工程影响：减少授权/凭据双实现选型，复用旧行为并避免静默保存失败、误删有效凭据与第三方登录混入。
- 依据：../ylmcl_work/src/YLMCL.Core/MicrosoftAuth.cs:53/68/90/265/315/612；docs/ROADMAP.md旧版迁移输入；H-024。
- 工作范围：docs/ROADMAP.md、agents/PROJECT.json、agents/START-HERE.md、agents/gpt-reviewer/。
- 后续计划：固定设备码/CurrentUser DPAPI开展M2-0/1，补资格、保存失败和刷新错误分类。
- 未决或分歧：应用归属/当前注册与Rust服务冒烟待验；M1发布门保留；不自动迁移旧令牌。


## W-072 · 2026-11-02 13:22 · Git开发规范与只读检查收尾

- 表达类型：修改、验证、发现。
- 主题与状态：git-development-hygiene；done。
- 内容：Kimi缺Git Bash，Codex随附git不含Bash；Git连通性正常。本地主线领先远端缓存2提交，保留全部工作树成果。
- 工程影响：Git工具无新依赖，诊断无写入/联网，防私有路径误提交，明确多agent共享树及worktree边界。
- 依据：node --test scripts/git-doctor.test.mjs=3/0；node --test agents/coord.test.mjs=10/0；node scripts/git-doctor.mjs --check --integrity=exit0；docs/GIT-WORKFLOW.md；H-025
- 工作范围：scripts/、.github/、.gitignore、.gitattributes、CONTRIBUTING.md、docs/GIT-WORKFLOW.md、docs/DEVELOPMENT.md、docs/GITHUB-UPLOAD.md、agents/gpt-reviewer/。
- 后续计划：按Git指南手动安装Git for Windows，运行setup配置KIMI_SHELL_PATH并重启宿主，再验证真实发送；工具改动待明确集成。
- 未决或分歧：本机Bash未安装：先前安装命令被策略拒绝；远端CI/分支保护未执行。未代提交/推送，未跑无关产品测试。


## W-073 · 2026-11-02 13:46 · Git模块切片检查与Kimi环境完成

- 表达类型：修改、验证、交付。
- 主题与状态：git-modular-development；done。
- 内容：完整Git Bash已安装可用；本地/CI共用模块验证入口，根与独立Tauri检查分开；钩子可拦截误含.env的真实提交。
- 工程影响：Git工作支持有稳定入口、快速提交门和明确模块/契约集成边界；无新增产品依赖，不改认证业务。
- 依据：e88332f；node scripts/check.mjs --scope repository=16/0；git hook run pre-commit=exit0；git ls-files --stage显示100755；docs/GIT-WORKFLOW.md。
- 工作范围：scripts/、.github/、.gitignore、.gitattributes、CONTRIBUTING.md、docs/GIT-WORKFLOW.md、docs/DEVELOPMENT.md、docs/GITHUB-UPLOAD.md、agents/gpt-reviewer/。
- 后续计划：重启Kimi宿主并试发送，按模块scope继续M2开发；后续推送观察CI。
- 未决或分歧：Kimi重启宿主后的真实发送与远端CI未验证；剩余M2规划/他人记录未提交，远端保护未开启。


## W-074 · 2026-11-02 13:58 · 计划职责边界与简洁表达

- 表达类型：计划、决策。
- 主题与状态：plan-owner-boundaries；done。
- 内容：后端已有6bcaaf3/f5bff09待复核，不重派从零实现；前端接消费者，质量局部复核，总体裁定接合。
- 工程影响：减少重复实现、交叉写入和重复取证，保持计划易读。
- 依据：docs/ROADMAP.md §9；agents/PROTOCOL.md计划表达与去重；H-026
- 工作范围：docs/ROADMAP.md、agents/PROTOCOL.md、agents/gpt-reviewer/。
- 后续计划：后续工作包按目标/owner/范围/交付/下一步简写。
- 未决或分歧：计划发布不代表其他身份已认领；本轮不验收认证功能。


## W-075 · 2026-11-02 22:59 · 撤销新前端视觉，恢复原界面

- 表达类型：修改、验证、决策。
- 主题与状态：revert-frontend-visual-redesign；done。
- 内容：新视觉未提交；e88332f是修改前基线。用户确认旧执行者停止后，旧登记已替换释放。
- 工程影响：恢复原布局/主题/页面；认证和Rust接口保留，其他工作面不回退。
- 依据：e88332f；target/visual-rollback-20261102-1793631269505/manifest.json；pnpm test=73/0及两模式构建exit0；H-027
- 工作范围：frontend/src/、frontend/tests/、frontend/README.md、frontend/public/minecraft/、frontend/scripts/、agents/gpt-reviewer/。
- 后续计划：后续不重新套用已撤销设计；如运行旧exe需另行重构建。
- 未决或分歧：未重打原生exe/未运行窗口验收；新账号业务仍按M2待验，未提交推送。


## W-082 · 2026-11-03 12:25 · 覆盖层故障链与可选宿主隔离兼容

- 表达类型：发现、修改、验证。
- 主题与状态：native-overlay-compatibility；done。
- 内容：dump首故障GPP64+9abb6空指针，后异常重入；禁GPU无效。Windows旧扩展点隔离可阻断宿主故障链。
- 工程影响：以宿主进程边界处理同类旧钩子冲突，不关GamePP/不加栈掩盖；有旧IME等兼容代价，保持opt-in。
- 依据：docs/NATIVE-COMPATIBILITY.md；target/review-probes/overlay-20261103/；final候选SHA7a5733e32ccb207aec87b3afd75899d7590c99a774b65bdc8e5dd3844ee1c13f。
- 工作范围：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/Cargo.toml、frontend/src-tauri/build.rs、docs/、agents/gpt-reviewer/、scripts/。
- 后续计划：用已验证候选显式isolated启动；独立复核影响边界后扩大回归。
- 未决或分歧：默认冲突未解决；输入法/辅助功能/真实游戏及独立复核待验；原release被占用，cargo最终覆盖失败，未提交推送。


## W-083 · 2026-11-03 13:56 · 定位Low产物标签并恢复默认桌面共存

- 表达类型：发现、修改、验证、纠正。
- 主题与状态：default-overlay-compatibility-root-cause；implemented。
- 内容：子进程实际Low而非父进程Medium；Low标签使IPC访问拒绝，纯C也复现。同字节在正常目录Medium可加载GPP64并正常退出。
- 工程影响：解决本机差异触发的发布/验收条件，不关闭覆盖层/不默认隔离/不改工作区安全设置。
- 依据：docs/NATIVE-COMPATIBILITY.md续查；target/review-probes/overlay-root-20261103/；stage工具3/0；H-029
- 工作范围：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/lib.rs、frontend/src-tauri/src/host_compatibility.rs、frontend/src-tauri/build.rs、frontend/src-tauri/examples/、scripts/、docs/NATIVE-COMPATIBILITY.md、agents/gpt-reviewer/。
- 后续计划：按正常目录/真实RID验收并交独立复核，避免重复把Low环境当普通桌面失败。
- 未决或分歧：独立复核、输入/辅助功能/真实游戏/长时未验；Low沙箱内覆盖层容错未修；未提交推送。


## W-084 · 2026-11-03 14:51 · 游戏加加兼容性切片收口校验

- 表达类型：整理,验证,提交准备。
- 主题与状态：default-overlay-compatibility-root-cause；implemented。
- 内容：默认共存修复依赖普通Medium产物环境；isolated保持显式诊断。账号/前端及其他身份改动不纳入本次提交。
- 工程影响：不改源ACL、不提权、不关闭GamePP；本次只固化已实现的兼容切片。
- 依据：docs/NATIVE-COMPATIBILITY.md；node scripts/check.mjs --scope repository；cargo test --manifest-path frontend/src-tauri/Cargo.toml --locked --offline --bin ylmcl-desktop host_compatibility::tests
- 工作范围：frontend/src-tauri/src/main.rs、frontend/src-tauri/src/host_compatibility.rs、scripts/check.mjs、scripts/windows-integrity.cs、scripts/stage-native.ps1、scripts/stage-native.test.ps1、docs/NATIVE-COMPATIBILITY.md、docs/DEVELOPMENT.md、agents/gpt-reviewer/。
- 后续计划：完成精确暂存与提交，按git log/show核对提交结果；后续继续独立复核和真实业务验收。
- 未决或分歧：输入/账号/真实游戏/长时共存与独立复核未关闭；仅本地Git提交，不推送。


## W-085 · 2026-11-03 16:59 · M2 总验收、缺陷闭环与 Medium 成品完成

- 表达类型：修改,验证,决策。
- 主题与状态：m2-final-integration-acceptance；done。
- 内容：旧 R86 的索引锁、对账、CLI 取消、Debug、core 降级、故障矩阵等已逐项复核；额外发现并修复全局选择改变旧 CLI 默认身份、跨入口迟到复活、部分删除失败、系统时钟敏感及游戏输出秘密盲区。契约 v2/AppService 保持统一，无第二业务状态机。Low 的 Java 曾使游戏无法写 Medium 数据，暂存 Medium JRE 后已进入标题和世界；最终原生实际 RID8192，GamePP 保持运行。
- 工程影响：M2 功能和工程边界稳定，可进入 M3 准备；受控对外 Alpha 的发布门继续保留。总报告、成品路径、证据级别和后续限制已固定，避免把 mock、spawn、旧 exe 或单人世界误写为在线/发布认证。
- 依据：docs/ACCEPTANCE-M2-2026-11-03.md；target/m2-final/{candidate.json,artifact-manifest.json}；最终 native/CLI 散列与 Medium 进程实测；真实账号/DPAPI/安装/窗口记录；用户提供单人世界截图。
- 工作范围：crates/、frontend/、docs/、README.md、agents/gpt-reviewer/、agents/PROJECT.json。
- 后续计划：记录 W-085 后释放会话。M3 按 ROADMAP §9 由用户下一轮选择标准原版/Java、Fabric/Quilt 或 B4/B5 切片；不在本轮夹带实现、提交或推送。
- 未决或分歧：在线服务器、自然退出后二次启动、CPU 1%、干净 Windows、第二用户不可读及跨进程刷新网络合并未完成；一次原生黑屏保留 P2 观察项；脱离监督日志的持续过滤不保证。上述均为发布回归，不写成通过。


## W-086 · 2026-11-03 17:53 · M3/M4 详细交付计划与架构门禁

- 表达类型：计划、决策、验证。
- 主题与状态：m3-m4-delivery-plan；done。
- 内容：M3 固定三个跨代原版/Java 与一个 Fabric 真实闭环；M4 固定 Forge、NeoForge、一个本地 Modrinth .mrpack、实例修订和发布 Beta。以12个短工作包、两实施主线和R0-R5并行发布门推进，保持AppService、contract v2、core规则、下载/事务/任务与Gateway边界，不混入服务端B4/B5。
- 工程影响：后续多版本、加载器、安装器和导入沿现有架构小步集成；实例读侧迁移、安装器进程所有权、用户文件保留与契约兼容成为明确门禁。计划不代表其他身份已认领或开工。
- 依据：docs/M3-M4-PLAN.md:1、docs/ROADMAP.md:478；定向文档检查 files=5/local_links=37/m3_m4_packages=12/errors=[]；node agents/coord.mjs check roles=4/pending_record=false；node scripts/check.mjs --scope repository 的Node tests=16/pass=16/fail=0，随后pwsh步骤ExecutionPolicy UnauthorizedAccess。
- 工作范围：docs/、AGENTS.md、agents/gpt-reviewer/、agents/README.md、agents/PROJECT.json、agents/START-HERE.md。
- 后续计划：保留本计划与基线，等待用户后续启动M3-0/W0；功能完成与发布验收继续分开记录。
- 未决或分歧：本轮没有产品代码改动，未重跑Rust/前端/Tauri产品测试。统一repository入口的PowerShell步骤被本机执行策略阻止，未修改策略、未宣称全部通过；临时适配已删除。Java 8/21、干净Windows等按实施时真实环境验收。


## W-087 · 2026-11-03 18:31 · 按用户指示减少全局与局部审核

- 表达类型：决策、修改、验证。
- 主题与状态：m3-m4-review-policy；done。
- 内容：全局审核默认仅在用户指示的M4收尾执行一次；M3仅按用户明确要求追加一次，总计最多两次。局部审核集中在M3/M4里程碑的高风险行为和必要缺陷，不逐组合、逐安装器或逐切片重复。
- 工程影响：实施者按切片自验并集成，局部审核集中进行，全局审核不再自动发生，减少交接与重复检查。
- 依据：docs/M3-M4-PLAN.md:123-130、:182-187、:202-215；docs/ROADMAP.md:561-570；git diff --check退出0；coord check roles=4/pending_record=false。
- 工作范围：docs/M3-M4-PLAN.md、docs/ROADMAP.md、agents/gpt-reviewer/、agents/README.md。
- 后续计划：保留按H-032触发审核的计划，等待用户后续实施指示。
- 未决或分歧：未修改功能范围、生产代码、必要自动化测试、真实证据或发布门；未启动M3实施或审核。


## W-088 · 2026-11-03 18:53 · AI 可直接接入 Git worktree 的快照适配

- 表达类型：发现、修改、验证。
- 主题与状态：ai-worktree-bootstrap；done。
- 内容：此前仅主工作树，HEAD的AGENTS/PROJECT仍是M1，普通worktree读不到未提交的M2/M3/M4代码、计划与最新协作状态。现有目录级协调也不是跨目录锁。
- 工程影响：AI不再依赖HEAD中的旧M1上下文，可在独立worktree读取与主工作树相同的最新代码、计划和身份快照；目标写入不继承源活动session。
- 依据：scripts/worktree-bootstrap.mjs:64-140、scripts/worktree-bootstrap.test.mjs:32-143、agents/coord.mjs:56-67；Node tests=17/pass=17/fail=0；target/worktree-ai-smoke-manifest.json记录46 tracked/23 copied/active_sessions=0；目标brief确认root与M3/M4上下文；git worktree list测试后仅主工作树。
- 工作范围：scripts/、agents/coord.mjs、agents/coord.test.mjs、agents/gpt-reviewer/、agents/README.md、docs/GIT-WORKFLOW.md、AGENTS.md。
- 后续计划：后续按GIT-WORKFLOW的worktree add→plan→bootstrap→brief流程接入独立工作面。
- 未决或分歧：只交付工具与入口，未保留额外工作树；用户创建目标后仍需运行bootstrap。不同工作树的记录不自动共享，后续写入owner和集成方必须明确。未运行无关Rust/前端/游戏测试，未提交推送。


## W-111 · 2026-11-04 13:42 · W5 增加 M4-4B 版本隔离策略

- 表达类型：决策、计划、修改。
- 主题与状态：m4-version-isolation-plan；done。
- 内容：用户确认执行线已到W5，版本隔离不再回写M3-4。五种默认策略与实例覆盖复用core/app版本事实和布局，前端只接设置；共享库/资产/缓存，旧实例不静默迁移。截图中的JVM/GC/显卡等高级项未自动扩入。
- 工程影响：不同版本的世界、Mod和配置可按明确策略隔离，同时复用下载缓存；避免切换策略时静默移动或合并用户数据。
- 依据：docs/M3-M4-PLAN.md:182-192、:224、:268-273；docs/ROADMAP.md:481、:505；agents/README.md H-034；crates/ylmcl-core/src/install_plan.rs:1017-1039。
- 工作范围：docs/M3-M4-PLAN.md、docs/ROADMAP.md、agents/README.md、agents/gpt-reviewer/。
- 后续计划：W5实施时先冻结策略与实例覆盖的最小契约，后端统一布局，前端接现有实例设置。
- 未决或分歧：本轮仅规划，未修改生产代码、未运行产品测试或游戏。既有未验启动/世界与发布门保持未验。


## W-112 · 2026-11-04 13:57 · M5 下载、社区资源与辅助体验完整计划

- 表达类型：决策、计划、修改、验证。
- 主题与状态：m5-download-community-plan；done。
- 内容：截图中的文件/版本列表/社区来源、并发/限速、目标/缓存目录、文件名格式、两种Mod样式、Quilt显示过滤、游戏更新与语言、启动器更新提示与公告均纳入M5。正版TLS不可关闭，认证不走镜像，更新只提示，显示过滤不改业务事实。
- 工程影响：M5复用现有下载、来源、实例、任务与Gateway边界，不创建第二套业务状态；设置项必须有真实消费者。
- 依据：docs/M5-DOWNLOAD-COMMUNITY-PLAN.md:1-142；docs/ROADMAP.md:514-531；crates/ylmcl-app/src/install.rs:113-120允许1–256，crates/ylmcl-download/src/manager.rs:142-166出现128；定向检查m5_packages=6/feature_groups=16/errors=[]。
- 工作范围：docs/、agents/README.md、agents/gpt-reviewer/。
- 后续计划：M4收口后在W6先冻结M5-0契约，再推进下载/社区与展示辅助。
- 未决或分歧：本轮仅规划，未修改生产代码或运行产品测试。社区来源须在实施时确认实际API权限/能力，不能提前宣称全部可用。更高并发不保证更快，以真实基准决定。


## W-120 · 2026-11-04 20:41 · 所有 AI 强制 Git、主控 worktree 权限与敏感信息边界

- 表达类型：修改、决策、验证。
- 主题与状态：agent-git-worktree-secret-policy；done。
- 内容：新开发必须 brief/claim、本人分支、独立 worktree、精确暂存和 owner 提交 SHA；主控直接对接用户并可自主管理本地 worktree/分支/集成。client ID 是公共标识，refresh token 已由 CurrentUser DPAPI 保护，CurseForge key 当前只在 preview 页面内存且无真实下载。
- 工程影响：所有 AI 开发、交付和集成均以 Git SHA 为证据；开发 agent 不越权集成，主控获得最大本地 Git 管理权，推送与产品 release 仍由用户命令控制。
- 依据：agents/GIT.md:5-27,33-65,145-180；AGENTS.md:3-9；定向检查 issues=[]、broken_links=[]、secret ignore 9/9、git-doctor 0 failures；完整检查限制见 remaining。
- 工作范围：AGENTS.md、agents/GIT.md、agents/PROJECT.json、agents/README.md、agents/START-HERE.md、agents/PROTOCOL.md、docs/GIT-WORKFLOW.md、.gitignore、agents/gpt-reviewer/。
- 后续计划：主控后续按该门禁直接创建和管理工作树；真实 CurseForge 功能实现时保持 key 后端内存使用，记住功能复用 DPAPI。
- 未决或分歧：coord check 受其他身份 docs/INTERFACES.md scope 与 PROJECT 边界不一致阻塞；全仓 agents/LOG.md:1652 空行及两个 Windows 临时目录清理问题未由本任务修改。未执行真实登录、提交、推送或 release。


## W-121 · 2026-11-04 21:22 · W5集中验收、正式合并与v0.1.0早期预览Release

- 表达类型：修改、验证、决策。
- 主题与状态：v0-1-0-integration-release；done。
- 内容：自动审查报告中Q-03已有重试回归，Q-20/Q-21已有修复；Q-02/Q-04在当前代码仍存在并修复。历史候选与最新隔离代码不同版，所有发布证据重新绑定当前提交/指纹。
- 工程影响：前后端正式集成并有可追踪提交、main合并、本地标签和可核验成品；版本/契约/状态边界保持统一，不新增全局审核轮。
- 依据：docs/RELEASE-V0.1.0.md:1；target/v0-1-0-release-artifact-manifest.json；main/tag=43b0a21182ab94da1d71f5dc2f8b8c7230b4b222，integrated=1998e594a2ff99f7c4a1793ee7870ef7aef0cad5；8份文档33链接0坏链。
- 工作范围：crates/、frontend/、scripts/、docs/、agents/gpt-reviewer/、agents/README.md、agents/PROJECT.json、agents/START-HERE.md、agents/PROTOCOL.md、agents/GIT.md、AGENTS.md、README.md、Cargo.toml、Cargo.lock、.gitignore、CONTRIBUTING.md。
- 后续计划：保留本次成品与报告；后续M5或远程发布等待用户新指示。
- 未决或分歧：早期预览，不是全组合可玩或全环境认证。真实游戏/在线、干净Windows/第二用户、Fabric remap与Java8等保持开放；原主目录未提交现场保留。未推送或上传远端。
