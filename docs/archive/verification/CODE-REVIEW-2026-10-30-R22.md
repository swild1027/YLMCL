# YLMCL Rust 全仓深度代码审查（R22）

- 审查人：ds-reviewer（独立质量面）
- 日期：2026-10-30（Asia/Shanghai）
- 审查快照：`26309df1d17888cdb4a9450c61867018958ac789` + 当前未提交工作树
- 快照指纹：`git diff | git hash-object --stdin` = `1b88421b5926ad1f038bdf84c63b6fbb9b8e16a8`；审查开始与结束时一致
- 范围：7 个 Rust crate、Tauri 壳、React 前端、测试与 fixtures；以工作树实际代码为准
- 方法：19 个只读子审查并行覆盖模块；主审逐条复核全部 P0/P1 与关键 P2，并执行全量测试、clippy、fmt 与壳编译检查
- 约束：未修改任何生产代码、测试、fixtures 或协作记录；只写本报告

> 证据标记：`[已复核]` 为主审直接阅读代码确认；`[静态]` 为子审查与主审静态阅读确认、未做动态注入；`[测试证据]` 指现有测试真的覆盖了该行为；`[未验证]` 指环境或方法上无法确认。

## 0. 独立验证结果

| 检查 | 命令 | 结果 |
|---|---|---|
| Rust 全量测试 | `cargo test --workspace --offline --locked -- --test-threads=1` | 352 passed / 0 failed / 1 ignored / 22 个非空 target，exit 0 |
| Clippy | `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` | exit 0 |
| 根 workspace 格式 | `cargo fmt --all -- --check` | exit 0 |
| Tauri workspace 格式 | `cargo fmt --manifest-path frontend/src-tauri/Cargo.toml -- --check` | exit 0 |
| Tauri 壳编译 | `cargo check --manifest-path frontend/src-tauri/Cargo.toml --offline --locked` | exit 0 |
| 前端测试/构建 | `pnpm test` / `pnpm run build` | 未执行：本机 shell 无 `node`/`pnpm`；Qoder Electron 也未暴露 node.exe |

Rust 逐 target 统计（主审按日志逐 target 相加，不是按二进制名前缀去重）：

- app：31 + 19 = 50
- cli：20 + 4 + 26 + 5 + 1 = 56
- contract：38
- core：12 + 2 + 16 + 3 + 2 = 35
- download：29 + 22 = 51
- orchestrator：32 + 47 + 1 ignored = 79 + 1 ignored
- storage：12 + 5 + 6 + 15 + 5 = 43
- 合计：352 passed / 0 failed / 1 ignored；唯一 ignored 是联网 `real_mojang_plan_smoke`

前端静态清点为 9 个测试文件、约 52 个 `node:test` 用例；未执行，不能当作当前认证。现有组件级测试为零（`package.json:10` 只匹配 `tests/*.test.ts`，没有 jsdom/testing-library）。

## 1. 总体结论

架构主线成立，没有发现 P0：core 保持纯规划，storage 承担事务，download 承担传输，orchestrator 承担编排，app 是 CLI/Tauri 共用的业务入口，contract 提供 wire DTO，壳只做适配。`SafeRelativePath`、事务备份、natives 路径重推导、CSP 与 ACL、SHA-1 门禁等防线是实打实的，不是文档自报。

但当前工作树仍不满足“完整 GUI 离线启动闭环”的验收：发现 5 项 P1，其中 A01 与 A05 仍是数据安全/共享缓存边界问题，A02/A03 已有实质修复但不能按旧行号判读，A04 仍只完成“内存有界”而非“事实不丢”。

### 1.1 五项 P1

1. **A01 提交证据活不到 natives 收尾**：storage 在写 `Committed` 后立即删除 staging/manifest，orchestrator 随后才 `journal.finish`；崩溃或 finish 的 IO 失败会让下次恢复把“已提交”判成“未提交”，回滚新 natives。首次安装会直接删掉刚发布的新树，升级会换回旧树，而游戏文件/marker 已经提交，形成混合实例。[已复核]
2. **实例入口与 legacy 入口的会话记录分居两处**：两者共用 `.ylmcl-runtime.lock`，但 session 记录分别在 `<instance>/runtime/sessions` 与 `<game>/.ylmcl/runtime/sessions`。`instance launch` 不等待时 launcher 进程退出即释放锁，legacy `launch --game-dir <instance>/game` 看不到那条 `Started` 记录，可以对同一游戏目录再次启动或安装。世界目录被两个进程同时写是现实的数据损坏路径。[已复核]
3. **共享缓存锁/GC 仍不闭合**：GC 先 `is_locked` 再 `remove_file`，删除时没有持有锁；缓存命中路径与 staging 复制路径不持有 `BlobLock`；`stage_part_verified` 只核尺寸不重算哈希。GC 可以删掉正在复制/待 staging 的 blob；本地可写 cache 的第三方进程可以在“校验后复制”窗口替换同尺寸内容，安装仍会提交。心跳/token 修复关闭了 R17 的一部分，不等于关闭了 A05。[已复核]
4. **release 的 `panic = "abort"` 使 panic 隔离失效**：app 的 pipeline 用 `JoinError` 把 panic 转成任务失败，Tauri 命令也有同类映射，但 release 下任何 panic 会直接终止整个进程，`JoinError` 分支永远不可达。壳内存在 IPC 可达的 `expect`（例如实例 rename 的二次读盘），这不是纯理论路径。[已复核]
5. **默认 `pnpm native:build` 产物仍是 preview 模式**：`frontend/.env:1` 固定 `VITE_GATEWAY_MODE=preview`，`native:build` 与 `tauri.conf.json` 的 `beforeBuildCommand` 都不注入 native。真实 Tauri 窗口会加载演示实例，且桌面窗口隐藏了 PREVIEW 角标，只剩 footer 小字；`NativeInstances` 在该产物不可达。这直接违反“preview 与 native 明确分离、不以 mock 冒充真实业务”。[已复核]

### 1.2 A01–A06 在当前工作树的重新判定

