# DOWNLOAD-ENGINE 开工边界

本轮从已批准计划提交 `1d52bc02006743dcd38f6843ecad14be91c1b00f` 重新开工，产品输入仍为 `3ac8e95`。进度只在 ROADMAP §9。本文固定所有权和交付条件，不把设计名称当作已实现 API。

## D1–D4 当前接口

本轮生产实现由 leader 在既有独立候选树完成；三位 OMP 角色按需提供入口盘点、方案/代码审查和回归场景，没有在候选树外写入这些文件。下表 D0 是开工边界记录，不能据其等待或重派已交功能。

- Rust 权威见 `crates/ylmcl-contract/src/tasks.rs`。`DownloadRecipe` 覆盖普通安装、本地/在线完整整合包、导入专用、资源和 Mod 更新。`task_id` 在重试和导入交接中稳定；`execution_id` 每次重新执行更新。
- AppService 提供 `start_download`、`list_downloads`、`download_status`、`wait_download`、`retry_download`、`dismiss_download`，控制沿已有 `control_download`。Tauri 对应命令为 `start_download/list_downloads/status_download/wait_download/retry_download/dismiss_download`；移除已无当前消费者的四个 Channel 获取入口。Tauri 管理共享 `Arc<AppService>`，命令只适配 DTO。
- CLI 新增 `tasks list|show|continue|discard --data-dir <DIR> [--id <TASK>] [--json]`；独立 game-dir 安装的历史位于 `<game-dir>/.ylmcl/acquisition/tasks/`，实例命令沿原 data-dir。再次执行和清理只调用同一 AppService。
- `import_modpack/install_modpack/install_resource/apply_local_mod_update` 直接业务调用也进入任务 registry；CLI 导入专用接口不额外启动游戏安装。前端完整包流程使用完整包 recipe，接受后立刻返回任务标识。
- 任务记录固定本地输入路径与缓存根，先持久化后派发；使用单记录内核租约排除多进程 writer。恢复/取消/提交事实和能力由 Rust 提供，前端仅保留可丢弃快照缓存。未完成总量/验证字节不可计算时返回空值。
- download 的 `cache_artifact/copy_cached` 接受全部现有 FileHash。SHA-1 内容地址唯一；弱外部散列映射额外绑定来源配方，GC 同步维护别名。
- 自动/守护从每 origin 16 开始，范围分别到 256/128；这与共享的全局 ceiling 分开。具体受控样本、检查结果和限制见 [VALIDATION](DOWNLOAD-ENGINE-VALIDATION.md)。D4 已知工件准备最多 8 路、只写缓存，任何出口都汇合；实例事务保持单 owner。

## OPT2 生产策略（7fcf43a）

- 每来源默认1秒采样窗，仅在有排队需求时试探更大预算；起点仍16，控制器本身也受实际来源与全局预算约束。至少25%的观测增益可单窗确认，其他情况累计两窗并按实际墙钟归一，未达到10%吞吐增益则恢复上一个预算；试探失败冷却从2秒逐次增至30秒，少量重试打断试探并恢复已验证预算，严重压力仍按既有规则减半并冷却10秒。有限任务清空队列或单窗信号不足均不阻止已开始的收益评估；真实空闲时结束未完成的试探。
- 聚合字节限速仍由原运行时唯一执行。发生实际令牌等待时只累计一个观测计数，各来源独立读取上次采样后的变化，避免用限速前收到的字节误判有带宽余量，也避免首个来源消费掉全局信号。`WindowMetrics`增加排队数量和限速观察，仅供Rust调节；既有contract JSON字段与任务wire不变。
- Maven sidecar按首现URL去重，最多8路调用同一resolver；事实按声明顺序发出，事务仍在全部校验解析之后开启。失败/取消停止并等待已发解析任务，预取继续由原安装生命周期汇合，不增加第二个解析器或下载运行时。
- 已有目标的路径、元数据和SHA-1校验在一个blocking批次中按原顺序完成，逐件检查取消，等待批次结束后才清理事务。计划和sidecar表移入并返回，供后续natives/标记继续使用，避免额外整份克隆；稳定ID、冲突、重复项和验证失败需重取的判据不变。

## D5 通用链接接口（22ec1e7）

- `DownloadRecipe::Url` wire：`kind: "url"`，`request: {url, directory, sha1?}`。同一 `start_download` 和任务观察；成功的 `result` 是 `UrlDownloadResult {path, bytes, sha1, verification}`，验证等级区分本地指纹、用户指定摘要、平台摘要。
- 来源页面识别、版本歧义、保存路径和重试配方归 app；共享 DownloadManager 处理重定向、限流、完整性、HTML 响应和缓存。CLI/Tauri 不解析平台。Tauri 文件夹选择器只选系统路径，打开来源依据任务的 `source_page`，不从错误字符串重建链接。
- 可信平台工件用原缓存/下载链；无预期摘要单来源、每次重新接收完整响应。临时查询不持久化，恢复需要重新输入。最终发布不覆盖，已有本地整合包导入继续用原入口。

## 性能与架构修整（75748e1、98bf8d2）

