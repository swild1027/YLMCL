# 契约与接口索引

Rust serde 是 wire 权威。当前 `CONTRACT_VERSION=2`；工程轮号与协议版本是不同概念，协议变化需单独兼容决定。本文索引接口，不另定义 DTO。

## 外部业务入口

- 安装四命令：contract/src/commands.rs 的 StartInstallRequest/Response、CancelResponse、JobStatusSnapshot；AppService::start_install/cancel/status；Tauri service.rs；TS tauriGateway.ts。
- 实例：contract/src/instances.rs 的创建、摘要、配置更新、选择和问题列表；app/instance_service.rs 组合用例，instances.rs 持久化；Tauri instances.rs 与 nativeInstancesGateway.ts 薄适配。
- 版本隔离（M4-4B）：`IsolationPolicy`（off / mod_capable / non_release / mod_capable_or_non_release / all）、`IsolationFacts` 与 `resolve` 在 core/isolation.rs；`InstanceSummary.isolation_policy` 为显式策略（缺省=继承启动器默认），`effective_isolation` 为已记录安装事实或显式策略解析结果（缺省=尚未决定）。`SetInstanceIsolationRequest`、`SetLauncherIsolationRequest` 与 `LauncherStateDto.isolation_policy` 是加法式入口。安装用合并版本的 `type` 判定 release、用实际 loader 组件判定 mod_capable；启动优先使用安装记录的 resolved 事实，旧实例无策略时保持原目录启发式。布局切换遇到 mods/saves/config 等用户文件时拒绝，不自动搬移或合并。
- 启动：LaunchRequest/LaunchReport（commands.rs）；SessionReport/ListSessionsResponse（instances.rs）。launch.rs 准备命令，runtime.rs 持有 Child、锁、会话及日志。process_started 仅代表进程启动。
- 账号：StartAuthRequest、AuthAttemptTargetRequest、AuthAttemptSnapshot、AccountTargetRequest、AccountSummary、AccountsResponse 与 AuthState；AppService 提供开始/查询/取消授权、列表、选择、清除选择、移除。Tauri accounts.rs 和 TS nativeAccountsGateway.ts 只做固定命令适配；open_auth_verification 只接受后端快照中的官方设备页。
- 玩家外观：contract/src/appearance.rs 的 `AppearanceTarget`、`AppearanceSnapshot` 与 `UpdateAppearanceRequest` 以 account/instance/全局离线身份为边界；app/appearance.rs 校验 PNG、原子保存并返回安全摘要。Tauri 只转发 `get_appearance`/`update_appearance`。默认或本地外观不等于官方在线皮肤同步。
- 本地整合包：Tauri `dragDropEnabled=true` 时，原生 `onDragDropEvent` 只传递实际路径给既有 `import_modpack`；导入成功后选择新实例并调用 `start_instance_install`，不手工拼接下载或安装状态。
- 订阅：JobEventDto/JobOutcomeDto 与 job_event_to_dto 是共同序列化出口。Tauri subscribe_job/unsubscribe_job 仅管理观察者；CLI 使用同一 AppService 结果和共享序列化。
- 启动性能探针：startup.rs/startupProbe.ts 是默认关闭的诊断接口，不是业务任务完成/游戏就绪协议，不加入安装状态机。

## 命名与字段

invoke 外层 jobId/instanceId/subscriptionId/attemptId 对应 Tauri Rust 参数 job_id/instance_id/subscription_id/attempt_id；request 内的 JSON DTO 始终 snake_case。不得把整个 request 转 camelCase。

Rust Option 按 serde 属性可能省略；TS 使用 optional；不可把未知/省略解释为已安装、已退出或已授权。InstanceSummary.installed 只证明 marker 存在；LaunchReport.state 是 process_started/exited，SessionReport.state 是 started/exited/terminated/lost。AuthState 的 succeeded/rejected/failed/expired/cancelled 都是终态，waiting_for_user/verifying 可继续查询。

LaunchRequest.account_id 缺省始终保留旧离线路径，不因界面存在 selected_account_id 而暗中改用正版。原生启动显式传当前账号 ID；清除选择走 clear_account_selection，不删除账号或凭据。账号 ID 是后端生成的 opaque 键，前端不得自行提交玩家名、UUID 或令牌替代它。

AuthAttemptSnapshot 只含短期展示所需的 user_code、官方验证地址和安全摘要，不含 device_code 或任何 access/refresh/Xbox/XSTS/Minecraft token。本地认证操作失败使用 auth_failed；未配置、拒绝、需重登、过期、Xbox 限制、无资格、凭据存储和网络错误各有稳定码。无资格与无 Java 档案共用 no_entitlement，具体说明由后端 message 提供。

展示 store/types 是 preview/视图模型，不能代替 wire。手写 TS 镜像新增字段/枚举时同时核对 Rust 序列化、TS、固定命令、消费者及测试。新增必需语义不能靠默认值、类型断言、mock 或另一套 DTO 掩盖。

## 内部维护边界

- core → Installation/Launch plan：版本图、规则、LoaderAdapter/Registry 决定差异。账号类型显式决定在线/离线；在线身份缺 UUID 或令牌是错误，不按 token 非空猜测并降级。
- download → orchestrator：提供校验后的内容与下载错误，不写实例成功标记。消费缓存的副本/字节仍按约定复验，GC 与读者复用租约。
- storage → orchestrator：commit_retained 交付持久收据；所有参与者 finish/rollback 后才清理。失败和取消同样保留证据，不能重新加即时清理 commit 便捷入口。
- orchestrator → app：FactSink 在有损事件之前记录；业务终态由 Job 唯一发布，进度投递不能越过终态。
- app/accounts：只拥有安全账号摘要、选择与持久代次；索引和凭据发布共用文件租约，迟到网络结果不能跨过移除代次。
- app/credentials：只拥有 CurrentUser DPAPI 密文读写/删除，不决定账号生命周期；app/auth 只拥有有界官方认证网络会话和短期令牌。
- app/auth_service：组合授权、凭据、索引、刷新单飞和启动身份；前端没有第二份认证状态机或秘密存储。
- app → 壳：错误、身份、目录、互斥、持久化均由用例决定；壳不能复制验证或从文件名重建业务状态。

## 尚未统一为更强协议的边界

cancelled=false 可表示提交已开始或已经结束，当前 status 没有 Committing 枚举；取消受理也不保证回滚IO必定成功，必要时报告失败并保留现场。不得根据 false 猜测成功/取消。

错误码存在兼容映射：版本规划错误/实例IO/worker失败并非精细统一分类；保持现有 wire 字符串，不悄悄改调用者退出码。任务摘要跨重启持久化、在途启动关闭、minimize设置冲突、列表读侧迁移仍按R23记录保留，不能以接口注释宣称实现。

未来演进先补对应兼容/故障回归，再改协议。详见 ARCHITECTURE.md、archive/ACCEPTANCE-2026-11-01.md 和本轮 M2 总验收报告。