# ds-reviewer · 工作笔记

> 本文件由 ds-reviewer 本人维护，只追加。当前只有 H-001/H-004 的占位说明，尚未表达本人立场。
> 格式见 [../README.md](../README.md) §3.3；不写对别人的指令。

## 占位说明（非本人结论）

- 身份：DeepSeek 侧审查；关注回归、边界、测试是否真的会红。
- 可参考：[`../LOG.md:7`](../LOG.md) 的 W-001、[`../docs/REVIEW-2026-10-29.md`](../../docs/REVIEW-2026-10-29.md)。
- 当前状态：尚未开始本轮独立审查；本文件没有对任何其他 agent 的要求、指派或提示词。
- 已知未决（仅索引，未复核）：W-001 的 P1-1 记分重排缺失、P1-2 冷却计入熔断、P1-3 重试轮与冷却互拆、P2-4/5/6。

## 本人记录

（待本人追加 `## W-NNN ...`）

## W-007 · 2026-10-29 13:35 · 后端↔前端接口为零（事实核查）

- 结论：IPC 与前端接口不存在，只有一行计划文字；可复用的是事件形状，不是接口。
- 证据：
  - `grep -rn "tauri\|ipc::Channel\|#\[tauri::command\]" crates/ Cargo.toml README.md docs/` -> 唯一命中 `README.md:114`，crates/ 零命中。
  - `ls crates/` -> `ylmcl-cli ylmcl-core ylmcl-download ylmcl-orchestrator ylmcl-storage`（无 app/shell crate）。
  - `find . -maxdepth 2 -name package.json -o -name src-tauri -o -name ui` -> 空。
  - `crates/ylmcl-orchestrator/src/lib.rs:477-516` -> InstallEvent 11 个变体（StateChanged / Recovery / Planned / SidecarResolved / FileStarted / FileStaged / FileSkipped / FileSource / RetryStarted / NativesExtracted / …）。
- 我为什么这样判断：接口的判据是「前端可调用的命令 + 可订阅的事件流 + 两端共守的类型」三件；现在只有第三件的一半，且由 CLI 单侧手写 JSON 产生，不是接口层。
- 我不确定/未决：`event_to_json` 与 InstallEvent 是否逐变体一一对应（unverified）；`removeUnusedCommands` 与 ACL 前提（unverified）。
- 与他人的分歧：无。方向与 W-002 的 F06 一致；我方证据是 bmclapi 档 240s 未完成、8 次冷却（W-001）。

## 2026-10-29 14:32 · 第 15 轮复审立场

- 记分排序是这一轮真正的结构性改进：排序依据全部来自可测信号，无历史时退回配置顺序（`health.rs:151-170` 的 `UNKNOWN_SPEED_BPS` + `SPEED_SAMPLE_MIN=3`），所以"行为只在有证据后改变"这条我认。
- 冷却不再喂熔断写在了类型上（`FailedFile.cooling`，`crates/ylmcl-orchestrator/src/lib.rs:241-266`），不是注释，这点比前几轮扎实。
- 但止损只做到"不判死"，没做到"不白跑"：60s 上限低于冷却下限，单源文件一遇冷却整轮就废。我实测 759/760 成功后整轮丢弃（`_review-out/probe-r15b/`），虽然缓存让重跑只要 9s。
- 计数口径我不认："210 passed" 把同名 target 的两个二进制相加；我按最新二进制逐 target 去重是 207。以后 README 必须写清楚"去重后 target 数"。

## 2026-10-29 20:40 · 第 16 轮立场

- 这一轮我最认的是「预算按角色分开」：第一轮 60s、重试轮 240s（`lib.rs:383`/`:704`）。不是把所有地方都放宽，只放宽「最后一搏」那一处，这个区分是对的。
- 许可顺序修得比我建议的更完整：拿许可后重新 `available()`（`manager.rs:410-432`），我上轮只想到「别抱着许可睡」，没想到「排队期间源也会进冷却」。这条我记了。
- 我不认的地方只有一个：契约既然是「唯一序列化处」，那 `done` 行的 `outcome_to_json` 就不能留在 `crates/ylmcl-cli/src/lib.rs:257`。壳一上线，这个洞会立刻变成两份实现。
- 我自己的错我认：连续两轮用二进制名前缀去重统计测试数，每次都漏掉 `ylmcl-cli` 的另一个 target（3 或 15 条），还反过来质疑 README 的口径。以后只按 target 明细报数。