| 编号 | R20 验收状态 | R22 当前工作树 | 证据与残留 |
|---|---|---|---|
| A01 | P1 开放 | **open** | `storage/install.rs:557-559` 提交后立即 `cleanup`；`natives.rs:519-523` 把 `None` 当未提交；`orchestrator/lib.rs:832-838` finish 失败只 warning。窗口 A：崩溃；窗口 B：`previous` 删不掉（Windows 占用/杀软）导致 journal 保留。未做 kill 实测，但调用顺序确定。 |
| A02 | P1 开放 | **fixed（终态）；残留 P2** | 壳先建 receiver、`status` 拒绝未知 job、再 `wait`；`Job::wait` 对已终态立即返回（`service.rs:58-61`、`job.rs:172-174`）。残留：`JobEventDto` 无初始快照/进度重放；前端 start 后若 `readStatus` 失败会跳过订阅（`NativeConnection.tsx:190-195`）。 |
| A03 | P1 开放 | **UI/命令可达 fixed；执行面 partial** | 取消按钮只受 `cancelling/!jobId` 限制（`NativeConnection.tsx:223-248`）；后端 `cancel` 运行中可达（`lib.rs:426-438`）。残留：提交阶段、冷却 sleep、sidecar 请求不检查取消，`cancel` 返回 true 时终态仍可能 `Succeeded`。 |
| A04 | P2 开放 | **partial** | `offer_progress` 对所有 `InstallEvent` 一律 `try_send`，满即丢（`orchestrator/lib.rs:446-462`）；`Job::record` 在有损 mpsc 之后（`app/install.rs:330-333`）。终态结果通道可靠，但 `status.progress` 与 `failed_files` 仍可少计/缺失。 |
| A05 | P1 开放 | **partial** | 心跳、token 校验、接管复核已落地（`lock.rs:233-246,311-348`）；但 GC 检查与删除分离（`gc.rs:98-106,131-135`）、读者不持锁、staging 复制不持锁、Drop 仍有读 token 后按路径删除的窄窗口。 |
| A06 | P2 开放 | **fixed** | `appendEventTail` 固定 200 条（`eventTail.ts:1-4`；`NativeConnection.tsx:102-104`），卸载 abort。残留只是每消息全表重渲染与读屏播报噪声，不是无界增长。 |

## 2. 分模块审查

### 2.1 ylmcl-core

**职责与正面结论**：版本继承、规则求值、库/参数计划、实例文档全部是纯函数；`SafeRelativePath` 拒绝绝对/UNC/盘符/`..`/Windows 保留名；classpath 遇到不安全路径报错而不是跳过；golden 来自旧 C# oracle，覆盖 5 个场景的 classpath/jvm/game args，属于有效回归锁。

**发现**

- **C1 P2 空占位符被丢弃，`--clientId` 与 `--xuid` 相邻**：`arguments.rs:121-122` 把 `${clientid}`/`${auth_xuid}` 映射为空串，`arguments.rs:316-321` 过滤空串；golden 中已出现 `clientId","--xuid","--userType"`。所有 1.16+ 计划受影响。若 joptsimple 把 `--xuid` 当作 `--clientId` 的值，参数语义被污染；若严格解析则启动失败。现有 golden 把该形状固化为期望值。[已复核]
- **C2 P2 规则类型错误静默放行**：`context.rs:93-95,110,137` 在 `rules` 非数组、`os` 非对象、`features` 非数组时返回 true/忽略条件。`{"action":"disallow","os":"osx"}` 会变成全平台生效，allow 会变成无条件启用；这类输入不会进入任何 `PlanError`。[静态]
- **C3 P2 旧版 Java 主版本启发式错误**：`values.rs:65-80` 的 `legacy_java_major` 让 `1.20.5/1.20.6` 命中 `starts_with("1.20")` 返回 17（实际需要 21）；不以 `1.`/`26.` 开头的目录名一律兜底 21。缺少 `javaVersion` 的整合包/旧文档会在启动时才以 `UnsupportedClassVersionError` 失败。[静态]
- **C4 P2 占位符二次展开**：`arguments.rs:100-104,127-133` 按表顺序多轮 `replace`；玩家名包含 `${auth_access_token}` 时会被后续键再次展开，token 进入 `--username`。当前离线 token 无凭据价值，但接入微软登录后会变成真实泄漏面。[静态]
- **C5 P2 父版本解析失败被静默降级**：`launch.rs:416-421` 的 `Err(_)` 只保留子文档的库与参数。父 JSON 损坏、缺失或继承成环时仍产出可执行计划，运行期才以 `NoClassDefFoundError` 失败，错误不指向缺父；与“拒绝而非静默降级”的原则冲突。[已复核]
- **C6 P2 logging 参数从未进入 JVM**：`install_plan.rs:1355` 保存 `logging.argument`，`arguments.rs:93-94` 支持 `${path}`，但 `launch.rs:239` 永远传 `log_config: None`。官方 `-Dlog4j.configurationFile` 不生效，下载的 `cache/log4j2.xml` 成为孤儿；1.20.1 与 26.3 还共用同一路径，补齐后可能互覆。[已复核]
- **C7 P2 安装/启动库合并键不一致**：安装键含 version（`install_plan.rs:807-836`），启动合并键不含 version（`libraries.rs:341-371`）。父子文档对同一 `group:artifact` 声明不同版本时，安装只装一个、marker 保留两个、启动又折回一个；父文档 `-p` 引用的旧 jar 可能没有安装。[静态]
- **C8 P2 资产/警告出口不完整**：子文档 `assetIndex` 为 `{}` 或缺 url/sha1 时不回退父值（`install_plan.rs:895,921`）；只有 `assets` 没有 `assetIndex` 的旧版本资产不会安装；`Virtual/MapToResources` 在正常管线不可达；`PlanWarning` 生产端无人消费。结果是“资产缺失但安装成功”。[静态]
- **C9 P3 其它**：`RuleEnvironment::default()` 固定 windows/x64/10.0.22631（`context.rs:59-73`）；server 参数用 `rfind(':')` 拆裸 IPv6（`arguments.rs:371-399`）；`safe_name` 不查 Windows 保留名且截断后会碰撞（`values.rs:116-134`）；`-Xmx` 与 extra JVM/GC 参数的优先级冲突（`arguments.rs:204-245`）；install 链上限 16 与 launch 8 不一致；sidecar 只允许 4 个 loader 前缀；`VersionGraph::insert` 同 id 静默覆盖。

**测试质量**：golden 是独立基线（不是复制实现），但只覆盖计划字段，不含安装文件清单/校验和/大小；缺二级继承、缺父/成环、空 rules、类型错误、logging、partial assetIndex、home≠game；`launch_plan.rs` 与 parity 测试会写仓库内 `fixtures/home`、`fixtures/temp`。

### 2.2 ylmcl-storage

**职责与正面结论**：`AtomicFile` 同目录临时文件 + `sync_all` + 校验 + rename；事务有 Staging/Applying/Committed/Aborted 状态、硬链接/复制备份、`.applied` marker、以 manifest 的 `Committed` 为准；`recover` 对 `Applying` 回滚、对 `Committed` 清理。方向正确，测试明确否定了“内容相同=已提交”和“legacy marker 可删”。

**发现**

