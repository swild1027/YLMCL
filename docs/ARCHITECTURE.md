# 架构：由谁解释事实

## 依赖方向

[Cargo 边界检查](../scripts/check-architecture.mjs)是 Rust 本地依赖方向的权威来源；CI 在根工作区和 GPUI 上执行，Tauri 已退役。传输入口到业务所有者的路径见[接口索引](INTERFACES.md)。

- [core](../crates/ylmcl-core/src/lib.rs)解释外部版本和加载器；[orchestrator](../crates/ylmcl-orchestrator/src/lib.rs)执行安装；[storage](../crates/ylmcl-storage/src/lib.rs)决定文件与事务何时发布。
- [app](../crates/ylmcl-app/src/lib.rs)组合玩家用例；受签名套件管理的 JVM 和世界由[独立服主管理进程](../crates/ylmcl-server-suite/src/service.rs)拥有。不要把可读的共享世界模型误当作共享写权。
- 安装成功、启动请求、实测进程、玩法就绪和人的观察属于不同证据。可丢弃的控制台输出不属于可靠的事务或会话回执。

### 演进选择

程序自有契约同步迁移，是否保留旧读取取决于已发行数据；不能以此删掉真实的 Minecraft 和第三方格式兼容。先扩展现有解析边界，再考虑新增并行执行路径；方案比较和原缺陷见[历史原件](archive/README.md#2026-12-07-智能体上下文基线)。

## 值得保留的工程证据

| 决策 | 证据与限制 |
| --- | --- |
| 原生 UI 与业务进程可以有不同寿命 | [桌面工程基线](GPUI-ENGINEERING-BASELINE-2026-12-09.md)区分任务管理器驻留、私有提交、图形资源、交互性能与真实窗口验收；[会话生命周期](GPUI-GAME-LIFECYCLE.md)说明最小监控器为什么不加载 GUI。 |
| 缓存复用不等于写入隔离或发布成功 | [资源生命周期](research/CAS-RESOURCE-LIFECYCLE-2026-12-09.md)记录不同来源同内容的下载复用、NTFS 独立复制和单趟校验；[清理边界](research/CAS-MAINTENANCE-2026-12-09.md)说明回收不会替实例管理作决定。 |
| 增量节点必须能交付正确产物 | [原生库树复用](research/NATIVE-TREE-REUSE-2026-12-09.md)将输入身份、落盘产物校验和失败恢复分别验证；不将这个节点的结论套用到所有安装动作。 |
| 世界保留原生形式，历史也有独立出口 | [迁出与独立恢复](ENVIRONMENT-PORTABILITY.md)区分普通目录／ZIP、运行时一致性捕获和 restic 仓库恢复；不承诺捕获外部数据库。 |