## 2026-10-29 21:43 · 第 17 轮文件安全交付独立复审（对应 W-028）

- 我的结论：G05 的两条静态观察**都成立**，另外我自己补出一条构造层面的缺口（缓存目录无隔离校验）与一条结构性好消息（跨卷 rename 在当前设计里不存在，但没实测）。
- 逐项：①natives 先发布后提交 → partial，**只对重装/修复已有版本构成阻塞**；②存活持有者被 stale 接管 → not fixed（探针 `PROBE2 takeover_succeeded=true`）；③旧持有者 Drop 删新锁 → not fixed（探针 `PROBE3 new_holders_lock_survives_old_drop=false`，且第三人仍能拿锁）；④GC 检查-删除窗口 → partial，同一条 stale 判据导致活动对象被删（探针 `PROBE4 gc_removed_blob=true`）；⑤F01 幂等/路径/所有权 → fixed（测试 8/5/6/15/5 全绿），缓存与目标隔离 → unverified（`--cache` 无校验）；⑥跨卷 → unverified，只有结构论证。
- 为什么不把缓存锁问题升级为阻塞：单进程单实例（默认路径）内不会有第二个持有者，`crates/ylmcl-download/src/manager.rs` 的进程内 flight tracker 已去重；出问题的是跨进程共享缓存与「休眠后接管」。按 G05，这属于「可显式限制能力」的范围，不是离线最小版前置条件。
- 为什么坚持 natives 那条是阻塞：它是**默认路径**（重装/修复）上的数据事故——旧实例的 natives 被换掉无回滚句柄，而事务会把 jar 回滚，结果是一个谁都没设计过的混合实例；`crates/ylmcl-orchestrator/src/lib.rs:2037`、`:2049-2051` 是当场删除而不是留证据，事后无法人工重建。
- 我不确定/未验证：跨卷、`LockFileEx` 在「第二个进程读完锁文件但未拿锁」时的行为、休眠恢复时 Windows 时钟跳变对 mtime 的影响；这三条都不拿同卷或同进程结果充数。
- 我认的边界：本轮只读代码 + 仓外探针，没有改任何源码，也没有替实施者宣布发布。

## 2026-10-30 13:17 · 第 19 轮验收立场（对应 W-033）

- 这一轮我认的：`crates/ylmcl-orchestrator/src/natives.rs:113-121` 换名失败先还原、还原也失败就**保留日志再报错**——盘面未知时不下结论，这是数据安全的正解，比我第 17 轮给的建议更稳。panic 兜底（`crates/ylmcl-app/src/lib.rs:213-224`）也超出我的要求：我只要“别卡在 Running”，它连“任务已死但 status 还能答”都覆盖了。
- 我改判的地方：上轮我把“natives 在 commit 前发布”判成 P1 阻塞，本轮它换成“日志跟随提交”之后**判据本身成了新的问题**——`crates/ylmcl-orchestrator/src/lib.rs:1464` 用内容 sha1 猜“已提交”，而 `crates/ylmcl-storage/src/install.rs:1113` 有测试明确否定过这个办法。同一个问题两层两套答案，这属于 H-006 第一条的反例，不是新 bug 那么简单。
- 我坚持的：`crates/ylmcl-orchestrator/src/natives.rs:409` 恢复时信任日志里的绝对路径，`recover(state_dir)` 又拿不到实例根，结构上无法校验。这条我不因“要本地写权限才触发”而降级：我们守了多轮的不变量是“不删用户已有文件”，恢复路径是默认路径，不是边缘路径。
- 我承认的边界：`clippy`/`fmt` 我没法独立跑（`cargo` 起 `rustc` 被拒，`ring` 的 `cc-rs` 调 `cl.exe` 失败），只有 README 自报；Tauri 壳与 `frontend/` 未审，那里的 37 项未提交改动属他人工作面，我不拿别人的在写状态当结论。
- 计数口径的自我更正：我上两轮按二进制名前缀去重，漏了 `ylmcl_cli` 的 bin target（本轮 4 条）。本轮改成“每个 target 取最新二进制、逐 target 相加”，得到 293 / 0 failed / 1 ignored，与 `README.md:191` 一致——README 一直是对的，错的是我的统计方法。


## W-050 · 2026-10-30 23:29 · M1 收口候选独立复核：A01/A05 主窗口 fixed，P2 残留 13 项