- **S1 P1 A01 提交证据被提前删除**：`install.rs:511-561` 在 `557-558` 写 `Committed` 后，`559` 立即 `cleanup()`；`691-697` 删除整个 staging（含 manifest 与备份）。`transaction_commit_state` 在 `196-205` 对“目录不存在”返回 `Ok(None)`；natives 把 `None` 与 `Uncommitted` 同判 false（`natives.rs:519-523`）→ `rollback_record`。窗口 A 是 commit 清理后、`journal.finish` 前崩溃；窗口 B 是 `finish_record` 删 `previous` 失败（占用/杀软），journal 保留，下次仍得 `None`。后果：升级回滚新 natives、首次安装删除新树，而版本 JSON/marker 已提交。[已复核]
- **S2 P2 “已校验”部分只核尺寸，且不 fsync**：`stage_part_verified`（`install.rs:413-459`）只比较 size，不重算 SHA-1；`publish_part` 的 `fs::copy`/rename 没有 `sync_all`，而 commit manifest 是同步落盘的。掉电/蓝屏后可能 manifest 已 `Committed`、目标文件却是零页/截断；恢复对 `Committed` 不再校验。对比 `stage_file` 走 `AtomicFile` 是安全的，生产路径恰好绕开了强保证。[已复核]
- **S3 P2 `Committed` manifest 写失败不立即回滚**：`install.rs:555-560` 的 `?` 直接返回 Err；已应用的 targets（含 marker）留在磁盘，依赖“下次 recovery”按 `Applying` 回滚。但 orchestrator 在 `815-822` 立刻回滚 natives，本次失败后磁盘上是“新游戏文件 + 旧 natives”。如果用户在下次安装前启动，可能运行混合实例。[已复核]
- **S4 P2 cleanup 失败被吞，可能把已提交误判为未提交**：`install.rs:559` 的 `let _ = cleanup`；若 manifest 已删而残余目录删除失败，`transaction_commit_state` 的 `dir.is_dir()` 分支（`199-203`）会返回 `Uncommitted`，叠加 journal 未清即 A01 变体。[已复核]
- **S5 P2 manifest 路径校验失败会让安装永久失败**：`install.rs:836` 的 `validate_manifest_entries(&manifest)?` 对任一 `..`/非 UTF-8 名称返回 Err；orchestrator `1006` 的 `?` 让该实例永远无法恢复，只能手工清理。现有测试反而固定了这个行为。[静态]
- **S6 P2 storage 自身不持锁**：`InstallTransaction` 不检查同目标在途事务，唯一互斥是 orchestrator 的 `InstallLock`。绕过 orchestrator 直接调用 API 会出现双写/交叉备份；当前只有测试直接调用。[静态]
- **S7 P3 路径与持久化细节**：`ensure_unique` 只按 Path 精确比较，Windows 大小写不同的 `a.jar`/`A.jar` 会落到同一目标；`ensure_within_root` 在 `create_dir_all` 之后才校验，预置 junction 可先创建外部目录；`rollback_entry` 完全没有 canonical 校验；只读/占用目标 rename 失败即整单回滚且无专门错误分类；崩溃残留 `.ylmcl-*.tmp` 无 GC；仅支持 SHA-1，core 要求恰好 40 hex 而 storage trim 后按 20 字节判断；`JsonTransaction` 生产未使用。

**测试质量**：`install_transaction.rs:50-62` 的 `commit_publishes_artifacts_and_the_json_marker` 明确断言提交后事务目录为空——这把 A01 的证据删除写成预期，重犯 A01 仍然全绿；缺“Committed 目录残留→保留目标”“commit 成功但 journal pending”“cleanup/fsync/rename 失败注入”；`drop(tx)` 只覆盖无 manifest 路径；atomic 并发测试是同一任务内 `join!`，不是多进程。

### 2.3 ylmcl-download

**职责与正面结论**：真实本地 TCP 测试注入了 404/500、429+Retry-After、坏校验、206 续传、忽略 Range 回 200、416、慢 body、并发上限与预取消；下载层是唯一哈希校验点，通过后才 `atomic_replace`；`Accept-Encoding: identity`，续传最终整体校验。这些是有效设计。

**发现**

- **D1 P1 A05 锁/GC 不闭合**：`gc.rs:98-106,131-135` 先 `is_locked` 再 `remove_file`，两步之间不持锁；更关键的是读者不持锁——缓存命中在 `orchestrator/lib.rs:1316-1344` 直接看 `blob.is_file()`，`stage_cached_blob`（`1906-1920`）与 `stage_blob` 的复制都在 `BlobLock` 释放后。GC 可删除正在复制/待 staging 的 blob；`lock.rs:243-244` 的 Drop 先读 token 再按路径删除，窄窗口可删掉新持有者的锁；`takeover_stale`（`311-348`）在存活 owner 心跳停 30s（休眠/时钟前跳/网络盘）后仍会接管。[已复核]
- **D2 P2 零字节产物永远无法安装**：`manager.rs:336-341,924-927` 当 `part_len=0 == expected.size=0` 时走“命中”，但 part 不存在时 `hash_file` 报 `StorageError::Io` 且被当 fatal，不再尝试网络。`size=Some(0)` 的文件除非预先存在 0 字节 part，否则必失败。[静态]
- **D3 P2 取消检查缺失**：等信号量、冷却 sleep（默认 60s）、重试退避（≤5s）、等响应头（10s）、body 单块空闲（30s）都不检查取消（`manager.rs:415-425,395-409,506-515,575-597,711-721`）。Ctrl-C/Tauri 取消后单文件最长数十秒才退出，多文件并发时整体取消明显滞后。[静态]
- **D4 P2 错误只保留最后源的最后一次**：`manager.rs:436-440,468-484,538-540` 不聚合各源；官方 403 后镜像 5xx 时用户只见镜像错误，排障信息丢失。[静态]
- **D5 P2 文件级失败污染 host 健康度**：`health.rs:306-343` + `manager.rs:483` 把 404/403、本地 IO、大小/校验不符都记到 host；阈值 4 次/180s。可选库或镜像未缓存产物会让整台源进入 120-300s 冷却，后续文件 `AllSourcesCooling` 失败。[静态]
- **D6 P2 续传速度样本虚高**：`manager.rs:804,944` 用“整文件字节/仅剩余传输时间”采样；3 个样本即可把慢镜像排前并清空失败记忆，排序失真。[静态]
- **D7 P3 其它**：发布成功后删 meta 失败会以 `?` 把已落盘下载报成失败（`937-938`）；206 缺 `Content-Range` 时不校验实际起始偏移（`634-645`）；服务端拒绝 Range 不降级为普通 GET（`606-630`）；`Retry-After` 只解析整数秒且被 `max_backoff=5s` 截断；`eprintln!` 直写 stderr 绕过事件通道；测试有 `≥900ms`/`<700ms` 等墙上时间断言，`max_active<=2` 在并发度为 1 时也通过，`localhost` 与 `127.0.0.1` 混用依赖 DNS。

