# 架构：由谁解释事实

## 依赖方向

[Cargo 边界检查](../scripts/check-architecture.mjs)是 Rust 本地依赖方向的权威来源；CI 在根工作区、Tauri 和 GPUI 上执行它。传输入口到业务所有者的路径见[接口索引](INTERFACES.md)。

- [core](../crates/ylmcl-core/src/lib.rs)解释外部版本和加载器；[orchestrator](../crates/ylmcl-orchestrator/src/lib.rs)执行安装；[storage](../crates/ylmcl-storage/src/lib.rs)决定文件与事务何时发布。
- [app](../crates/ylmcl-app/src/lib.rs)组合玩家用例；受签名套件管理的 JVM 和世界由[独立服主管理进程](../crates/ylmcl-server-suite/src/service.rs)拥有。不要把可读的共享世界模型误当作共享写权。
- 安装成功、启动请求、实测进程、玩法就绪和人的观察属于不同证据。可丢弃的控制台输出不属于可靠的事务或会话回执。

### 演进选择

程序自有契约同步迁移，是否保留旧读取取决于已发行数据；不能以此删掉真实的 Minecraft 和第三方格式兼容。先扩展现有解析边界，再考虑新增并行执行路径；方案比较和原缺陷见[历史原件](archive/README.md#2026-12-07-智能体上下文基线)。
