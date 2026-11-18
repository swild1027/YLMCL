# 主控工程协议

以用户最新指令为准。主控负责计划、架构、实施取舍、集成和最终验收。需要派工时只用用户指定的 **OMP MCP / DeepSeek V4.1 Flash（deepseek-flash）/ high**，沿用至用户明确更改。主控按需创建或复用会话并直接通信，最多同时活跃 8 个。小任务或工具不可用时由主控完成。派工说明目标、基线、可写范围、接口、禁止项和验收结果，错开同文件写入。审查默认只读，只有文本意见时按意见记录。

## 接手与交付

- 运行 `node scripts/brief.mjs`。输出包含当前工作树、分支、HEAD、未提交改动，以及**主仓**的当前交接全文。在 linked worktree 也以这份交接为准。
- 按任务查[失败事实](agents/FAILURES.md)中的相关反例，再定位所有者源码。产品范围查[路线](docs/ROADMAP.md)，跨模块改动查[架构](docs/ARCHITECTURE.md)和[接口](docs/INTERFACES.md)。搜索限当前树，默认跳过档案、其他树与生成目录。
- 核对改动归属，优先复用当前树。并行改同一文件或验证独立候选时才在主仓 `workspaces/` 增树，分支用 `codex/`。主控可按任务管理本地分支、提交与集成，推送和产品 Release 各需用户明确指令。
- 交付给出实际提交 SHA。阶段切换、收尾或中断时，只更新主仓 [CURRENT](agents/CURRENT.md)。保留 main 与候选各自的分支、树、代码 SHA、验证范围、未完事项、在途任务及未提交归属。详细历史留在证据或原提交。

## 写代码与验证

- 遵循[架构中的职责分工](docs/ARCHITECTURE.md#依赖方向)，沿 VersionGraph 和 LoaderAdapter/Registry 扩展。Rust contract 定义 wire，CLI 和 Tauri 共用 AppService，React 持有展示与选择草稿。native 失败明确报错。
- 自有 schema 与当前消费者同步更新，移除不可达分支，避免旧格式迁移、双写与回退。Minecraft 历史版本与真实外部格式按实际输入兼容。每份状态与资源保持唯一所有者。
- 按[开发指南](docs/DEVELOPMENT.md)选受影响检查，使用锁文件。在用户路径和外部边界验证行为，保留断言与 golden 的独立依据。根 Rust、前端、独立 Tauri、真实业务按实际运行分别报告。世界进入与保存退出需要游戏内证据。
- 已复现的失败条件、来源和适用边界记入 FAILURES。新证据可以修正旧判断。

## 数据与 Git

保留用户数据、凭据、锁文件、fixtures、来源和有效证据。凭据与真实个人信息留在 Git 外。按[提交步骤](CONTRIBUTING.md)精确暂存并复核差异，保留他人改动和未合成果，禁止用 reset、stash 或 clean 处理归属不明的现场。

清理前列出确切绝对路径、用途与保存依据，确认无写入者并核对 symlink、reparse point 和路径边界。只删除已识别的可再生缓存。退休工作树前保留提交引用、未提交输入和非缓存数据，尤其是实例、世界及与构建目录相邻的证据。