**测试质量**：`/empty` 与 `/cancel` 端点已实现但从未使用，恰好对应 D2 与“传输中取消”两个未测路径；缺重定向、中途断连、If-Range、Range 被 400/501 拒绝、全源失败的错误选择、发布后 meta 清理失败、进度事件断言；Mock 只记最后一次 Range。

### 2.4 ylmcl-orchestrator

**职责与正面结论**：安装状态机与事件、并发 staging、sidecar、natives、恢复、锁分离清晰；测试里有真实 stall + 墙上时间证明 abort、并发上限、冷却源不再请求、双 launcher 共享缓存、并发失败保留 part、取消竞态，47 个集成测试不是摆设。

**发现**

- **O1 P1 A01（同 S1）**：`install_internal` 在 `815` commit、`832` finish；storage 在 commit 内已删 manifest。`finish` 失败在 `833-837` 只打 warning。恢复顺序 `natives::recover`（`986`）先于事务 recover（`1006`）是对的，但“事务目录是唯一提交证据”与“commit 内删除证据”自相矛盾。[已复核]
- **O2 P2 A04 控制事实可丢**：`offer_progress`（`446-462`）对 StateChanged、Recovery、Planned、FileStarted/Staged/Skipped、FileFailed、Failed、Committed 一律 `try_send`，满即丢；`emit`（`2049-2053`）无优先级/重试。`Job::record` 在 mpsc 消费端（app `install.rs:330-333`），位于丢包点之后。确定性场景：Skip 循环（`1226-1239`）无 await，重装几千文件时同步灌入，超过 1024 即丢。终态 `JobOutcome`/`wait`/`status.outcome` 可靠，但 `progress.completed` 与 `failed_files` 不可靠；丢 FileFailed 后只剩 `Failed{failures:N}`，无法恢复“哪些文件”。[已复核]
- **O3 P2 虚拟副本失败不发 FileFailed**：`lib.rs:1360-1370` 只 push 失败、发 `FileSkipped`/不发 `FileFailed`，终态 `N file(s) failed` 可多于事件流条数；retry-skip 项（`1246,1294`）同样只入 failures。[静态]
- **O4 P2 重试轮重放 Planned，进度倒退**：`669-770` 重跑整个 `install_inner`，Planned/StateChanged/FileStarted 全部重发，`id` 从 1 重排（`1614`），`Job::record` 把 progress 重置为 0；订阅端看到进度倒退与同 id 复用。[静态]
- **O5 P2 无法校验的 journal 永久阻塞安装**：`995-1002` 只告警并继续完整下载/暂存，最后在 `publish` 处硬失败；没有 CLI/API 解除，消息让用户“resolve it”。[静态]
- **O6 P2 陈旧 previous 清理失败会删掉当前树**：`natives.rs:279-288` 在 `remove_dir_all(previous)` 失败时尚未移动 destination，`publish` 的 rollback 调 `rollback_tree`（`301-318`），后者只凭 `previous.exists()` 就删除 destination，再把残留/半删的 previous rename 成 destination。一次失败安装可能用陈旧备份替换仍在使用的 natives。[静态]
- **O7 P2 陈旧 staged 会混入新树**：`lib.rs:1429` 的 `let _ = remove_dir_all(&natives_staged)` 忽略失败后直接 `create_dir_all` 并叠写；残留来自上次崩溃或回滚失败，最终被 commit 发布且不在任何校验里。[静态]
- **O8 P2 InstallLock 在 Unix 上空转**：`lock.rs:173-176` 的 `try_lock` 恒 `Ok(true)`、`unlock` 空实现；固定 `.staged/.previous` 命名以“install lock 单写者”为前提。真实入口由 app 的 `.ylmcl-runtime.lock` 兜底，故对 GUI/CLI 主路径是纵深防御缺口，对本 crate 直接宿主是实洞。[静态]
- **O9 P3 其它**：`Committed/Succeeded` 在整次 cache GC 之后才发，GC 慢时 UI 长期停在 Committing；circuit 打开后返回 CircuitOpen 的在途文件既不记失败也不发终态，留下悬挂 FileStarted；`InstallTransaction` 无 Drop，父任务 panic 会留 staging；64 个失败上限/计数不符被报成 `TaskPanicked`；zip 解压是 async 上下文里的同步阻塞 IO；zip 只拒绝 Root/Prefix/Parent，未处理 Windows 保留名、尾随点/空格、ADS 冒号；无 CRC 校验，重复条目后写覆盖，大小写冲突后写覆盖，总量上限是按归档 2GB 而非全局。

**测试质量**：48 个测试（47 tokio + 1 同步，1 ignored），对抗性测试质量较好；但 `natives.rs` 单测用 `Fixture::commit_state` 手写 `Committed` manifest（`604-611`），而生产路径 commit 后该目录已被删除——测试证明的是一个实际不可达的状态，正好绕过 A01。没有“真实 commit + finish 失败/中断 + recover”的组合；没有成功路径断言 natives 内容；zip 遍历/绝对路径/UNC/ADS 全无测试；锁测试是单进程，Unix 分支必然失败。

### 2.5 ylmcl-contract

**职责与正面结论**：DTO 全 snake_case，`JobEventDto`/`JobOutcomeDto` 有明确的 tag；未知请求字段忽略、缺必填/枚举错报错；壳的 12 个命令与前端实例 gateway 的名称/参数/返回逐项一致；实例 schema>1 拒绝且保留原文件，未知组件列出但 install/launch 拒绝。这是本轮接合的真实成果。

**发现**

- **K1 P2 错误分类过粗**：`lib.rs:792-869` 没有 Timeout/Conflict/NotFound；`LockTimeout`、`TargetConflict`、`PathEscape`、`InvalidSource`、`Plan`、404 折叠成 `InstallFailed`/`InvalidArgument`；脚本无法区分可重试冲突、未找到与参数错误（`app_service.rs:1020` 还把冲突固定成 InvalidArgument，CLI exit 2）。[静态]
- **K2 P2 订阅没有初始快照**：`commands.rs:371-386` 只有 Progress/ProgressDropped/Finished；页面必须另调 status。虽然壳的 `subscribe_job` 已用 status+wait 补终态，但“开始订阅前已经发生的进度/失败文件”永远不重放，也没有 `snapshot` 语义。[已复核]
- **K3 P2 前端 `StartInstallRequest` 缺 `instance_id`**：`tauriGateway.ts:4-10` 没有 v21 新增字段（`commands.rs:139-152`），GUI 仍只能以 ad-hoc version/game_dir 安装，实例安装走另一命令；类型漂移不会被 `tsc` 测试发现（tests 不在 tsconfig include）。[静态]
- **K4 P2 契约版本自相矛盾**：`CONTRACT_VERSION = 1`（`lib.rs:51`，测试还断言 1），但多处文档写“Since contract version 20/21”（`commands.rs:19-43`、`325-361`）；`check_peer_version`/`CONTRACT_VERSION_FIELD` 无生产调用，按文档发 21 会被判 `PeerTooNew`。[已复核]
- **K5 P2 `LaunchReport` 双序列化**：JSON 版（`lib.rs:474-512`）恒有 `exit_code:null`、条件加 `session_id`/`log_path`；serde 版（`commands.rs:266-295`）省略 `exit_code` 与可选字段。同一 DTO 两种 null/缺失语义，测试 `lib.rs:1319` 固化了 null。[静态]
- **K6 P2 CLI 手写事件词汇**：`cli/main.rs:803-827` 自己写 `progress_dropped`/`lagged`，而 contract 通道用 `kind`；同一事实两套协议，按 `event` 解析会遇未知值。[静态]
- **K7 P3 其它**：`FailedFile.path` 与事件流截断规则不一致（640B vs 4096）；`CommandError`/`InstanceIssue` 含绝对路径与完整 URL，UI 直显；`InstanceSource` 默认 Official、`installed/selected/install_revision` 默认 false/0、`released` 用 RFC3339 而实例/会话用 unix_ms、u64 无 2^53 上限声明；未知 kind 的 `describe` 无 default。

