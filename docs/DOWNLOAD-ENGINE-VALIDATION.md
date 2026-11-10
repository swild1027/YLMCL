# DOWNLOAD-ENGINE D1–D4 验证

2026-11-10；leader 独立候选树。产品提交 `8611b64c220ee1121656d590626dd6cc870815eb`，见 ROADMAP §9；main 仍为 `a885ce6`。

## 已交行为

- D1：下载运行时独占全局/来源请求准入、按来源调节与总字节限速。编排层不再运行第二个自适应控制器。独立定时窗口读取正在传输的字节；429/5xx、连接错误与超时压力仅降低相应 origin。旁路元信息与资产索引共用请求预算，关键索引优先但不饿死普通文件。
- D2：SHA-1/SHA-256/SHA-512/MD5/Murmur2 均通过同一缓存入口。来源声明校验后映射到内部 SHA-1 内容地址；MD5/Murmur2 的外部查找身份还约束来源配方。锁、使用租约与 GC 沿用现有机制。实例收到独立可写副本，失败和取消保留已验证缓存。容器、组件、安装器和普通资源均已接线。
- D2/D3：任务创建时先原子持久化配方与固定缓存根，再派发。正常退出停止并等待 writer，保存待继续状态；重开不会自动运行安装器。明确取消仍是已取消。任务记录由独占内核租约保护，第二窗口只能观察活跃执行。失败/中断后的显式重试保留 task_id、递增 attempt 并生成新 execution_id，上次结果留在历史中。
- D3：现有 Job 是执行与终态 owner，Rust contract 定义任务列表、阶段事实、能力与错误。整合包导入至游戏安装保留同一任务；CLI 的导入专用命令保留导入语义。React 删除临时业务 Map 和阶段完成推断，重载从 Rust 重读。对话框在任务接受后立即释放，后台结果不再触发迟到的选中或第二次安装。
- D4：在最终计划确定后，最多 8 个已知不可变工件可与 sidecar/资产索引解析重叠。主暂存流程消费同一批 future，不增加一次失败重试预算；预取只写缓存。处理器、客户端替换、解压和唯一实例事务仍按既有顺序。成功、错误或取消均先停止并汇合准备者，再提交或清理。

## 自动检查

- 根 workspace：`cargo test --workspace --locked --offline -- --test-threads=1`，809 通过、0 失败、3 忽略。忽略项为公网 Mojang smoke 与下面两个显式基准；两个基准另行执行通过。
- 根 workspace 全目标 Clippy（`-D warnings`）与 Rust 格式检查通过。
- 独立 Tauri：locked/offline 测试 11 通过；全目标 Clippy（`-D warnings`）、格式与原生编译通过。
- 前端：116 测试通过；TypeScript 与 native 模式构建通过。
- 所有 Rust 构建使用短的独立 target。默认长路径 target 曾触发 MSVC D8050，换短 target 后通过；未据此推断编译器根因。

新增和复用回归覆盖：真实 HTTP 来源隔离、跨任务熔断隔离、重定向归属、元信息优先与饥饿边界、暂停/Range、取消释放许可；五类外部散列共享缓存及损坏再取；任务退出恢复、旧执行不能覆盖重试、多窗口租约、持久化失败不派发；整包单任务完成并安装；已验证缓存跨配置变更重试；预取与索引重叠、慢预取不阻挡独立资产、坏索引停止并汇合所有准备者、事务回滚与 natives 恢复。

## 受控性能样本

原始样本不含本机路径或个人数据：

- `fixtures/download-engine/d1-budget-cold.json`：5 档各 20 次，正反顺序交替；每次独立冷缓存，65 个不同的 32 KiB 工件，每个响应体延迟 40 ms，禁用自适应和预取。每次实际网络字节均为 2,129,920，全部产物校验与事务结束检查通过。
- `fixtures/download-engine/d4-prefetch-cold.json`：预取开/关各 20 次，顺序交替；每次独立冷缓存，索引和 6 个 32 KiB 工件各延迟 150 ms。每次均为 7 个请求、196,622 个网络字节，产物校验一致，无额外获取。