- `BlobLock` 只拥有固定路径的内核 `FileLease`；删除诊断 `.lock` 文件、心跳/过期参数和无消费者的 holder/token 接口。租约文件不删除，持有者退出后由内核释放；异步获取把单次文件操作放入 blocking 池，等待重试不占 blocking 线程。
- 小文件发布复用 `AtomicFile::commit_with_sha1` 返回的写入摘要；非 SHA-1 来源摘要仍先对不可变响应校验。非 SHA-1 缓存完成件在同目录原子改名为内容地址，复用下载器已校验的大小、来源摘要及实算 SHA-1，不再二次读回；已有 canonical / 热缓存仍真实校验，两把必要租约保留。
- 文件完成校验、同步和原子发布即形成下载成功事实；后续 `.part` / `.meta` 清理失败仅告警。发布前的校验、同步和替换失败仍返回错误。
- 编排层获取完成件后，先补充获取窗口，再由唯一事务 owner 暂存。文件顺序、取消边界及提交门保持既有规则。
- `Job` 的同步保存用独立 `saving` 互斥锁维持写入次序；序列化后释放 `task_record` 锁再落盘。多线程 Tokio 运行时使用 `block_in_place` 归还 worker，初次与终态持久化仍在调用返回前完成。
- 安装提交后只请求共享 `DownloadRuntime` 的 best-effort 缓存维护；同一 runtime 最多一轮扫描在运行，已有扫描时略过本次请求。`AppService::shutdown` 先汇合任务再等待维护。`InstallOutcome` 和对应 JSON 删除 `gc` 字段，CLI/contract 及当前测试同步，不增加旧 wire 回退。前端没有该字段消费者；维护完成不参与安装成功判定。
- 来源已有在途响应成功，可解除本地推断的故障冷却；独立记录的服务器 `Retry-After` 截止仍取最长值，成功不提前解除该期限。

## D0 所有权（历史开工边界）

| Owner | 文件与职责 | 第一份交付 |
| --- | --- | --- |
| leader | download、storage、orchestrator、app、contract；共享 runtime、缓存、恢复、任务与事务事实；根 Cargo 锁文件 | 可构建的 D1 最小运行时 SHA；随后逐切片交缓存与任务 wire |
| ds-executor | `crates/ylmcl-cli/`、`docs/DOWNLOAD-ENGINE-CONSUMERS.md`；按明确接口接 CLI；其他生产调用点先列清单，交接到具体文件后才写 | 游戏、包、资源、更新、元信息入口表，含 Client/Manager 创建、限流/缓存/控制消费者及机械替换点 |
| gpt-executor | `frontend/`（含 Tauri 薄适配）、`docs/DOWNLOAD-ENGINE-FRONTEND.md`；任务观察与展示 | 当前订阅/快照/前端推断事实清单，标出需 Rust 明确的字段；当前动画和控制回归清单 |
| ds-reviewer | `scripts/download-engine/`、`fixtures/download-engine/`、`docs/DOWNLOAD-ENGINE-VALIDATION.md`；受控源、基准、debug、候选组装 | 多来源限流/断线/Range/取消夹具、固定清单和基线原始摘要 |

上表划分可委派的工作范围，实际派单与交付状态见 ROADMAP §9。调用点按明确文件交接，leader 的 app/orchestrator 由其独占写入。质量定位产品缺陷后交给唯一 owner 修复。

## 最小接口方向与消费门

- AppService 持有共享运行时；任务各自持有取消/暂停及失败预算。CLI/Tauri 不自行建立第二套下载事实。
- 请求许可按规范化 origin 和全局预算同时准入；等待来源、退避、校验和磁盘交付不持网络许可。重定向按实际目标逐跳归属。
- 健康和服务端等待继续归现有 SourceHealth。Retry-After 的秒数和 HTTP-date 均是最早再请求时间，不能按本地退避上限缩短。
- 缓存复用 BlobLock、租约和 GC；外部 FileHash 是完整性条件，内部强内容地址与弱外部散列分开。发布前独占校验，实例拿独立可写副本。
- 任务投影扩展现有 Job/快照，稳定可见 ID 与单次执行句柄分开。Rust 交付阶段状态、可用动作及原因、原始网络字节和结果；前端不推断成功、不把退出当取消。
- 当前 wire 已按上文交付并同步 CLI/Tauri/TS；新增消费者读取实际 contract 与对应产品 SHA，不按旧盘点文档造 DTO，也不增加未发布 wire 的回退。

## 长包协作与交付

按计划 D0–D7 推进，leader 拆分任务并按需通过 OMP 直派。三方直接向 leader 交付，仅在接口、依赖或缺陷归属需要对齐时互相协调。执行成果包含输入/产品 SHA、文件归属、相关行为检查和未验项。质量可接入本包明确 SHA、处理机械冲突，业务冲突回 owner。leader 负责整包终验和接收，main、远端和 Release 权限按 GIT 执行。

固定清单和受控短重放用于比较，不把公网波动当性能收益；短场景至少 20 次才报告 P50/P95。真实窗口、安装、启动和世界分别记证据。禁止为不可达内部状态加冗余防御；外部 HTTP、磁盘、校验与真实取消竞争保留必要验证。