**测试质量**：精确 JSON 断言只在 CLI 少量用例；多数 DTO 只 round-trip，字段改名不会被发现；实例/会话没有跨语言 golden；TS 测试只 mock IPC，不校验 Rust 输出；缺 late-subscribe、终态超越 progress、mpsc 丢弃后的 status、冲突码、旧壳兼容用例。

### 2.6 ylmcl-app

**职责与正面结论**：`AppService` 是唯一业务入口；任务持有取消/进度/结果；install pipeline 的 panic 转失败（在 unwinding 下）；`Job::finish` 用 `send_replace` 保证“完成后订阅仍立即得到终态”；实例文档有 schema/迁移/未知组件拒绝；运行会话有稳定 session id/pid/owner/日志/状态；真实短命进程测试存在。

**发现**

- **A1 P1 跨入口会话隔离**（同 1.1 第 2 条）：`runtime.rs:65-96` 中 `for_instance` 的 `sessions_dir = instance.dir/runtime/sessions`，`for_game_dir` 的是 `game_dir/.ylmcl/runtime/sessions`；两者只有 `key` 和 lock 路径相同。`ensure_previous_session_is_settled`（`660-676`）只读本入口目录。`instance launch` 不等待时 CLI 退出即释放文件锁，legacy 入口可再次启动/安装同一 game dir。测试 `runtime.rs:1209-1218` 只断言 `key` 相等，没有断言 sessions 目录一致，正好掩盖了问题。[已复核]
- **A2 P2 spawn 成功到 Started 落盘之间的窗口**：`runtime.rs:915-947` 先 `command.spawn()`，后构造并 `write_session`。launcher 崩溃/断电时游戏在跑但没有任何会话证据，进程死亡又释放锁，下次可重复开游戏。窗口窄，但真实。[已复核]
- **A3 P2 所有权只凭 PID**：`runtime.rs:349-425` 用 `owner_pid`/pid 与 `process_alive` 推断；记录没有进程创建时间/启动令牌。PID 复用会误判 alive；Windows 退出码 259 被当作 STILL_ACTIVE；`Lost + alive=true` 或 `process_alive=None` 会永久阻塞该 scope（`694-720`）。[静态]
- **A4 P2 非等待路径用旧快照派生状态**：`runtime.rs:985-995,598-616` 用内存 Started + 当前 active 集；monitor 若先落盘并 release，`owner_pid==self` 被当作 Exited，状态变 Lost，launch 返回 “lost ownership” 失败，而磁盘记录是 Exited。快速失败的 JVM（缺库）可触发误报。[静态]
- **A5 P2 monitor 生命周期无兜底**：`runtime.rs:961-973,1094` 未保留 JoinHandle；monitor panic 或 runtime 关闭会跳过终态写与 release，也不 kill child。`--timeout 18446744073709551615` 会在 `Instant + Duration` 溢出 panic；长驻进程里该实例永久 “already has running session”，游戏成为孤儿。[静态]
- **A6 P2 一条坏会话记录砖化 scope**：`runtime.rs:666-676` 对任一不可读/更高 schema 的记录直接返回错误，提示“确认后重试”，但应用内没有隔离/归档 API；重试永远不能成功。[静态]
- **A7 P2 只读命令有写副作用且不持 scope 锁**：`instances.rs:597-628,671` 的 list/find 会迁移 schema 0、按 id 重命名目录并写盘；与安装并发时可能移动正在使用的目录。[静态]
- **A8 P2 Java 探测同步且无超时**：`launch.rs:284-342` 即使显式 Java 已匹配也不提前结束，最多探测 24 个候选；`java -version` 用同步 `output()`，在 async launch 内持有 scope 锁。伪造/挂起的 java 可无限阻塞并阻止该实例安装。[静态]
- **A9 P2 启动只查 JSON/client jar，不查 classpath**：`launch.rs:81-86` 与 `core/launch.rs:111,576-588` 用 `exists=|_|true` 构建 classpath，`retain_existing()` 无调用者；缺库时仍 spawn 并报 `ProcessStarted`，随后 JVM 退出。[静态]
- **A10 P2 A02 前端残留**：后端已 fixed，但 `NativeConnection.tsx:190-195` 在 `startInstall` 后先 `await readStatus` 再 `followJob`；status 一次失败就跳过订阅，任务仍在跑但页面无事件流。[已复核]
- **A11 P2 A04 残留**：见 O2；`status.progress`/`failed_files` 可少计，终态 `outcome` 可靠。[已复核]
- **A12 P2 A03 执行面残留**：`lib.rs:426-438` 的 cancel 只看 job 是否 finished；提交阶段已无 `check_cancelled`，冷却 sleep（orchestrator `697-702`）与 sidecar（`install.rs:286`、`orchestrator:343-380`）也不检查。`cancel` 返回 true 时终态仍可能 `Committed`；取消后的 abort 只回滚事务，cache/.part 保留，无测试断言残留与锁释放。[静态]
- **A13 P2 `record_install` 失败只 eprintln**：`lib.rs:398-407` 安装成功但实例文档写失败仍把 job 标 `Committed`，实例 `install_revision/last_install` 不更新；UI 与后续启动看到的状态与真实安装不一致。[静态]
- **A14 P2 asset index 两次下载/解析**：`install.rs:257-271` 与 `orchestrator:1119-1176` 各下载/解析一次；prepare 只用 `sources.first()` 且不校验 version doc 的 sha1/size，绕过镜像/fallback，首源 404 即失败。[静态]
- **A15 P3 其它**：只内存保留 5 个 job，重启/淘汰后 status unknown；`start_install` 在 inner 锁内做同步 ScopeLock/读 session，短暂阻塞 status/cancel；`java.major`、`identity.uuid`、`retain_existing` 未消费/死代码；`select` 写 `launcher.json` 无锁且错误被吞；会话记录/日志从不清理；id 只拒绝精确 CON/PRN/COM1-9/LPT1-9，`layout.game` 允许 `CON`/`game.`/COM0 等；`timeout_ms` 在 `wait=false` 时静默忽略。