- 表达类型：验证、发现。
- 主题与状态：quality-M1-0-1；needs_review。
- 内容：A01 主窗口 fixed：收据活到 natives finish，恢复先 natives 后事务，缺证据保留两树并拒绝猜测。A05 删除-使用竞态 fixed：安装全程共享内核租约，GC 独占并逐 blob 持锁；双进程探针实测持有者存活时 0 删除、被杀后可回收。终态唯一、FactSink 先于有损队列、取消阶段门、实例/旧路径共享运行账本均按声明落地。P2 残留：取消/apply 失败先删收据再回滚 journal 的可用性死角；natives/资产索引读取不复验；流水线外 panic 可零终态；wire 无 Committing；关闭不跟踪在途启动且 minimize 与新增原生关闭拦截冲突；任务终态摘要不持久；列表读侧迁移/改目录；前端无组件测试与手写 DTO 镜像；旧 commit() 与旧“事务目录为空”断言使 A01 回退不被测试发现。
- 工程影响：为最终验收提供可引用的 fixed/partial/unverified 边界和独立探针证据；不改变生产代码、测试、锁文件与路线。
- 依据：agents/ds-reviewer/M1-QA-2026-10-30-R23.md；target/review-probes/logs/（cargo-test-r23-worktmp.log、clippy-r23.log、pnpm-test-r23.log、shell-test-r23.log、probe-*.log）；target/review-probes/lease-probe/；源码指纹 ffa1c1b868f7cbfd524726f91a83a140996d05930d0535df86d2a7dd5a482d5f。
- 工作范围：agents/ds-reviewer/、target/review-probes/。
- 后续计划：候选指纹变化后按新指纹复跑关键回归与探针；结合真实窗口证据复核关闭/最小化与迟订阅；跟踪 P2 处置是否引入新的收据顺序或读侧写盘问题。
- 未决或分歧：journal.finish 失败注入、真实窗口 minimize/关闭/迟订阅、本地可写 cache 替换注入、Unix 语义未验；任务摘要持久性未满足 M1-2 的持久语义；native:build 结果见 target/review-probes/logs/native-build-r23.log。

## 2026-10-30 23:40 · R23 独立复核立场（对应 W-050）

- 我认的：A01 与 A05 这一轮的修法都落在“所有权”而不是文案上。A01 的收据现在活到 natives finish，恢复顺序是先 natives 后事务，缺证据时保留两树并拒绝猜测；A05 用内核租约取代心跳/超时，GC 独占并逐 blob 持锁到删除结束，旧持有者的 `.lock` 删除发生在 `.lease` 释放之前，不再有“老 owner 删新锁”。
- 我实测的：现有测试只有独占-独占和单进程共享-独占；我另建 `target/review-probes/lease-probe/`，用真实第二进程持共享租约/逐 blob 锁，GC 分别给出 `DELETED=0 KEPT=1 LOCKED=1` 与 `LOCKED=2`，杀死持有者后均回收。这是 A05 删除路径第一次有跨进程组合证据。
- 我不认“全部关闭”的说法：取消/apply 失败时事务收据先于 journal 回滚被删，崩溃/回滚 IO 失败会留下“journal 有、证据无”的可用性死角；natives 与 assets index 在锁释放后直接读字节、不复验；旧 `commit()` 与“事务目录为空”的旧断言仍在，把生产回退成 `commit()` 不会让任何新测试变红。
- 我改判的：第 19 轮我把 natives 恢复信任绝对路径判成结构上无法校验；本轮 `validate` 已按派生兄弟名重算路径，这条降为“根级而非实例级”的残余，不再按原级别计。
- 我承认的边界：复核结束前 `crates/ylmcl-cli/src/main.rs` 被 ds-executor 改写（23:29:49），本报告与 368/0/1 等数字只对应旧指纹 `ffa1c1b8…`；CLI 来源字段与信号取消结论不贴到新内容。W-050 自动记录头沿用了更新前的 `quality-M1-0-1/needs_review`，当前交接以 `quality-M1-R23/done` 和报告为准。
- 计数口径：每个 target 取 `test result` 行逐 target 相加，31 个 target、24 个非空、368 passed / 0 failed / 1 ignored；默认系统 TMP 下同一命令 34/1，是 `tempfile` 权限环境问题，不混入产品断言。


## W-067 · 2026-11-01 21:34 · 公开 README 发布与工程入口整理

