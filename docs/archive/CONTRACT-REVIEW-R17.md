# 第 17 轮契约独立复审 · B1 接合边界

审查人：gpt-reviewer。时间：2026-10-29。
基线：08c55cc；开始 HEAD 78e98d0，期间更新至 15f32a9（前端基线提交）。contract/CLI 相对 08c55cc 无差异。

本轮不修改实现、前端或路线图，不创建第二套 DTO。结论针对单安装任务；应用服务尚未交付，本报告不替其状态所有权或真实 Channel 接线验收。

## 结论

四命令请求/响应与共享结果序列化可以直接作为 B1 起点。现有契约测试通过，但不宜将 JobTerminal 与 EventCoalescer 原样组合为可重连的任务服务。

最小阻塞项：C01 传输断开抢占业务终态、C02 失败详情丢失。C03 的 bool push 在 B1 消费路径禁用即可先规避，显式 try_push 可用。C04/C05 是交付前需要处理或明确限制的事件完整性问题。无需重设通用协议。

## 实际验证

- cargo test -p ylmcl-contract --offline -- --test-threads=1：28 passed / 0 failed / 0 ignored；doc-tests 0 项，exit 0。
- cargo test -p ylmcl-cli --offline -- --test-threads=1：lib 15、bin 3、cli_args 23、terminal_line 1，共 42 passed / 0 failed / 0 ignored，exit 0。
- cargo check -p ylmcl-cli --offline：exit 0；对 CLI 参数顺序的初步疑点已排除，不列为发现。
- 六项公共 API 隔离探针：6 passed / 0 failed / 0 ignored。探针断言当前异常行为确实存在，不表示异常已修复。
- 一项 CLI EventWriter 白盒探针：1 passed / 0 failed / 0 ignored；在已记录 panic 终态之后，观察到普通 state 仍输出。
- 本次没有网络安装、Tauri 原生端到端或真实 worker panic 竞态的进程级验收；CLI 白盒验证的是事件 writer 的确定行为。

探针仅写 target：contract-boundary-review.rs、contract-cli-boundary-review.rs；日志为 contract-review-tests.log、contract-review-cli-tests.log、contract-cli-boundary-review.log。CLI 白盒副本来自实际 main.rs，追加一个测试，不改原文件。首次手选 rlib 遇到 serde_json 编译配置不匹配，之后使用 cargo build 的 compiler-artifact 清单选取一致依赖，成功复现；这不是工程依赖错误。

## 可以直接对接

1. 四命令 DTO：commands.rs:108–174 已有 StartInstallRequest/Response、CancelResponse、JobStatusSnapshot、ListVersionsResponse；含 source/concurrency/cache 选项，serde 缺字段和枚举错误有测试。足够承载单次安装，不需要另造命令体系。
2. 协议兼容检查：commands.rs:38–83 定义版本范围与检查。它是函数而不是自动握手，宿主入口仍需实际调用或建立同版本保证。
3. 结果与错误序列化：lib.rs:300–466,738–815，outcome/done/cancelled/event/error 共同入口已存在；CLI lib.rs:17–21 再导出，保持旧调用路径。纯序列化函数本身不竞争终态，调用方仍须正确使用 gate。
4. 终态互斥原语：lib.rs:161–200 的 JobTerminal 使用共享 Mutex，普通成功/失败/取消/panic 同一个实例竞争时只有一个赢家；现有竞争测试通过。
5. 显式背压：lib.rs:617–667 的 try_push 会在满控制队列时返回 Backpressure；调用方保留原事件（如预先 clone），flush 后重试，探针确认不丢该事件。
6. 失败终态的队列顺序：lib.rs:618–627,671–675，Failed 入队一次、排在批次末尾，之后的 push 被拒绝；take 后也不重新开放。

上述文件位置均位于 crates/ylmcl-contract/src/，除明确注明 CLI 的位置。

## 最小问题清单

### C01 · P1 · ConsumerClosed 被建模为业务终态，阻断重连后的真实结果【已复现】

位置：crates/ylmcl-contract/src/lib.rs:124–128,196–200；commands.rs:160–168；lib.rs:848–863。

条件：共享 JobTerminal 调用 consumer_closed()，之后安装实际提交成功。
观察：consumer_closed() 返回 true，claim(Done) 返回 false；gate 永久停在 ConsumerClosed。JobStatus 又只有 Running/Committed/Failed/Cancelled，没有与之对应的状态。将该 gate 当作 app 任务结果权威时，断开的 UI 会吞掉后台真实成功/失败。

这不是直接被映射成 Failed 或 Cancelled，而是错误占据了本应留给业务结束的状态槽。契约现有测试 a_closed_consumer_is_itself_terminal 恰好固化了这个行为。

最小接合要求：业务结果与订阅连接状态分开。B1 可在订阅断开时 disconnect 该订阅的 queue，不在业务 JobTerminal 上调用 consumer_closed；若策略决定取消，则由服务发出真实取消并等待结果。保留一个现有 DTO 权威即可，不需要新增通用协议。状态查询使用仍继续更新的任务记录。

### C02 · P1 · 文件失败详情被当成可覆盖进度丢弃【已复现】

位置：crates/ylmcl-contract/src/lib.rs:492–499,629–646；crates/ylmcl-orchestrator/src/lib.rs:577–588；commands.rs:160–168。