| 固定请求预算 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 8 | 1007.7 | 1082.9 |
| 16 | 833.4 | 879.8 |
| 32 | 896.1 | 932.5 |
| 64 | 1013.9 | 1041.8 |
| 128 | 1007.5 | 1077.0 |

本机端到端样本显示 16 档更适合作为保守的来源起点；并发增加后，磁盘、校验和事务成本已经影响总耗时。由此将自动/守护的每来源起点设为 16；全局上限分别保留 Auto 256、Guarded 128，来源可依据有效吞吐与排队需求在范围内调整。Fixed 仍表达用户指定的全局上限。这不是所有 CDN/网络的最优值证明，D6 继续对 I/O 和大文件进行校准。

| 预取 | P50 ms | P95 ms |
| --- | ---: | ---: |
| 关闭 | 481.5 | 501.6 |
| 开启 | 315.6 | 328.0 |

本夹具 P50 耗时减少 34.4%，P95 减少 34.6%；收益来自索引等待与已知文件获取重叠。不能把回环受控延迟换算为公网下载速度或全品类整合包收益。

复跑命令（PowerShell；`CARGO_TARGET_DIR` 选本机可用的短路径）：

```powershell
$env:YLMCL_BUDGET_EVIDENCE = 'target/d1-budget-evidence.json'
cargo test -p ylmcl-orchestrator --test install_orchestrator controlled_request_budget_comparison --locked --offline -- --ignored --nocapture
$env:YLMCL_PREFETCH_EVIDENCE = 'target/d4-prefetch-evidence.json'
cargo test -p ylmcl-orchestrator --test install_orchestrator controlled_prefetch_cold_cache_comparison --locked --offline -- --ignored --nocapture
```

## 真实原生窗口

脚本 `scripts/download-engine/native-task-smoke.mjs` 启动实际 Tauri/WebView、真实回环 HTTP 和文件写入，使用新建的显式 scratch 数据及 profile。现有本机版本可能被默认扫描器只读发现；验证只检查该任务拥有的实例，不删除这些外部版本。

已验证：任务接受立即收窗；暂停后 part 大小不增长；页面重载保持同一个任务；继续后真实写入恢复；取消等待 writer 并只清理任务半成品；暂停期间原生关闭等待完成；再次启动显示“待继续”；显式继续保持 task_id、更换 execution_id、attempt=2 并复用原实例；随后取消无新实例残留。截图已人工查看，任务阶段与待继续动作可见，无重复任务卡。

本地过程证据：`target/d4-native-20261110-2/`（源码与 wire 行为验证）、`target/d4-native-final/`（最终产品输入复跑）；其中 `result.json`、`native.log` 和三个 PNG 不入 Git。

复跑时先在 frontend 启动 `pnpm dev:native`，再使用已编译 debug 产物：

```text
node scripts/download-engine/native-task-smoke.mjs <native-binary> <new-absolute-scratch-directory> [CDP-port]
```

OMP 三方提供过入口盘点、恢复/前端场景和有界预取文本审查；最终恢复/重试代码复审未留可确认缺陷。OMP 会话无本仓执行工具，以上运行结果均由 leader 执行，不能算作 OMP 独立跑测。

## 完成声明边界

D1–D4 核心实现与上述受控检查已完成。实际网络字节有来源；尚无完整总量或已验证字节事实时快照返回空值，前端不造百分比。暂停状态表达暂停请求已接受，最终停止/取消由 writer 汇合确认。

D4 当前预取覆盖最终游戏计划内的已知工件与 sidecar/资产索引重叠；没有并发执行会修改客户端、库或补丁输出的安装处理器，也未扩大为多实例安装事务并行。Forge/NeoForge/Prism 等完整真实安装、启动和进世界仍属 D7 组合验收，现有适配器回归不替代这些结果。

D5 通用 URL、D6 增量哈希/缓冲/同步点与有限分片、D7 公网/长期稳定性和整包实装验收尚未完成。候选未接收进 main，未推送、未发布；旧 Release 不变。