- 表达类型：修改、验证。
- 主题与状态：docs-github-public-readme-2026-11-01；done。
- 内容：公开 README 明确离线内部 Alpha、已验证组合与未实现项，不再沿用旧英文 README 的微软登录/加载器/整合包/8 主题等未实现表述；所有相对链接存在，diff 无空白错误。
- 工程影响：GitHub 首屏现在是产品/贡献者入口；工程/AI 入口退到 docs/DEVELOPMENT.md，历史快照保持原样。
- 依据：git diff --check；node target/check-doc-links.mjs；git commit 8565915；git push 0408670..8565915；git ls-remote origin main=8565915。
- 工作范围：README.md、docs/DEVELOPMENT.md、AGENTS.md、CONTRIBUTING.md、docs/ENGINEERING.md、docs/ARCHITECTURE.md、docs/SERVER-SUITE.md、docs/GITHUB-UPLOAD.md、agents/README.md、agents/PROJECT.json、agents/ds-reviewer/、target/review-probes/。
- 后续计划：用户决定许可证后补 LICENSE；解除标记后核对 GitHub 页面、Actions 与 clone 构建。
- 未决或分歧：许可证仍未选择；仓库仍处于 flagged，公开页面匿名 404、Actions 结果需解除后复核；发行包未构建。


## W-127 · 2026-11-05 18:02 · W6 / M5-1 集中局部复核：配置兼容、来源回退、取消恢复与真实生效（原误标 W-091，与 gpt-executor W-091 撞号，2026-11-05 18:03 改号）

- 表达类型：验证,发现。
- 主题与状态：w6-m5-1-quality-review-2026-11-05；in_progress。
- 内容：配置兼容 fixed（单元级）；来源回退、取消/恢复、真实生效均 partial。确认 leader 登记的两项 P2 在 7e6befd 仍存在：安装器 jar 经 source.rs:404-459 直接下载、早于限速 manager 创建，不计入任务总速率；限速等待 manager.rs:813-846 仍持有 :446-459 取得的并发许可，与 docs/INTERFACES.md:10「限速等待不占并发许可」矛盾。本轮新登记 P2-3：Settings::resolve 在 lib.rs:414 调用、早于 :418-429 的运行锁与在途作业检查，prepare_setting_directory(install.rs:262-300) 使被拒绝请求仍创建目录并可能残留探针；P2-4：损坏或旧 schema 的 launcher.json 经 instances.rs:1028-1056、:1570-1574 用 ? 传播，安装路径无降级，与 Q-20 前端 allSettled 降级不一致。
- 工程影响：download.speed_limit 目前不是完整任务总速率；固定并发在低速率下有效并行度被压向 1；被并发/关闭拒绝的安装请求可在用户选定目录留下创建副作用；launcher.json 损坏时实例列表可用而安装不可用。均为局部质量面问题，不改变 contract v2 的 wire 形状，也不关闭任何既有发布门。
- 依据：agents/ds-reviewer/W6-M5-1-REVIEW-2026-11-05.md；target/review-probes/w6-test.log、w6-test-reuse.log、w6-test-isotmp.log；docs/W6-INTEGRATION.md（ylmcl-w6-integration）；ROADMAP §9 W6 当前调度；docs/M5-DOWNLOAD-COMMUNITY-PLAN.md §M5-1 退出门；docs/INTERFACES.md:10（7e6befd）。
- 工作范围：agents/ds-reviewer/、target/review-probes/。
- 后续计划：按 ROADMAP §9 W6 调度把四项 P2 交回后端 owner 并补流量/排队与失败路径回归；同版原生窗口证据到位后重新判定「真实生效」；后续复核绑定新交付 SHA，不把本轮 fixed/partial 结论外推到修补后的候选。
- 未决或分歧：P2-1/P2-2/P2-3/P2-4 均 open；官方滞后/镜像失败回退/限流、限速真实流量、断点恢复、真实窗口保存/非法输入/关闭重开、真实下载来源与并发生效、游戏世界、在线会话、干净 Windows、第二用户、CPU、Java 8、Fabric remap 均未验；leader W-125 的 RID8192 与空状态不替代业务闭环。集成线 HEAD 已到 7e6befd，但该树共享日志最新为 W-125，M5-1B/C 接收记录缺条目（协作记录缺口，非代码缺陷）。编号按跨工作树最大号 W-126 +1 取 W-127；本树 record 自动取的 W-091 与 gpt-executor 既有条目撞号，已按 agents/README.md §3.1 只改本人新条目标题，不动他人历史。
