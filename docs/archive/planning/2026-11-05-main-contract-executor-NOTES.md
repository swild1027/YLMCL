# contract-executor NOTES — R17-B 共享契约闭环（task-15）

基线 HEAD f7af8f4。写入范围仅 crates/ylmcl-contract/**、crates/ylmcl-cli/**（本文件另计）。
未 git commit / checkout / stash；未改 fixtures、harness、orchestrator、storage、docs、agents/LOG.md。
工作区仍有他人未提交改动（download/gc.rs、download/lib.rs+新 lock.rs、orchestrator/lib.rs+tests、storage/install.rs、Cargo.lock、README、agents/*、docs/FRONTEND-*、docs/ROADMAP.md、frontend/、agents/server-designer/ 等），未触碰。

## B1 成功/失败结果序列化收进契约
- crates/ylmcl-contract/src/lib.rs:415 concurrency_report_to_json(&ConcurrencyReport)
- crates/ylmcl-contract/src/lib.rs:429 outcome_to_json(&InstallOutcome)（从 CLI 原实现逐字段搬入：transaction_id/marker/recovery{cleaned,rolled_back,skipped}/files_installed/files_skipped/skipped_by_reason{already_valid,duplicate_target,duplicate_content}/bytes_downloaded/asset_objects/concurrency/quarantined/quarantine_left_behind/gc）
- crates/ylmcl-contract/src/lib.rs:460 done_line、:465 cancelled_line（CLI 不再手写 json!）
- crates/ylmcl-cli/src/lib.rs:17 pub use ylmcl_contract::{concurrency_report_to_json, outcome_to_json, done_line, cancelled_line, ...}；ylmcl_cli::outcome_to_json 路径保持可用
- crates/ylmcl-cli/src/main.rs:263-264 done 用 done_line；:278-279 cancelled 用 cancelled_line
- 兼容证据（未改测试，原样通过）：crates/ylmcl-cli/tests/cli_args.rs:307 outcome_serializes_to_the_done_contract（精确 JSON 快照）、the_cli_serializer_is_the_shared_contract_serializer

## B2 统一终态闸门
- crates/ylmcl-contract/src/lib.rs:114 pub enum TerminalOutcome { Done, Failed, Cancelled, Panicked, ConsumerClosed }（event_name：done/failed/failed/cancelled/consumer_closed）
- crates/ylmcl-contract/src/lib.rs:161 pub struct JobTerminal（Arc<Mutex<Option<TerminalOutcome>>>；claim 仅第一个赢家、outcome() 可读、consumer_closed()）；TerminalGate 保留不动以兼容既有 API/测试
- CLI 全链路共用同一个实例：crates/ylmcl-cli/src/main.rs:36 JobTerminal::default()；panic hook :339-342 claim(Panicked)；EventWriter :413/:417/:433 claim(Failed)；done :263 claim(Done)；cancelled :278 claim(Cancelled)；所有早退失败经 install_failure :371 / report_failure :375 claim(Failed)
- 顺带修复两个旧“多闸门”漏洞：旧 main.rs:342-345 install_failure 自己 new TerminalGate、旧 :114-117 resolve_version_url 失败分支新建 gate（会导致重复终止行/漏行）；现在全部同一闸门
- 测试（contract）：a_failure_and_a_panic_race_to_exactly_one_terminal（32 轮双线程 Barrier 恰一个赢家）、a_cancellation_beats_a_later_failure、a_duplicate_done_writes_exactly_one_line、a_closed_consumer_is_itself_terminal、terminal_outcome_names_map_to_the_ndjson_events、the_done_line_is_the_shared_outcome_serializer
- 进程级：cli/tests/terminal_line.rs a_panic_writes_exactly_one_terminal（YLMCL_TEST_PANIC=1 --json，stdout 恰 1 行 failed）原样通过

## B3 EventCoalescer 重写
- crates/ylmcl-contract/src/lib.rs:475 EventClass{Terminal,Progress,Control}、:489 event_class（穷尽 match：仅 Failed=Terminal；FileStarted/Staged/Skipped/Failed/Source/RetryStarted/RetrySkipped/NativesExtracted=Progress；StateChanged/Recovery/Planned/SidecarResolved/Concurrency/Committed=Control）
- lib.rs:511 PushOutcome{Flush,Buffered,Dropped,Backpressure,Closed}；:556 EventCoalescer（pending:VecDeque + terminal 槽 + terminal_seen + disconnected + dropped）
- lib.rs:617 try_push：满队列不再无条件 remove(0)；Progress 满时先丢最老 Progress 或直接 Dropped；Control 满时丢最老 Progress 换位，否则 Backpressure（不入队、调用方 drain 后重试）；Terminal 永不丢、满时先牺牲 Progress 再牺牲 Control，之后 terminal_seen 关闭后续业务事件；终态/断开后 Closed
- lib.rs:688 disconnect：释放缓冲并把丢弃计入 dropped；take 保证终端事件最后出队
- 测试：capacity_one_still_keeps_the_terminal_event、a_full_buffer_of_control_events_backpressures_and_drops_progress、a_slow_consumer_keeps_the_terminal_event_within_capacity、a_terminal_event_displaces_a_control_event_rather_than_being_dropped、a_closed_consumer_releases_the_buffer_and_rejects_later_events、no_business_event_is_accepted_after_the_terminal_event；既有 clamp / full-queue 两测试未改仍过
- 说明：EventCoalescer 目前尚未被 CLI 接线（CLI 仍直接消费 orchestrator unbounded channel）；本轮按 B3 只修语义+测试，接线属应用层后续

## B4 命令 DTO
- 新文件 crates/ylmcl-contract/src/commands.rs（319 行）
- commands.rs:108 StartInstallRequest{version:String, game_dir:PathBuf, cache:Option, concurrency:Option<ConcurrencyLimit>, source_mode:Option<SourceMode>} + new()；StartInstallResponse{job_id}、CancelResponse{job_id,cancelled}、JobProgress{completed,total?}、JobStatusSnapshot{job_id,state,progress?,error?}、ListVersionsResponse{versions}
- SourceMode{Auto,Official,Bmclapi}、ConcurrencyLimit{Auto,Guarded,Fixed{level}}，全 serde snake_case；错误复用 ErrorCode/CommandError；复用 JobStatus/VersionSummary（lib.rs 处补 serde derive）
- 模块文档明确写“DTO 已定义 ≠ 应用服务已可执行”，没有返回假结果的空实现；未引 tauri
- 测试 7 个（optional 字段省略/回填、全字段 round-trip、未知字段容忍、缺必填报错、错类型/未知枚举报错、版本范围、响应 round-trip）

## B5 协议版本边界
- commands.rs:39 MIN_CONTRACT_VERSION=1、:42 CONTRACT_VERSION_FIELD="contract_version"、:46 Compatibility{Compatible,PeerTooNew,PeerTooOld}、:53 compatibility()、:66 check_peer_version()（不兼容→CommandError::invalid_argument，message 区分 newer/older）
- 规则写进模块文档：新增可选字段（serde default）=兼容；删除/改义/改类型/新增枚举变体=破坏，必须升 CONTRACT_VERSION 并拒绝
- CONTRACT_VERSION 保持 1：本次只有新增类型/函数/可选字段，未删除或改义既有 wire 字段

## 验证（真实命令与结果）
1. cargo test -p ylmcl-contract -p ylmcl-cli --offline -- --test-threads=1 → contract 28 passed、cli lib 15、cli main 3、cli_args 23、terminal_line 1；0 failed。
2. cargo test --workspace --offline -- --test-threads=1 → 16 个 test binary + 6 doc-test 合计 256 passed; 0 failed; 1 ignored。
3. cargo fmt -p ylmcl-contract -p ylmcl-cli 已应用；cargo fmt --all -- --check 仍失败，差异全在他人未提交/新增文件：crates/ylmcl-download/src/lock.rs:177、:201，crates/ylmcl-orchestrator/src/lib.rs:1317（对方 rustfmt 后即可），不在我的写入范围，未动。
4. cargo clippy -p ylmcl-contract -p ylmcl-cli --all-targets --offline -- -D warnings → Finished，通过。
   cargo clippy --workspace --all-targets --offline -- -D warnings → 失败于 crates/ylmcl-storage/src/install.rs:1159 fn crash_fixture(...) too_many_arguments（8/7，他人未提交改动），未改。

## 未做/风险
- workspace 级 fmt/clippy 被他人文件阻塞（见上），本组范围已分别验证通过；需对应作者修两张 rustfmt 与 install.rs:1159。
- EventCoalescer 未接线（B3 只要求修正语义与测试）。
- 非 --json 人类模式不 claim 闸门（与旧行为一致；无 NDJSON 重复问题）。
