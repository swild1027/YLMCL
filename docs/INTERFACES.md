# 契约与接口索引

Rust serde 是 wire 权威。工程轮号 R20/R21 与 CONTRACT_VERSION=1 是不同概念；协议版本变化需单独兼容决定。本文索引接口，不另定义 DTO。

## 外部业务入口

- 安装四命令：contract/src/commands.rs 的 StartInstallRequest/Response、CancelResponse、JobStatusSnapshot；AppService::start_install/cancel/status；Tauri service.rs；TS tauriGateway.ts。
- 实例：contract/src/instances.rs 的创建、摘要、配置更新、选择和问题列表；app/instance_service.rs 组合用例，instances.rs 持久化；Tauri instances.rs 与 nativeInstancesGateway.ts 薄适配。
- 启动：LaunchRequest/LaunchReport（commands.rs）；SessionReport/ListSessionsResponse（instances.rs）。launch.rs 准备命令，runtime.rs 持有 Child、锁、会话及日志。process_started 仅代表进程启动。
- 订阅：JobEventDto/JobOutcomeDto 与 job_event_to_dto 是共同序列化出口。Tauri subscribe_job/unsubscribe_job 仅管理观察者；CLI 使用同一 AppService 结果和共享序列化。
- 启动性能探针：startup.rs/startupProbe.ts 是默认关闭的诊断接口，不是业务任务完成/游戏就绪协议，不加入安装状态机。

## 命名与字段

invoke 外层 jobId/instanceId/subscriptionId 对应 Tauri Rust 参数 job_id/instance_id/subscription_id；request 内的 JSON DTO 始终 snake_case。不得把整个 request 转 camelCase。

Rust Option 按 serde 属性可能省略；TS 使用 optional；不可把未知/省略解释为已安装或已退出。InstanceSummary.installed 只证明 marker 存在；LaunchReport.state 是 process_started/exited，SessionReport.state 是 started/exited/terminated/lost。两者职责不同，不强行合并为一个枚举。

展示 store/types 是 preview/视图模型，不能代替 wire。手写 TS 镜像新增字段/枚举时同时核对 Rust 序列化、TS、固定命令、消费者及测试。新增必需语义不能靠默认值、类型断言、mock 或另一套 DTO 掩盖。

## 内部维护边界

- core → Installation/Launch plan：版本图、规则、LoaderAdapter/Registry 决定差异。增加版本适配不能在 CLI、Tauri、React 分别加版本判断。
- download → orchestrator：提供校验后的内容与下载错误，不写实例成功标记。消费缓存的副本/字节仍按约定复验，GC 与读者复用租约。
- storage → orchestrator：commit_retained 交付持久收据；所有参与者 finish/rollback 后才清理。失败和取消同样保留证据，不能重新加即时清理 commit 便捷入口。
- orchestrator → app：FactSink 在有损事件之前记录；业务终态由 Job 唯一发布，进度投递不能越过终态。
- app → 壳：错误、身份、目录、互斥、持久化均由用例决定；壳不能复制验证或从文件名重建业务状态。

## 尚未统一为更强协议的边界

cancelled=false 可表示提交已开始或已经结束，当前 status 没有 Committing 枚举；取消受理也不保证回滚IO必定成功，必要时报告失败并保留现场。不得根据 false 猜测成功/取消。

错误码存在兼容映射：版本规划错误/实例IO/worker失败并非精细统一分类；本轮保持现有 wire 字符串，不悄悄改调用者退出码。任务摘要跨重启持久化、在途启动关闭、minimize设置冲突、列表读侧迁移仍按R23记录保留，不能以接口注释宣称实现。

未来演进先补对应兼容/故障回归，再改协议。详见 ARCHITECTURE.md 和 ACCEPTANCE-2026-11-01.md。
