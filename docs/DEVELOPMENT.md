# 开发与验证

## 选择检查

从仓库根运行 `node scripts/check.mjs --scope <范围>`。追加 `--plan` 可查看实际命令和工作目录。

| 本次改动 | 范围或命令 | 覆盖 |
| --- | --- | --- |
| 规则、文档、仓库脚本 | `--scope repository` | Git、文档链接与档案、工具回归、Windows 工件暂存 |
| 单个 Rust 包内部行为 | `--scope rust --package ylmcl-core`（换成实际包名） | 该包的 fmt、测试、Clippy |
| 根 Rust 跨包改动 | `--scope rust` | 根 workspace 全部包 |
| React 展示与选择 | `--scope frontend` | 前端测试及 preview 构建 |
| 桌面壳或原生接线 | `--scope native` | native 前端构建、独立 Tauri 格式、单测及集成测试 |
| 浏览器交互、IPC 调用流程 | `--scope browser` | 独立 Vite 端口上的 preview 与 native IPC 桩回归 |
| 完整 CI 范围 | `--scope all` | repository、rust、frontend、native |

改 wire 时按[接口索引](INTERFACES.md)查实际消费者，补跑相应范围。迭代单个 Rust 用例可直接运行 `cargo test --locked -p <包名> <测试名>`。浏览器检查需要 Playwright，外部安装可设置 `PLAYWRIGHT_MODULE` 和 `BROWSER_EXECUTABLE`。

## 安装与运行

Windows 原生构建需要 Rust 1.89+（MSVC 工具链，以锁定依赖要求为准）、C++ Build Tools、Windows SDK 和 WebView2。Node 与 pnpm 版本见 [frontend/package.json](../frontend/package.json)。在 `frontend/` 执行一次 `pnpm install --frozen-lockfile` 后，依目标选择命令。

| 目标 | 命令与位置 |
| --- | --- |
| 浏览器预览 | `pnpm dev`（frontend） |
| 原生开发窗口，使用 Vite devUrl | `pnpm native:dev`（frontend） |
| 内嵌前端的 Windows 可执行文件 | `pnpm native:build`（frontend，Tauri 自动构建 native 前端） |
| CLI release | `cargo build --release -p ylmcl-cli --locked`（仓库根） |

## Windows 原生验收

源工作区可能带 Low 标签。用 `pwsh -File scripts/stage-native.ps1 -SourceExe '<本次 exe 的绝对路径>'` 暂存同字节普通用户副本，核对 SHA、前端来源和实际进程令牌。完整性检查见 `scripts/windows-integrity.cs`，已知环境问题按需查[失败事实](../agents/FAILURES.md)。

验收用隔离的数据与 WebView profile，记录实际窗口和业务结果。游戏窗口由用户手动操作。保留用户覆盖层与系统安全设置。

## 工作树维护

`node scripts/workspace-hygiene.mjs` 默认输出只读清单。实际清理遵守[数据与 Git 边界](../AGENTS.md#数据与-git)。本地提交步骤见[参与开发](../CONTRIBUTING.md)。