条件：容量 1，依次入队 a.jar 和 b.jar 的 FileFailed。
观察：take 只得到 b.jar，dropped=1。FileFailed 描述不同文件的唯一失败事实，不是同一计数器的新旧值。orchestrator 明确约定失败路径靠前置 FileFailed 列举，最终 Failed 只含 failures 数量；当前 JobStatusSnapshot 只有简短 error，也不能还原路径。

最小接合要求：FileFailed 等不可重建结果走可靠控制通道/背压，或由 app 保存完整结果并提供已有状态/结果路径恢复；需要实际覆盖恢复路径后才允许丢事件。不能仅显示“失败 N 个”却丢掉定位所需的 N 个路径。RetrySkipped 等也需要按是否可恢复重新分类，不等同于普通字节进度。

### C03 · P2 · bool push 掩盖背压拒绝，调用方 flush 后已经丢失原事件【已复现】

位置：crates/ylmcl-contract/src/lib.rs:519–536,610–614,649–662。

条件：容量 1，依次用 push 加入 Planning 和 Downloading，不先 drain。
观察：两次均返回 true，但 take 只有 Planning。第二次的 true 表示“需要 flush”，不表示“已接收”；原事件按值消费，bool 返回值又丢失 Backpressure 身份。

最小接合要求：B1 adapter 使用 try_push；在调用前保留待送事件，Backpressure 后 drain/send 成功再重试；Dropped/Closed 与 Accepted 明确分支。bool API 不作为无损消费入口，后续可弃用或收窄文档。显式 try_push 的 flush/retry 已通过探针，不是整套队列不可用。

### C04 · P2 · 终态会静默挤掉已接受的 Control【已复现】

位置：crates/ylmcl-contract/src/lib.rs:481–483,714–730。

条件：容量 1，已接收 StateChanged(Downloading)，随后接受 Failed。
观察：只剩 Failed，dropped=1。与“控制事件不丢”的注释不一致，admit_terminal 在没有进度可丢时直接 pop_front。终态自身保住了，但无损控制事实承诺没有成立。

最小接合要求：明确哪些控制状态可由终态/快照覆盖；对必须送达的控制事实，终态先触发 drain 或使用有界独立终态槽，不能无条件删除。B1 不把该队列当唯一业务事实存储。

### C05 · P2 · CLI 的 panic 终态之后仍会输出业务事件【白盒复现】

位置：crates/ylmcl-cli/src/main.rs:339–347,426–439；crates/ylmcl-contract/src/lib.rs:618–627。

条件：panic 路径已经 claim(Panicked) 并输出 failed；writer 随后收到普通 StateChanged(Staging)。
观察：白盒探针输出先是 event=failed，随后仍有 event=state/state=staging。EventWriter 只在传入事件自身为终态时检查 gate，普通事件绕过已结束状态；CLI 也没有使用 EventCoalescer，队列的“终态后 Closed”保护不到 writer。

最小接合要求：业务事件最终发送点尊重任务终态，并覆盖已排队事件；Tauri adapter 不能仅凭独立 queue/gate 存在就声称终态后无事件。进程级 worker panic/其他在飞事件竞态仍需专门回归，本轮未声称该竞态已运行。

## B1 对接约束与待验事项

- 沿用现有 DTO，不额外定义第二套请求。单安装服务需要补的是实际验证和状态所有权，不是更多抽象。
- Fixed{level:0}、空 version/path、未知 job_id 属于 app 的业务校验；serde 能解析不代表请求合法。
- CancelResponse.cancelled 表示接受取消请求，不能替代最终 Cancelled；进入 commit 后的取消结果需要在服务中确定，不伪造取消成功。
- JobStatusSnapshot.error 与 state 的一致性、成功结果是否可在重连后查询，由 app 提供证据；当前类型能构造矛盾组合，不能把 DTO roundtrip 当成语义验收。
- Failed/Done/Cancelled 的业务终态通过一个 app 任务记录决定；每个订阅 queue 独立存在，不能每个窗口各有一个业务 JobTerminal。
- 通道绑定 job_id 与任务快照；当前裸 event_to_json 没有 job_id，B1 单安装可以以该任务专属 Channel 绑定身份，不要求本轮另造通用事件总线。
- EventCoalescer 的 16–50ms 是调用方轮询/flush 的节奏约定，并非自动定时器；只在 push 时检查时间，最后一条 Buffered 事件不会自己唤醒消费者。adapter 的定时 flush、断开、背压与关闭都需测试。
- app 返回 OrchestratorError::failed_files 时已有完整错误结果可用；在任何允许事件丢失的路径上，恢复结果的具体数据存储/查询仍未验收。
- CLI 当前普通 JSON 终态竞争共用同一个 JobTerminal；stdout 写错误被忽略（main.rs:383–388），human 模式也没有同样的业务状态记录。不能据此推断 UI 断开处理已经实现；CLI 输出与后台状态是不同验收。

## 应用服务交付后的复核入口

状态：未交付，未验收。后续复核具体服务提交：一个任务记录如何拥有结果；CLI/Tauri 是否调用相同 app 用例；UI 断开后任务能否提交并由 status 查到；控制/失败事件背压、定时 flush 与终态后发送；取消与提交竞态；未知 job_id/重复安装的可理解错误。

本轮结论不阻止已有 DTO 的应用服务开发；C01/C02 的语义闭环与 C03 的安全消费路径是 B1 真正集成前的最低条件。