**测试质量**：真实进程覆盖 launch/runtime/CLI，但 hook 绕过 Java 与参数/classpath，未断言 stdout/stderr 落盘、缺库运行、Lost+alive=true、process_alive=None、跨入口记录、spawn 窗口、PID 复用、rename 持锁、日志内容与清理；`ping -n 4` 约 3s 对 6s 轮询上限偏紧，存在抖动。

### 2.7 ylmcl-cli

**职责与正面结论**：CLI 与 Tauri 直接共用 `AppService`，不通过子进程转接业务；JSON 模式的事件/状态行逐行写 stdout，子层日志走 stderr；`instance create/list/show/rename/select/install/launch/sessions` 已接真实 app；真实二进制测试存在。

**发现**

- **L1 P2 Ctrl-C 处理可能让进程无法用 Ctrl-C 退出**：`main.rs:559-600` 只在 Windows、只在安装任务启动后安装 handler；handler 对**所有** ctrl 无条件 `return 1`、从不卸载，取消只是置 token。任务处于不检查 cancel 的阶段（natives/提交）、或任务已结束而 stdout 管道阻塞时，Ctrl-C 永不生效，只能关控制台/杀进程。`launch --wait` 完全没有 handler；非 Windows 是空实现。[已复核]
- **L2 P2 `--wait` 一律返回 0**：`main.rs:608-629` 成功分支恒 `EXIT_OK`；子进程退出码只在 `LaunchReport` 里。README:95 写“`--wait` 返回退出码”，超时也是 0（仅 JSON `timed_out` 可见）；`print_launch` 还用 `elapsed_ms` 拼 “did not exit within … ms”，被信号杀死的子进程会被说成超时。[已复核]
- **L3 P2 `take_value` 接受下一个 flag 作为值**：`lib.rs:95-103` 只检查存在且非空；`--game-dir --json` 会把 `--json` 当路径，在本该报 “requires a value” 处创建目录并静默关掉 JSON。没有 `--`、没有 `--flag=value`，重复单值参数后者静默覆盖。[已复核]
- **L4 P2 argv 处理脆弱**：`main.rs:23` 用 `env::args()`，非 UTF-8 argv 直接 panic（101、无 JSON）；`main.rs:46-51` 只认 argv[0]，`--json instance list` 落入 install 解析。[静态]
- **L5 P2 子命令静默忽略参数**：`instance.rs:256-269,318-347` 中 `--id` 在 create/list、`--name` 在 list/select/install/launch/sessions 被接受后丢弃（`instance create --id i-1` 实际生成别的 id）；`instance.rs:61-63` 漏掉实际接受的 `--config/--lock-timeout/--verbose`；顶层 usage 完全不提 instance/sessions。[静态]
- **L6 P2 配置与路径语义**：`main.rs:67-99` 在 launch 分支前读取并打印 “concurrency/download source”，坏配置反而阻断 launch；`prepare_game_dir` 在 launch 前建目录，而 `run_launch` 用未绝对化的 `args.game_dir`，打错路径会先建空目录。`config.rs:134-169` 默认配置在 exe 旁（Program Files 常不可写）或 `YLMCL_CONFIG`，两者不存在时静默回落；`182-221` 严格未知键且无 schema 版本，新版写的配置让旧二进制 exit 2，错误不带路径。[静态]
- **L7 P2 `--source` 持久化与契约矛盾**：`main.rs:374-379` 写 `id=kind.to_string()`、`adapter="cli-instance-create"`，与 contract `instances.rs:56-59`（id=具体来源、adapter=resolver 修订）矛盾；`app/instances.rs:185-195` 拒绝非 official 安装，CLI 仍对 `--source local/third_party` 报成功；实例安装也没有 `--assets-base`。[静态]
- **L8 P2 JSON 契约不闭合**：`main.rs:349-356,511-518` 的 instance/sessions 解析错误只写 stderr，stdout 无 failed 行；`main.rs:719-724` 忽略 stdout 写失败（`install --json | head` 断管后仍装完、exit 0、无终止行，`ConsumerClosed` 从未使用）；人类模式断管却 panic→101；`CommandError` 到 NDJSON 只传 `error.to_string()`，无 code。[静态]
- **L9 P3 其它**：生产二进制读 `YLMCL_TEST_PANIC`，环境残留即 panic；`lib.rs:338-344` 无条件把 `\` 换 `/`（Unix 会篡改合法文件名）；人类模式原样输出实例名/路径，ESC 可注入终端；`update.rs` 无调用点、URL 校验只查 `https://` 前缀且签名可选；panic=101 与 exit 2 同时表示参数错误/运行时冲突，脚本无法区分。

**测试质量**：`cli_args.rs` 只有 1 个真正起二进制的用例，其余是 parser/库函数；`cli_args.rs:503-515` 比较 CLI 与 contract 的 serializer，前者就是 re-export，断言永真；缺进程级 3/130/101、Ctrl-C、超时、断管、`--`、重复参数、非 UTF-8 argv；`instance_cli.rs` 取“最后一处以 `{` 开头的行”，容忍 stdout 污染，且继承父环境与 exe 旁配置。

### 2.8 React 前端

**职责与正面结论**：`runtimeGateway.ts:4-12` 是唯一模式入口；preview 与 native 不运行时回退；`store.ts` 是 preview 的单一状态所有者；事件尾部固定 200 条；`statusRefresh` 去抖/中止；`nativeTransport` 的 pre-abort/回调清理有测试；皮肤导入有 256KB/PNG 签名/64×64|64×32 前置校验。

**发现**

