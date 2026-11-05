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


## W-085 · 2026-11-04 23:14 · 纠正原生测试壳并恢复真实人物、皮肤与实例业务

- 表达类型：修改、验证、交付纠正。
- 主题与状态：native-product-ui-restoration；needs_review。
- 内容：人物代码未丢失但 App 仅 preview 渲染，真实路由大量被 NativeUnavailable 替代，皮肤仍只在 preview store，dragDropEnabled=false。此为旧完成口径的实际缺口。
- 工程影响：保留 AppService 和 contract v2，账号/实例/外观/运行状态各自归属；不引入前端业务真相、第二套任务状态或任意下载/命令入口。
- 依据：docs/RELEASE-V0.1.0.md §7；真实隔离测试目录和截图均留在 target/会话本地证据，不提交个人信息或账号数据。
- 工作范围：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/NATIVE-RUNBOOK.md、crates/ylmcl-contract/src/、crates/ylmcl-app/src/lib.rs、crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/appearance.rs、docs/INTERFACES.md、docs/M3-M4-PLAN.md、docs/RELEASE-V0.1.0.md、agents/gpt-reviewer/、agents/README.md。
- 后续计划：精确暂存/检查/提交本人分支，在干净 main 工作树 ff-only 集成；不替换旧 v0.1.0 制品、不推送或发布。
- 未决或分歧：原生鼠标拖放因自动化工具跨窗口坐标/焦点限制未取得有效业务证据，保留人工复核；官方在线皮肤上传、社区资源、M5辅助功能与旧发布门不自动关闭。


## W-086 · 2026-11-04 23:16 · 记录仓库基线的 worktree-bootstrap 独立失败

- 表达类型：验证、边界。
- 主题与状态：native-product-ui-restoration；needs_review。
- 内容：repository 统一入口的 scripts/worktree-bootstrap.test.mjs 在 coordinator.workspace().root 断言处得到 undefined。干净 main 43b0a21 同样失败，因此不是本次 UI 修复引入。
- 工程影响：不影响本切片实际独立 worktree 的已执行开发，但仓库统一 repository 门仍应记为存在此失败。
- 依据：当前分支与 main 的 node --test scripts/worktree-bootstrap.test.mjs 均在同一断言失败。
- 工作范围：frontend/src/、frontend/src-tauri/、frontend/tests/、frontend/NATIVE-RUNBOOK.md、crates/ylmcl-contract/src/、crates/ylmcl-app/src/lib.rs、crates/ylmcl-app/src/instances.rs、crates/ylmcl-app/src/appearance.rs、docs/INTERFACES.md、docs/M3-M4-PLAN.md、docs/RELEASE-V0.1.0.md、agents/gpt-reviewer/、agents/README.md。
- 后续计划：完成本次精确提交/本地集成；若用户继续要求完善工作树，再独立修复该基线问题。
- 未决或分歧：worktree-bootstrap 根路径归属需要单独切片定位，不能由本次 UI 交付宣称已修复。


## W-087 · 2026-11-04 23:58 · 仓库历史可读化、leader迁移与资料归档

- 表达类型：仓库整理、历史改写、协作迁移、验证。
- 主题与状态：repository-history-and-workspace-cleanup；done。
- 内容：历史改写只改变提交说明和引用，未改变树内容、作者、时间、合并拓扑或工作树状态。旧LOG/NOTES/H记录保留原代号；其他工作树已有协作改动未覆盖。
- 工程影响：后续AI以leader和docs当前入口接手，历史报告只在docs/archive按需查证；旧SHA可通过新提交正文X-Original-Commit追溯。
- 依据：node scripts/check.mjs --scope repository；node scripts/git-doctor.mjs --check --staged；git fsck --no-dangling --full；target/repository-cleanup/{pre-reword.bundle,commit-map.json,rewrite-result.json,worktrees-after.json}。
- 工作范围：agents/、docs/、quality-reports/、frontend/docs/、scripts/worktree-bootstrap.test.mjs、AGENTS.md、README.md、.gitignore、debug.log。
- 后续计划：由owner提交当前整理切片并快进main，保留本地恢复bundle和新旧SHA映射，不推送。
- 未决或分歧：远端origin未同步，后续公开改写需明确force-push授权；既有Release制品未替换。真实实例、截图、测试数据和构建缓存保留，不做递归清理。


## W-088 · 2026-11-05 12:52 · GitHub SSH 上传 main 与 v0.1.0

- 表达类型：远程同步、Git、验证。
- 主题与状态：github-ssh-upload；done。
- 内容：普通快进推送因本地历史可读化改写必然被拒；远端没有 v0.1.0 标签。SSH 认证成功，未发现需要改用 token 或其他远端。
- 工程影响：GitHub 公开 main 已携带可读提交说明和归档入口，接手者不再看到旧远端未同步状态。
- 依据：ssh -T git@github.com；git push --force-with-lease=refs/heads/main:db24e53de4ca0122278f088a7677d3867e140186；git ls-remote origin refs/heads/main refs/tags/v0.1.0。
- 工作范围：agents/leader/、agents/LOG.md。
- 后续计划：提交本记录并普通推送；后续按用户授权继续，不默认再次强推。
- 未决或分歧：远端 Actions 尚未作为本轮通过证据确认；旧远端历史仍可由本地 pre-reword.bundle 恢复。除 leader 协作记录外无源码改动。


## W-090 · 2026-11-05 14:50 · W6短链并行调度与工作树边界

