# DOWNLOAD-ENGINE 开工边界

本轮从已批准计划提交 `1d52bc02006743dcd38f6843ecad14be91c1b00f` 重新开工，产品输入仍为 `3ac8e95`。进度只在 ROADMAP §9。本文固定所有权和交付条件，不把设计名称当作已实现 API。

## D0 所有权

| Owner | 文件与职责 | 第一份交付 |
| --- | --- | --- |
| leader | download、storage、orchestrator、app、contract；共享 runtime、缓存、恢复、任务与事务事实；根 Cargo 锁文件 | 可构建的 D1 最小运行时 SHA；随后逐切片交缓存与任务 wire |
| ds-executor | `crates/ylmcl-cli/`、`docs/DOWNLOAD-ENGINE-CONSUMERS.md`；按明确接口接 CLI；其他生产调用点先列清单，交接到具体文件后才写 | 游戏、包、资源、更新、元信息入口表，含 Client/Manager 创建、限流/缓存/控制消费者及机械替换点 |
| gpt-executor | `frontend/`（含 Tauri 薄适配）、`docs/DOWNLOAD-ENGINE-FRONTEND.md`；任务观察与展示 | 当前订阅/快照/前端推断事实清单，标出需 Rust 明确的字段；当前动画和控制回归清单 |
| ds-reviewer | `scripts/download-engine/`、`fixtures/download-engine/`、`docs/DOWNLOAD-ENGINE-VALIDATION.md`；受控源、基准、debug、候选组装 | 多来源限流/断线/Range/取消夹具、固定清单和基线原始摘要 |

三方均可立即做不依赖新接口的第一份交付。后续调用点按明确文件交接，不允许同时写 leader 的 app/orchestrator；依赖未到只等待对应接线，继续独立基准和观察器盘点。质量定位产品缺陷后回唯一 owner，不直接改生产逻辑。

## 最小接口方向与消费门

- AppService 持有共享运行时；任务各自持有取消/暂停及失败预算。CLI/Tauri 不自行建立第二套下载事实。
- 请求许可按规范化 origin 和全局预算同时准入；等待来源、退避、校验和磁盘交付不持网络许可。重定向按实际目标逐跳归属。
- 健康和服务端等待继续归现有 SourceHealth。Retry-After 的秒数和 HTTP-date 均是最早再请求时间，不能按本地退避上限缩短。
- 缓存复用 BlobLock、租约和 GC；外部 FileHash 是完整性条件，内部强内容地址与弱外部散列分开。发布前独占校验，实例拿独立可写副本。
- 任务投影扩展现有 Job/快照，稳定可见 ID 与单次执行句柄分开。Rust 交付阶段状态、可用动作及原因、原始网络字节和结果；前端不推断成功、不把退出当取消。
- D0 本提交没有新增 Rust/TS wire，消费者不得按本文名称手写虚构 DTO。生产接线必须消费 leader 公布的可构建 SHA；同步当前消费者，不增加旧 wire 回退。

## 长包协作与交付

按计划 D0–D7 连续推进；三方通过 `agents/comm.mjs` 自行协调，普通进度不逐节点请主控批准。每个交付包含输入/产品 SHA、文件归属、相关行为检查及未验。质量可接入本包明确 SHA，机械冲突可处理，业务冲突回 owner。整包候选就绪后主控终验，main/远端/Release 边界不变。

固定清单和受控短重放用于比较，不把公网波动当性能收益；短场景至少 20 次才报告 P50/P95。真实窗口、安装、启动和世界分别记证据。禁止为不可达内部状态加冗余防御；外部 HTTP、磁盘、校验与真实取消竞争保留必要验证。
