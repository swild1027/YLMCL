# 参与开发

先读 [README](README.md)（项目定位）与 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)（构建与工程入口），以及 AGENTS 和 ROADMAP 当前阶段。AI接手只遵循AGENTS和主仓agents/CURRENT.md；子代理按主控明确范围工作，保护既有改动。

分支、worktree、精确暂存、集成与故障恢复见 [Git 工作流程](docs/GIT-WORKFLOW.md)。提交前运行 `node scripts/git-doctor.mjs --check --staged`；本地 Git Bash/Kimi 依赖也在该指南说明。共享目录不批量暂存他人成果，不用切分支隔离同时写入。

本地与 CI 共用 `scripts/check.mjs`，按 repository/rust/frontend/native/all 选择范围；模块/契约变化的验证边界见 Git 指南。可选 pre-commit 仅做快速只读检查，不代替独立复核或完整集成检查。

- 使用 Rust ≥1.89（文件内核锁 API；以锁文件实际所需工具链为准）、Node ≥22.12、项目锁定的 pnpm。根 workspace 与 Tauri workspace 分开验证。
- 标准验证见 [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。提交同时包含源码、必要 fixtures 和锁文件；不要提交游戏实例、Java 分发包、账号信息、缓存和构建产物。
- 必要功能内建，但职责保持单一。业务规则归 core/app；CLI 和 Tauri 只适配入口；不要复制序列化、安装状态或注册中心。
- 改持久格式先说明 schema/兼容/保留策略。涉及提交、取消、恢复和资源所有权时提供失败路径证据。不要用放宽 golden 或跳过测试解决失败。
- PR 写清触发场景、变化、验证与剩余限制；真实窗口、游戏启动和进入世界是不同证据。

本仓库目前用于离线内部 Alpha。发布前由仓库所有者确定许可证，并核对第三方素材/fixtures 的来源与再分发权限；历史验收快照不代表所有平台或版本都已支持。