- **F1 P1 默认 native 构建是 preview**（同 1.1 第 5 条）：`frontend/.env:1`、`package.json:12-14`、`tauri.conf.json:9`、`runtimeGateway.ts:10-12`。桌面窗口隐藏 PREVIEW 角标（`App.tsx:352-378`），只剩 footer 小字（`App.tsx:439-444`）；`NativeInstances` 在该产物不可达。[已复核]
- **F2 P2 `nativeJobId` 永不清空**：`App.tsx:87` 初始化空串，`App.tsx:400-409` 每次回 home 都用它重挂 `NativeConnection`；`NativeInstances.tsx:264` 写入后从不清除。对已结束任务会重放订阅；超过 `RETAINED_JOBS=4` 后报 unknown job，事件被清空。[已复核]
- **F3 P2 start 后 status 失败跳过订阅**：`NativeConnection.tsx:190-195` `await readStatus` 失败即不 `followJob`，任务仍在跑但页面无事件流。[已复核]
- **F4 P2 “停止监听”误标“已结束”**：`NativeConnection.tsx:263-270,299-304` 把订阅结束当任务结束；任务仍在运行。[静态]
- **F5 P2 native 模式仍暴露 preview 入口**：`App.tsx:343-351` 的“快速前往”与 `507-556` 的命令面板仍可打开创建/账号对话框；这些 dialog 调用 native 下全部拒绝的 store，出现“真实模式内嵌演示表单”的混合态。[静态]
- **F6 P2 native 下 store 加载失败仍用演示默认值**：`store.ts:57-62` 加载失败；`App.tsx:122-152` 仍用 `DEFAULT_SETTINGS` 驱动主题/关闭策略。不是实例数据，但演示默认值进入了原生壳。[静态]
- **F7 P2 账号 URL trim/皮肤丢失**：`gateway.ts:427-444` 用未 trim 的 `serverUrl` 查 existing，随后 normalize 才匹配；同一 LittleSkin 账号以带空格的 URL 重存时找不到 existing，`existing?.skin` 合并失效，已有皮肤被静默丢弃。`store.ts:123-127` 在 mutation 成功但 refresh 失败时把整个动作报失败。[静态]
- **F8 P2 组件级测试为零**：`package.json:10` 只跑 `tests/*.test.ts`，没有 jsdom/testing-library；A02/A03/A06 的页面接线（取消可用性、start→status→subscribe、事件尾、切 job 清空）没有回归；`tests/` 不在 `tsconfig.json` include，`pnpm test` 不做类型检查，DTO 漂移不会被编译发现。[已复核]
- **F9 P2 真实实例表单校验弱**：`NativeInstances.tsx:300-341` 版本不参考 `list_versions`，Java 标注“绝对路径”但只传原串，离线名无 3-16 规则；错误要到安装/启动才暴露，且 `getErrorMessage` 直出英文后端文案。[静态]
- **F10 P3 组件细节**：`VirtualList/VirtualGrid` 同长度筛选保留旧偏移、增删跳顶、固定 rowHeight 与窄屏卡片不匹配；`Dialog` 的 ESC/遮罩/关闭不检查 busy，卸载后仍创建/删除并 notify；拖动选择可能误关 dialog；`PlayerModel/scene` 无 `webglcontextlost/restored`，错误永不清除；`ErrorBoundary` 不捕获异步错误且重试是整页 reload；`NativeConnection` 每条消息整表重渲染、`role=status` 整表播报；toast z-index 低于 top-layer dialog。
- **F11 P3 路径/ID**：`skinNavigation.ts:24-37` 固定 `dataDir()/YLMCL-rust/skins/...`，与壳的便携 `data-rust` 不一致；`App.tsx` 订阅 id 用 `Date.now()`，回拨会误拒；`gateway.ts:546` 裸 `crypto.randomUUID()` 无守卫；preview 存储损坏时整体重置为演示数据且无提示。

**测试质量**：9 个测试文件、约 52 个 `node:test` 用例，覆盖 store/gateway 持久化、statusRefresh 去抖/中止、eventTail 上限、nativeTransport 取消/退订、nativeInstances 参数/错误透传；无任何页面/组件渲染测试；`mockIPC` 绕过 Tauri 参数反序列化；`skins.test` 只测拒绝路径；`window.test` 只测 exit。

### 2.9 Tauri 壳

**职责与正面结论**：12 个命令全部转调 `AppService`，没有第二套安装状态；`subscribe_job` 先建 receiver、status 校验、再 wait；`Subscriptions` 按窗口 label 管理并在 `Destroyed` 清理；CSP 严格（无 `unsafe-eval`、无远程 connect），`withGlobalTauri:false`，capability 只给 main 窗口；无 shell 插件、无命令拼接。薄适配层方向正确。

**发现**

- **T1 P1 release `panic = "abort"`**：`frontend/src-tauri/Cargo.toml` 的 `[profile.release]`。app 的 `JoinError→Failed`（`ylmcl-app/src/lib.rs:376-397`）与壳的 `JoinError→CommandError`（`instances.rs:15-23`）只在 unwind 下成立；release 下任何任务/命令 panic 直接终止进程，前端只看到连接消失。`instances.rs` 经 IPC 可达的 `expect`（`app/instances.rs:1015-1017`，rename 二次读盘）是现实入口。[已复核]
- **T2 P2 没有退出生命周期**：`lib.rs:29-92` 无 `RunEvent::ExitRequested/Exit`；默认关闭策略为 exit（native 下 settings 加载失败，保持 DEFAULT_SETTINGS），关闭唯一窗口即进程退出，运行中安装被中断；job 仅内存保留，重启后 status 未知。[已复核]
- **T3 P2 无 single-instance**：固定共享 `%APPDATA%\YLMCL-rust` 的 cache 与 data_dir；CLI/第二个壳可并发写实例注册表，并把 A05 的缓存锁问题扩大到实例元数据。[静态]
- **T4 P2 默认 preview**：见 F1；壳本身没有“Tauri 环境拒绝 preview”的 fail-closed 检查。[已复核]
- **T5 P2 命令/Channel 无测试**：壳只有 3 个 lib 测试（订阅 supersede、实例重开），无命令层、Channel、Lagged、panic、窗口生命周期测试；`tauri::test` 未启用，文档验证路径只跑 `cargo check`。[静态]
- **T6 P3 其它**：`start_install` 在 async 命令里同步读实例注册表；`JoinError` 全映射成 `install_failed`（list/select 语义错）；订阅 ID 用 `Date.now()`、ID 0 永久不可用；`opener` 允许 `https://*/user/closet` 任意主机；`openPath` 可按关联打开 offline 目录内任意文件；ACL 固定 `$DATA/YLMCL-rust` 与便携 `data-rust` 不一致；`app.windows[0]` 与单窗口假设；`std::env::args()` 遇非 Unicode 参数会 panic。

### 2.10 测试、文档与安全横切

**测试**