- 表达类型：计划,分工,Git。
- 主题与状态：w6-dispatch；in_progress。
- 内容：后端def5e5e/0f93173已交，前端已有活动独立树；已直接向前端会话发送边界，不重复派发契约。
- 工程影响：Rust DTO单一owner，前端消费冻结样例；独立worktree不代替接口依赖；不推送或创建Release。
- 依据：docs/ROADMAP.md §9；def5e5e；0f93173；node agents/coord.mjs check；git diff --check
- 工作范围：docs/ROADMAP.md、agents/PROJECT.json、agents/README.md、agents/leader/。
- 后续计划：由本调度提交准备后端、质量和集成树；按SHA逐包接收；原有兼容/发布门保留。
- 未决或分歧：后端行为任务待owner接收；前端结果、M5-0独立复核与真实下载闭环待交。


## W-125 · 2026-11-05 17:23 · W6首批集成、旧配置回归修补与候选冻结

- 表达类型：集成,审查,修补,验证。
- 主题与状态：w6-first-integration；in_progress。
- 内容：最终候选5727675；独立静态复核确认旧配置继承fixed。下一批1715d9c另有安装器jar未计入桶和许可等待约定两项P2，未纳入本候选。
- 工程影响：共享业务入口和wire不变；内部持久存在性与展示默认分离，无读侧写盘；来源树/旧制品与个人数据保留。
- 依据：docs/W6-INTEGRATION.md；5727675；bb6fbf2/9a96691；08c63b9 W124；target/w6-final-*.log
- 工作范围：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-orchestrator/、fixtures/m3/、fixtures/m4/、frontend/、docs/INTERFACES.md、docs/ROADMAP.md、docs/W6-INTEGRATION.md、agents/leader/。
- 后续计划：补同版原生闭环后再裁定main；后端接续已交1715d9c的两项质量缺口，再处理目录策略。
- 未决或分歧：窗口最小化后工具停止，保存/非法输入/重开与真实来源并发生效未验；main未更新，未推送/发布。


## W-126 · 2026-11-05 17:56 · 主控调度落盘与直达规则

- 表达类型：修改、验证。
- 主题与状态：dispatch-visibility-rule；in_progress。
- 内容：主控须让每位执行者看见现状、owner、下一步、边界、顺序及等待条件；发送不等于接收或开工。
- 工程影响：ROADMAP仍为唯一现行计划，不重复堆积指挥卡或代认领执行者。
- 依据：AGENTS.md；agents/PROTOCOL.md；H-044
- 工作范围：AGENTS.md、agents/PROTOCOL.md、agents/README.md、agents/leader/。
- 后续计划：独立规则提交快进main；后续主控调度照此执行。
- 未决或分歧：已存在的工作树不会自动同步，接续须读取规则提交。


## W-127 · 2026-11-05 18:31 · 总工作区收拢到 ylmcl-rust

- 表达类型：工作区整理、Git worktree、协作通知、验证。
- 主题与状态：workspace-root-consolidation；done。
- 内容：ylmcl-ds-review-w6 与 ylmcl-gpt-m5-0 被活动句柄占用，Git 与 OS 级移动均安全失败并回滚；未丢失任何分支、未提交改动或 target。
- 工程影响：后续新 worktree 统一放 workspaces/，执行者不再依赖 default-workspace 同级路径；总入口固定为 ylmcl-rust。
- 依据：git worktree list --porcelain；node scripts/check.mjs --scope repository；node target/main-v0-1-0/repository-cleanup/check-current-links.mjs；workspaces/ylmcl-pre-v0-1-0-main git status。
- 工作范围：AGENTS.md、.gitignore、docs/GIT-WORKFLOW.md、agents/README.md、agents/leader/、WORKSPACE-NOTICE.md。
- 后续计划：各位按 WORKSPACE-NOTICE.md 接手；释放两个句柄后执行通知中的 git worktree move，不强制删除。
- 未决或分歧：两个旧路径等待占用释放后迁移；布局提交尚未按本轮推送。


## W-131 · 2026-11-05 19:00 · W6第二批下载收口与真实保存验收

- 表达类型：修改、验证。
- 主题与状态：w6-download-close；in_progress。
- 内容：目录用户文件覆盖与安装器遗漏限速均独立静态fixed；在途许可仍保持有界资源占用，纠正原文档承诺。真实保存、磁盘参数和正常退出/重开已确认，重开设置界面仍被工具几何错误阻断。
- 工程影响：复用单一DownloadManager/缓存锁/校验和任务，不重建调度器；安装缓存与导入缓存范围分明，不迁移用户文件。
- 依据：docs/W6-INTEGRATION.md；b9ae3ef；target/w6-close-*.log；前端W130
- 工作范围：crates/ylmcl-app/、crates/ylmcl-contract/、crates/ylmcl-orchestrator/、fixtures/m3/、fixtures/m4/、frontend/、docs/INTERFACES.md、docs/ROADMAP.md、docs/W6-INTEGRATION.md、agents/leader/、crates/ylmcl-download/、AGENTS.md、.gitignore、WORKSPACE-NOTICE.md、agents/PROTOCOL.md、agents/README.md、docs/GIT-WORKFLOW.md。
- 后续计划：只补同版设置恢复和业务观察，满足后再裁定main；M5-2不因界面准备提前宣称接通。
- 未决或分歧：重开界面恢复、非法输入及公网任务未验；main未更新，未推送/发布；源树新session及历史重号不代改。
