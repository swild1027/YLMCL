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

## D5 通用链接接口（22ec1e7）

- `DownloadRecipe::Url` wire：`kind: "url"`，`request: {url, directory, sha1?}`。同一 `start_download` 和任务观察；成功的 `result` 是 `UrlDownloadResult {path, bytes, sha1, verification}`，验证等级区分本地指纹、用户指定摘要、平台摘要。
- 来源页面识别、版本歧义、保存路径和重试配方归 app；共享 DownloadManager 处理重定向、限流、完整性、HTML 响应和缓存。CLI/Tauri 不解析平台。Tauri 文件夹选择器只选系统路径，打开来源依据任务的 `source_page`，不从错误字符串重建链接。
- 可信平台工件用原缓存/下载链；无预期摘要单来源、每次重新接收完整响应。临时查询不持久化，恢复需要重新输入。最终发布不覆盖，已有本地整合包导入继续用原入口。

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