- 正面：真实 tempdir、本地 TCP、真实 CLI/子进程、真实短命进程、取消/饱和/冷却/双 launcher 等对抗性用例存在；`cargo test`/clippy/fmt/壳 check 全绿；W-043 的实例持久化测试曾真实转红，说明不是全无牙齿。
- 关键缺口：A01 没有真实 commit+finish 失败用例，且 `install_transaction.rs:62` 把“事务目录为空”写成预期；A02 没有壳 `subscribe_job` 的“任务已完成再订阅/未知 job/status 后完成”回归；A03/A06 没有组件测试；A04 饱和测试只测 `offer_progress` 计数，绕过 `Job::record`，风暴测试用 65536 容量刻意避开丢包；A05 只有单进程锁测试与人工证据，无真实双进程/GC 交错。
- 弱断言：`app_service.rs:1001/1033` 冲突消息只查 `contains(id)||contains("busy")`；`:565-591` 取消只 sleep 150ms，MockServer 无命中计数，取消发生在请求前仍全绿；`job.rs:325/336` 测试名写 64，断言用私有 `MAX_FAILED_FILES`；`cli_args.rs:503-515` 的 serializer 自比永真；`instance_cli.rs:184-197` 只看 exit code。
- 隔离/稳定性：`launch_plan.rs:71-80` 与 parity 测试写 `fixtures/home`、`fixtures/temp`；有 150ms/600ms/6s 等墙上时间断言；`--test-threads=1` 是唯一文档命令，不能证明并行安全；`--test-threads=1` 不会让跨进程竞态消失。
- 文档口径：`ACCEPTANCE:73/76` 与 `ROADMAP:36` 仍写 306/1 ignored/21 target/前端 39；当前工作树是 352/1/22，前端静态约 52；`NATIVE-RUNBOOK:41/62` 仍写 39。`SUPPORT-EVIDENCE-R21:18` 已有 352/22，但主文档未同步。306 是 dcb31d0 基线，不能当作当前认证。
- fixtures：`fixtures/README.md:3-5` 声称 golden 由旧 C# oracle 生成，但仓内无 `LaunchOracle.cs`/`build_locked.ps1`，无生成脚本/hash/时间；golden 主要覆盖 launch 字段，不含 install 文件清单/校验和；无法独立复现 oracle。

**安全**

正面结论：路径防线分层（`SafeRelativePath`、canonical root+strip_prefix、目标父目录 ensure_within、虚拟资源路径逐一校验）；Zip Slip/绝对/UNC/盘符拒绝；下载层哈希门禁；镜像只映射 6 个官方主机且仅在 SHA-1 存在时启用；TLS/证书由 reqwest/webpki；CSP 严格；前端无 `dangerouslySetInnerHTML/eval`；皮肤 URL 强制 https、无凭据；当前不传 access_token，日志/事件不含 token。

发现（均需本地写权限或篡改 webview，不构成远程 P0）：

- **SEC1 P1 缓存“校验后复制”**：`orchestrator/lib.rs:1982-1997` 锁内校验 blob，返回即释放；`1906-1919` 直接 `fs::copy`，`storage/install.rs:413-459` 只核尺寸。本地可写 cache 的进程可替换同尺寸 jar/DLL，安装照常提交，启动即执行。默认 `%APPDATA%` 需同用户写权限；`--cache` 指向共享/网络目录时前提成立。
- **SEC2 P2 Tauri IPC 目录写原语**：`service.rs:20-25` 把 IPC 的 `game_dir`/`cache` 原样交给业务，`app/install.rs:89-111` 仅做 `absolute`，随后创建/写入 `<game>/{versions,libraries,assets,.ylmcl}` 与 cache blob。CSP 严格、无 XSS sink，故仅被篡改 webview/dist 可达；仍缺绝对路径/白名单校验。
- **SEC3 P3 本地输入**：zip 名称未做 Windows 归一化（`zip.rs:153-164` 的 ADS/保留名/尾随点）；metadata `bytes()` 无上限且允许 gzip（`metadata.rs:12-32`）；下载 URL 只 `Url::parse` 无 host 白名单；`timeout` 溢出 panic；`layout`/`safe_name` 的 `CON`/`game.` 可通过；游戏目录内 `versions/*/*.json` 被信任，可注入 `-javaagent`（需写游戏目录）；Java 发现会执行可写目录里的 `java.exe -version` 且无超时；缓存锁/GC 的 A05 仍是可用性/完整性问题。

## 3. 修复优先级建议

按“数据安全 > 发布完整性 > 可用性 > 诊断”的顺序：

1. **A01 证据生命周期**：commit 后不要立刻删除含 manifest/备份的 staging；让 `finish` 与事务收尾共享一个持久提交回执，或把 natives finish 纳入 commit 的收尾序列；`None` 不能作为“未提交”的充分证据。补“真实 commit 成功后进程死亡/ finish IO 失败 + recover 保留新树”的回归。
2. **统一会话记录位置**：instance 与 legacy 的 `SessionScope` 应把 session 记录落到同一 game 目录键下，或读取时同时扫描两个位置；补“一个入口启动后另一个入口不得再启动/安装”的双进程测试。当前 `runtime.rs:1209` 只比较 key，必须改成比较 sessions 目录/真实互斥。
3. **缓存锁/GC 读者围栏**：缓存命中、复制、staging 全程持锁或使用引用计数/租约；GC 删除时持同一把锁；`stage_part_verified` 至少可选重算 SHA-1；补双进程“持锁下载 + GC”探针。
4. **release panic 策略**：改用 unwind，或在 IPC/任务边界 `catch_unwind`，并移除 IPC 可达的 `expect`；否则 app 的 panic 隔离只是 debug 叙事。
5. **构建模式 fail-closed**：`native:build` 注入 `VITE_GATEWAY_MODE=native`；Tauri 环境下若检测到 preview，直接拒绝启动或显示不可忽略的演示标识；让 `NativeInstances` 可达。
6. 再处理 P2：A04 权威计数/失败事实、logging 参数、库合并键、asset index 完整性、Java 主版本启发式、CLI `--wait`/Ctrl-C/JSON、`nativeJobId`、spawn→record 窗口、实例 list 写副作用、natives 陈旧 previous、zip Windows 名称。
7. 最后处理 P3 与文档口径；把 306/39 更新为当前快照的 352/约 52，并注明前端未在本机执行。

## 4. 未能确认 / 审查边界

- 未做进程 kill、掉电、蓝屏、Windows 文件占用、杀软拦截注入；A01/A05/跨入口三条均为确定性代码路径推断，不是动态复现。
- 未在真实 Windows 双进程下验证 `FILE_SHARE_DELETE`、`LockFileEx`、junction/reparse point、PID 复用、进程创建时间；相关结论标为静态。
- 未运行前端测试/构建，未开真实 Tauri 窗口，未验证 Channel 参数反序列化、订阅前完成、Lagged、窗口关闭中断、WebView2 缺失。
- 未联网做完整安装，未启动真实 JVM/游戏，未验证标题画面/世界；R21 的真机证据不能替代本轮 Channel/实例/GUI 验收。
- 未验证 Forge/Fabric/NeoForge 的真实版本 JSON 与本仓 fixtures 的差异；C7/C8 的触发频率需真实样本确认。
- 未复核所有 P3 细节；报告中的 P3 用于排期，不作为阻塞判据。

---

本报告只读完成，未修改任何生产代码、测试或 fixtures。审查证据日志在 `target/review-probes/logs/`（本地产物，忽略目录），包括 `cargo-test.log`、`clippy.log`、`fmt.log`、`fmt-tauri.log`、`tauri-check.log`。
